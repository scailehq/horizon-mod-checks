#!/usr/bin/env python3
"""Which lines of the original's code no test ever ran, so nobody forgets to write one.

    unseen.py MOD --setup SETUP.toml --out FOLDER [--played] [--one-way]

It plays all the mod's scripts in the Java game only, with JaCoCo (EPL 2.0) in there writing down which lines ran, also those that the
mod puts into the game's own classes. A script is played with the clock stopped, with it running, and with a restart halfway. Then it
says which lines never ran. With --one-way also the conditions that only ever went one way. --played looks again at what lies in FOLDER.

`tools/twin/scripts/MOD/unseen.toml` says which of them need no test and why:

    [[never]]
    file = "ClientSetup.java"        a part of its path, such as "/client/"
    code = "event.register("         a part of the line, or left out for the whole file
    why = "only in the window, which the play test looks at"

A reason that fits no line any more is told too. Ends with 0 when every line ran or has a reason.
A line that ran isn't proven right: it can still give a wrong answer that nobody asked about. That is what mistakes on purpose are for.
"""
import argparse
import hashlib
import os
import re
import subprocess
import sys
import tomllib
import urllib.request
import xml.etree.ElementTree as xml
import zipfile
from pathlib import Path

import twin

HERE = Path(__file__).resolve().parent
JACOCO = '0.8.16'
PARTS = {'agent': (f'org.jacoco.agent/{JACOCO}/org.jacoco.agent-{JACOCO}-runtime.jar', '37ae2f374ad77e85c59c6e5b46565226c3ac3cb460ac19de0bcb844ac2f43e33'),
         'reader': (f'org.jacoco.cli/{JACOCO}/org.jacoco.cli-{JACOCO}-nodeps.jar', '1f2a806225623fbd9f53d1ee0e42a6975323de0adebe01c12fc464ed147d756a')}
CLOCKS = {'stopped': False, 'running': True, 'reopened': twin.REOPEN}


def fetched(folder):
    """JaCoCo's two programs, exactly the ones we know."""
    folder.mkdir(parents=True, exist_ok=True)
    out = {}
    for name, (path, known) in PARTS.items():
        file = out[name] = folder / path.rpartition('/')[2]
        if not file.exists() or hashlib.sha256(file.read_bytes()).hexdigest() != known:
            with urllib.request.urlopen(f'https://repo1.maven.org/maven2/org/jacoco/{path}', timeout=60) as answer:
                file.write_bytes(answer.read())
            if hashlib.sha256(file.read_bytes()).hexdigest() != known:
                file.unlink()
                raise SystemExit(f'{path} is not the file we know')
    return out


def inside(jar):
    """(the mod's classes, the names of the game's classes it changes) of a mod's file."""
    with zipfile.ZipFile(jar) as file:
        classes = {n: file.read(n) for n in file.namelist() if n.endswith('.class') and not n.startswith('META-INF/')}
    # A mixin names the class it goes into as a type or as a text, so every name of the game in one of those counts
    mixins = [code for name, code in classes.items() if b'Lorg/spongepowered/asm/mixin/Mixin;' in code]
    names = {n.decode().replace('/', '.').replace('$', '*') for code in mixins for n in re.findall(rb'(net[/.](?:minecraft|neoforged)[/.][\w/.$]+)', code)}
    return classes, names


def smap(code):
    """{line in the changed class: (path of the mixin, line there)}, as the mixin writes it into the class."""
    start = code.find(b'SMAP\n')
    if start < 0:
        return {}
    text, files, out = code[start:].split(b'*E')[0].decode(errors='replace'), {}, {}
    names, _, lines = text.partition('*F\n')[2].partition('*L\n')
    for number, path in re.findall(r'\+ (\d+) \S+\n(\S+)', names):
        files[number] = path
    current = None
    for first, file, count, into in re.findall(r'(?m)^(\d+)(?:#(\d+))?(?:,(\d+))?:(\d+)', lines):
        current = file or current
        for n in range(int(count or 1)):
            out[int(into) + n] = files.get(current, '?'), int(first) + n
    return out


def counted(java, reader, classes, ran, work):
    """{(path of the source, line): (instructions that ran, ways of a condition taken, ways there are)} of some class files."""
    folder = work / 'classes'
    for name, code in classes.items():
        (folder / name).parent.mkdir(parents=True, exist_ok=True)
        (folder / name).write_bytes(code)
    subprocess.run([java, '-jar', reader, 'report', *ran, '--classfiles', folder, '--xml', work / 'report.xml', '--quiet'], check=True, stderr=subprocess.DEVNULL)
    text = re.sub(r'<!DOCTYPE[^>]*>', '', (work / 'report.xml').read_text())
    out, moved = {}, {}
    for name, code in classes.items():
        moved[re.sub(r'(\$.*)?\.class$', '', name)] = smap(code)
    for package in xml.fromstring(text).iter('package'):
        for source in package.iter('sourcefile'):
            path = f'{package.get("name")}/{source.get("name")}'
            lines = moved.get(path.removesuffix('.java'), {})
            for line in source.iter('line'):
                where = lines.get(int(line.get('nr')), (path, int(line.get('nr'))))
                ci, mb, cb = (int(line.get(k)) for k in ('ci', 'mb', 'cb'))
                before = out.get(where, (0, 0, 0))
                out[where] = max(before[0], ci), max(before[1], cb), max(before[2], mb + cb)
    return out


def play(mod, java, out, agent, names):
    scripts = [p for p in sorted((HERE / 'scripts' / mod).glob('*.toml')) if 'case' in tomllib.loads(p.read_text())]
    original = tomllib.loads((HERE / 'scripts' / mod / 'original.toml').read_text())
    if writer := original.get('written_by'):
        made = out / 'twin.toml'
        made.write_text(subprocess.run([sys.executable, HERE.parents[1] / writer], check=True, capture_output=True, text=True).stdout)
        scripts = [made, *(p for p in scripts if p.stem != 'twin')]
    options = f'-javaagent:{agent}=destfile={out}/ran.exec,classdumpdir={out}/dump,includes={":".join(sorted(names))}'
    os.environ['JAVA_TOOL_OPTIONS'] = options
    java = twin.maker({'java': java}, 'java')
    for script in scripts:
        for clock, running in CLOCKS.items():
            print(f'playing {script.stem}, clock {clock}', flush=True)
            said, how = twin.load_script(script), {False: 'off', True: 'parallel'}.get(running, running)
            said['running'] = running
            cases = [c for c in said['case'] if how not in c.get('not_with', {})]
            for name, one in twin.play_sets(said, cases, {'java': (java, True, out / f'{script.stem}-{clock}')}, go_on=True)['java'].items():
                if 'error' in one:
                    print(f'  {name}: {one["error"][-300:]}')


def reasons(mod):
    file = HERE / 'scripts' / mod / 'unseen.toml'
    return tomllib.loads(file.read_text())['never'] if file.exists() else []


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('mod')
    parser.add_argument('--setup', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--played', action='store_true')
    parser.add_argument('--one-way', action='store_true')
    args = parser.parse_args()
    java, out = tomllib.loads(args.setup.read_text())['java'], args.out.resolve()
    if not args.played:
        out.mkdir(parents=True)  # first, because without $HZ the two programs go in there too
    tools = fetched(Path(os.environ.get('HZ', out)) / 'jacoco')
    classes, changed = inside(java['mods'][0])
    if not args.played:
        play(args.mod, java, out, tools['agent'], {n.removesuffix('.class').replace('/', '.').replace('$', '*') for n in classes} | changed)
    # The game makes a changed class anew in every start, each a little different, so each kind is read on its own
    kinds = {}
    for file in sorted((out / 'dump').rglob('*.class')):
        name = re.sub(r'\.[0-9a-f]{16}\.class$', '.class', file.relative_to(out / 'dump').as_posix())
        kinds.setdefault(name, []).append(file)
    seen = {}
    for number in range(max(map(len, kinds.values()), default=0)):
        some = {name: files[number].read_bytes() for name, files in kinds.items() if len(files) > number}
        for where, found in counted(java['java'], tools['reader'], some, [out / 'ran.exec'], out / f'read-{number}').items():
            seen[where] = tuple(map(max, zip(seen.get(where, (0, 0, 0)), found)))
    every = counted(java['java'], tools['reader'], classes, [out / 'ran.exec'], out / 'read-all')
    roots = [Path(java['source']) / root for root in java['source_roots']]

    def text(path):
        return next(((root / path).read_text().splitlines() for root in roots if (root / path).exists()), [])
    why, used, left, ran, named = reasons(args.mod), set(), [], 0, 0
    for path in sorted({path for path, _ in every}):
        lines = text(path)
        for line in sorted(n for p, n in every if p == path):
            code = lines[line - 1].strip() if line <= len(lines) else ''
            if not re.search(r'\w', code) or re.match(r'[\w\s@]*\b(class|enum|record|interface) \w', code) and not seen.get((path, line), (0,))[0]:
                named += 1  # what the compiler makes for a class that says nothing about it
                continue
            instructions, taken, ways = seen.get((path, line), (0, 0, 0))
            if instructions and not (args.one_way and taken < ways):
                ran += 1
                continue
            fits = [n for n, one in enumerate(why) if one['file'] in path and one.get('code', '') in code]
            used |= set(fits)
            if not fits:
                left.append(f'{path}:{line}: ' + (f'(only {taken} of {ways} ways) ' if instructions else '') + code)
    print('\n'.join(left))
    idle = [one for n, one in enumerate(why) if n not in used]
    for one in idle:
        print(f'unseen.toml: no line is left that this reason is for: {one["file"]} {one.get("code", "")}')
    print(f'{ran} of {len(every) - named} lines ran, {len(every) - named - ran - len(left)} have a reason, {len(left)} have none')
    return bool(left or idle)


if __name__ == '__main__':
    sys.exit(main())
