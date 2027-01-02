"""Which files each automatic check depends on. Nobody keeps a list by hand, except for the kinds of files in a mod.

Two things need it. The map only believes a result as long as nothing it depends on changed, so that a change of one check
makes only that check old. And `checks.py MOD --after-fixes` picks the checks that the changes since their last run could
touch. A guess that a check isn't touched can be wrong, so in doubt it is, and only a full run on the final version counts.
"""
import ast
import bisect
import difflib
import functools
import hashlib
import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path, PurePosixPath

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'launcher-build'))
import together  # noqa: E402

COMMAND = 'tools/workshop/checks.py'
# The shared checks have a number and stand still while a group of mods is made (map, D192). So no fingerprint has them in it: what passed
# stays passed, whatever joins main later. Without this file they are in it, which is how a change of them is noticed
STILL = 'tools/workshop/still.toml'
VERSIONS = 'tools/workshop/env.sh'  # the Horizon build, for every check
PLAYED = ('twin', 'parallel', 'regions', 'world', 'update', 'mistakes')
# What a check takes from the mod's folder in tools/twin/scripts. A file that isn't here is one that gets played
SCRIPTS = {'breaks.toml': ('mistakes',), 'speed.toml': ('speed', 'hour'), 'facts.toml': ('facts',), 'shared.toml': ('regions',), 'own.toml': ('own', 'facts'),
           'log.toml': ('starts', *PLAYED)}
# The checks that take no time, so nobody has to guess: they always run
ALWAYS = ('papers', 'source', 'tests', 'lint', 'package', 'rules', 'delivered', 'launcher')
SAME = ('starts', 'facts', 'twin', 'world', 'update')
# The kinds of files in a mod, the first that fits. Each: what it matches, what to call it, and what it can touch besides
# ALWAYS. The mistakes on purpose test our checks and not the mod, so they wait for the full run.
KINDS = (
    (r'[^/]+\.md|LICENSE(-\w+)?|COPYING(\.LESSER)?|NOTICE|icon\.png|\.gitignore', 'words', ()),
    (r'src/tests\.rs', 'tests', ()),
    (r'assets/[^/]+/(lang|models|textures|items|blockstates|sounds|font|gui)/.*|assets/[^/]+/sounds\.json', 'looks', ('starts', 'facts', 'twin', 'pictures')),
    (r'data/[^/]+/(recipe|advancement|loot_table|tags|context_int_provider)/.*', 'data', SAME),
    (r'src/.*\.rs', 'program', ()),  # which checks says program_touches, from the lines that changed
    (r'data/.*\.(json|mcfunction)|src/.*|Cargo\.(toml|lock)|horizon-mod\.toml', 'code', (*SAME, 'parallel', 'regions', 'speed', 'hour', 'own', 'pictures')),
)
# The checks that never see the mods whose code this one calls: words, our own file, and the planted mistakes, which test our checks
# These read the mod's pages or the file handed over, which its fingerprint leaves out. They only compare files, so luck plays
# no part and their newest answer counts, also when an older one on the same code failed.
PAGES = ('papers', 'rules', 'delivered')
ALONE = ('papers', 'rules', 'delivered', 'mistakes')
UNPLACED = 'a file nobody can place'
# A repair in a mod's program. Each situation is always played once beside Java. What the changed lines and those around them speak of decides
# whether more has to be played again. The words are wide on purpose: in doubt a check runs (map, D192)
AROUND, BIG = 8, 150  # lines before and after a change that are read too, and how many changed lines are no repair any more
SAVES = r'(?i)sav|load|persist|nbt|serde|codec|encod|decod|\bread|\bwrit|json|component|holder|\bdata|migrat|version|restor|join|leave|unload|chunk'
SEEN = r'(?i)client|draw|render|screen|menu|window|button|widget|gui|colou?r|tint|texture|model|font|key|click|tooltip|lang|shape|light|particle|anim|slot'
SHARED = r'(?i)static|mutex|rwlock|atomic|\block|oncecell|oncelock|lazy|holder|region|thread|level|dimension|schedul|spawn|teleport|shared|global|channel'
# Where the owner's decisions are: the map's daily copy, or in the public project only which rows they allow
DECISIONS, ALLOWED = 'map-backup/decisions.json', 'allowed.json'


# -- what each check is made of

@functools.lru_cache(4096)
def quiet(text):
    """A program without its comments and its layout, or the text itself when it can't be read."""
    try:
        tree = ast.parse(text)
    except SyntaxError:
        return text
    return told(silent(tree))


def told(node):
    """A piece of a program as text that is the same in every version of Python. `ast.unparse` isn't: 3.12 on GitHub's computers and 3.13 on
    Claude's write some texts with other quotes, and then no answer from there would ever fit here."""
    if isinstance(node, ast.AST):
        said = ((name, getattr(node, name, None)) for name in node._fields if name != 'type_comment')
        return f'{type(node).__name__}({" ".join(f"{name}={told(value)}" for name, value in said if value is not None and value != [])})'
    return f'[{" ".join(map(told, node))}]' if isinstance(node, list) else repr(node)


def silent(tree):
    for node in ast.walk(tree):
        if isinstance(node, (ast.FunctionDef, ast.ClassDef, ast.Module)) and ast.get_docstring(node) is not None:
            node.body = node.body[1:] or [ast.Pass()]
    return tree


def named(node):
    """Every name and attribute in a piece of a program."""
    for part in ast.walk(node):
        if isinstance(part, ast.Name):
            yield part.id
        elif isinstance(part, ast.Attribute):
            yield part.attr


def words(node):
    return {part.value for part in ast.walk(node) if isinstance(part, ast.Constant) and isinstance(part.value, str)}


@functools.lru_cache(64)
def pieces(text):
    """{check: (its own part of checks.py as text, every word in quotes in it)}. A part is the check's method and all
    that it uses. What only chooses the checks and prints the report belongs to none."""
    tree = silent(ast.parse(text))
    parts, checks, needed = {}, {}, {}
    for node in tree.body:
        if isinstance(node, (ast.FunctionDef, ast.ClassDef)) and node.name != 'Mod':
            parts[node.name] = node
        elif isinstance(node, ast.ClassDef):
            parts |= {part.name: part for part in node.body if isinstance(part, ast.FunctionDef)}
        elif isinstance(node, ast.Assign):
            for name in (n for target in node.targets for n in named(target)):
                parts[name] = node
    for name, found in (('CHECKS', checks), ('NEEDED', needed)):
        table = parts.pop(name).value
        found |= {key.value: value for key, value in zip(table.keys, table.values, strict=True)}
    made = {}
    for key, row in checks.items():
        wanted, seen = {'check', '__init__', *named(row)} | set(named(needed[key]) if key in needed else ()), set()
        while wanted - seen:
            name = (wanted - seen).pop()
            seen.add(name)
            if name in parts:
                wanted |= set(named(parts[name]))
        own = [parts[name] for name in sorted(seen & parts.keys())]
        made[key] = ('\n'.join(told(node) for node in [row, *([needed[key]] if key in needed else []), *own]),
                     set().union(*map(words, own)))
    return made


def reached(first, blobs, text):
    """These programs, and every program and folder of ours they use."""
    found, left = set(), list(first)
    while left:
        path = left.pop()
        if path in found:
            continue
        found.add(path)
        if path.endswith('.sh'):  # the programs and scripts it names
            left += mentioned(set(re.findall(r'[\w./-]+\.(?:py|sh)\b', text(path))) | {word.lstrip('/') for word in re.findall(r'/[\w.-]+\.(?:py|sh)\b', text(path))}, str(PurePosixPath(path).parent), blobs)
        if not path.endswith('.py'):
            continue
        folder, (names, said) = PurePosixPath(path).parent, uses(text(path))
        for name in names:
            near = f'{folder}/{name}.py'
            left += [near] if near in blobs else [p for p in blobs if p.endswith(f'/{name}.py')]
        left += mentioned(said, str(folder), blobs)
    return found


@functools.lru_cache(256)
def uses(text):
    """The programs that a program loads, and every word in quotes in it."""
    tree, names = ast.parse(text), set()
    for node in ast.walk(tree):
        names |= {a.name for a in node.names} if isinstance(node, ast.Import) else {node.module} if isinstance(node, ast.ImportFrom) else set()
    return names, words(tree)


def countable(path):
    """Whether a file can be a part of a check at all."""
    return path.startswith('tools/') and path.endswith(('.py', '.sh', '.java', '.toml', '.rs', '-java.json')) \
        and not path.startswith(('tools/twin/scripts/', 'tools/workshop/', 'tools/map/')) and not PurePosixPath(path).name.startswith('test_')


@functools.lru_cache(4)
def in_order(paths):
    """Those of these files that count, sorted, so that a folder's files stand together."""
    return sorted(filter(countable, paths))


def mentioned(said, folder, blobs):
    """The files of ours that these words name, from the top of the repo or from a folder."""
    found, able = [], in_order(tuple(blobs))
    for word in said:
        if not re.fullmatch(r'[\w./-]+', word) or word.strip('./') == '':
            continue
        for path in {word, f'{folder}/{word}', f'tools/{word}'}:
            if path in blobs:
                found.append(path)
            elif path.count('/') > 1:  # a folder of a tool, never all of tools/
                inside = path.rstrip('/') + '/'
                found += able[bisect.bisect_left(able, inside):bisect.bisect_left(able, inside[:-1] + '0')]  # 0 comes right after /
    return list(filter(countable, found))


def tool_files(mod, blobs, text):
    """{check: every file of ours in tools/ that it runs}, besides the command itself."""
    return {key: shared | own for key, (shared, own) in both_files(mod, blobs, text).items()}


NOTES = 'tools/twin/ordinary/'  # what is said there about one mod counts for that mod only, see `made_of`


def both_files(mod, blobs, text):
    """{check: (the files that every mod's check runs, those that only this mod's programs bring)}."""
    blobs = {path: blob for path, blob in blobs.items() if path.startswith('tools/')}
    original = f'tools/twin/scripts/{mod}/original.toml'
    writer = re.findall(r'(?m)^written_by *= *"([^"]+)"', text(original)) if original in blobs else []
    programs = f'tools/twin/scripts/{mod}/own.toml'
    own = re.findall(r'(?m)^program *= *"([^"]+)"', text(programs)) if programs in blobs else []
    found = {}
    for key, (_, said) in pieces(text(COMMAND)).items():
        shared = {p for p in reached(mentioned(said, 'tools/twin', blobs), blobs, text) if not p.startswith(NOTES)}
        found[key] = shared, ({VERSIONS} & blobs.keys() | reached(writer if key in PLAYED else own if key == 'own' else [], blobs, text)) - shared
    return found


def decided(mod, blobs, text):
    """{row of the mod's PORT.md: the code of the decision that lets it differ from Java}. Only a decision whose state is yes
    counts, and only for the rows it names: `allows` with the mod and the row, such as "wits B15". Nothing else may let a
    difference pass, so a file that can't be read allows nothing."""
    try:
        if DECISIONS not in blobs:
            return dict(json.loads(text(ALLOWED)).get(mod, {})) if ALLOWED in blobs else {}
        rows = {}
        for code, said in json.loads(text(DECISIONS)).items():
            for allowed in said.get('allows') or () if said.get('state') == 'yes' else ():
                name, _, row = allowed.partition(' ')
                if name == mod and re.fullmatch(r'B\d+', row):
                    rows[row] = said.get('code', code)
        return rows
    except (ValueError, AttributeError, TypeError):
        return {}


def other_rows(text):
    """[(row, what, state)] of a PORT.md, for every behaviour that isn't like the original: all but the finished ones, so also
    what Horizon can't do and what was left out."""
    table = text.partition('\n## Behaviour')[2].partition('\n## ')[0]
    rows = [[cell.strip() for cell in line.strip().strip('|').split('|')] for line in table.splitlines() if re.match(r'\| *B\d+ *\|', line)]
    return [(row[0], row[1], row[-1] or 'no state') for row in rows if row[-1].strip('`').lower() not in ('done', 'coded')]


def needed(mod, text):
    """The mods of ours that are in every game with this one, because it or one of those calls their code."""
    todo, found = [mod], set()
    while todo:
        name = todo.pop()
        if name not in found:
            try:
                todo += together.named(text(f'mods/{name}/horizon-mod.toml'))
            except (OSError, KeyError):  # not there yet: then nothing can be built with it, and the checks say so
                pass
            found.add(name)
    return sorted(found - {mod})


def total(lines):
    return hashlib.sha256('\0'.join(sorted(lines)).encode()).hexdigest()


def shared_files(blobs, text):
    return set().union(*(shared for key, (shared, _) in both_files('', blobs, text).items() if key != 'papers'))


def shared_now(blobs, text):
    """One fingerprint of everything that every mod's checks share, to notice when somebody changes it. Not `papers`: it reads our lists."""
    parts = {key: part for key, part in pieces(text(COMMAND)).items() if key != 'papers'}
    files = shared_files(blobs, text)
    return total([*(f'{key}\n{said}' for key, (said, _) in parts.items()), *(f'{path}\n{quiet(text(path)) if path.endswith(".py") else blobs[path]}' for path in files)])


def made_of(mod, blobs, text, still=True):
    """{check: all it is made of, a line for each: its part of the command, our tools it runs, and its script files}. While the shared checks
    stand still, what is shared is left out. `still=False` names it all."""
    scripts, own, quiets = f'tools/twin/scripts/{mod}/', pieces(text(COMMAND)), {}

    def line(path):
        if path not in quiets:
            quiets[path] = f'{path}\n{quiet(text(path)) if path.endswith(".py") else blobs[path]}'
        return quiets[path]
    found, allowed = {}, decided(mod, blobs, text)
    beside = {f'mods/{name}': total(f'{path}\n{blob}' for path, blob in blobs.items() if path.startswith(f'mods/{name}/') and not path.endswith('.md'))
              for name in needed(mod, text)}
    if f'{scripts}original.toml' in blobs and (named := re.search(r'(?m)^helper\s*=\s*"([^"]+)"', text(f'{scripts}original.toml'))):  # our test mod
        helper = named[1]
        beside[helper] = total(f'{path}\n{blob}' for path, blob in blobs.items() if path.startswith(f'{helper}/') and not path.endswith('.md'))
    for key, (shared, only) in both_files(mod, blobs, text).items():
        files, quiet_ones = shared | only, still and STILL in blobs
        script = [p for p in blobs if p.startswith(scripts) and not p.endswith('.md') and key in script_for(p[len(scripts):]) or p == f'{NOTES}{mod}.toml' and key in (*PLAYED, 'pictures', 'facts')]
        counted = [*(only - {VERSIONS} if quiet_ones else files), *script]  # the Horizon build is compared by itself
        found[key] = {'': key if quiet_ones else own[key][0], **{path: line(path) for path in counted}, **({} if key in ALONE else beside)}
        # A decision about a row that a check asks for changes its answer. The planted mistakes ask for none
        rows = allowed if key == 'papers' else {} if key == 'mistakes' else {
            row for path in files | set(script) if not path.startswith('tools/twin/') or path in script
            for row in re.findall(r'\brow\W{1,4}(B\d+)\b', text(path))}
        if key == 'papers' and f'mods/{mod}/PORT.md' in blobs:  # its words may change, but not what differs from the original
            found[key]['PORT.md'] = f'different {[(row, state) for row, _, state in other_rows(text(f"mods/{mod}/PORT.md"))]}'
        if about := sorted((row, allowed[row]) for row in rows if row in allowed):
            found[key][DECISIONS] = f'decided {about}'
    return found


def marks(mod, blobs, text):
    """The fingerprints for a mod: {'mod': its own files, 'checks': {check: that check with everything it uses}}.
    `blobs` is {path in the repo: git's hash of the contents}, with the mods it needs too, and may hold other files. `text(path)` reads one."""
    folder = f'mods/{mod}/'
    return {'mod': total(f'{path}\n{blob}' for path, blob in blobs.items() if path.startswith(folder) and not path.endswith('.md')),
            'checks': {key: total(lines.values()) for key, lines in made_of(mod, blobs, text).items()}}


def planted(mod, rows, blobs, text, build, script='', still=True):
    """{mistake made on purpose: the fingerprint of all that its proof depends on}: the mistake itself, the file of ours it
    is put in, the mod's tests, the original's version (in original.toml), the program that plays them and the Horizon
    build. `never_seen` only says why nobody ever saw it. `script` is the test script when a program writes it, because that reads files of the mod.
    Those with several threads have a word more, because their older proofs could be empty, see run_breaks in ../twin/planted.py."""
    lines = made_of(mod, blobs, text, still)['mistakes']
    lines.pop(f'tools/twin/scripts/{mod}/breaks.toml', None)  # another mistake in the same list doesn't matter to this one
    shared = [build, script, *lines.values()]
    return {row['name']: total([*shared, repr(sorted((k, v) for k, v in row.items() if k != 'never_seen')), *([str(mark_of(f'mods/{mod}/{row["file"]}', blobs, text))] if row['side'] != 'java' else []),
                                *(['on the same ground'] if row.get('threads') else [])])
            for row in rows}


def script_for(name):
    """The checks that read this file of the mod's scripts."""
    if name in SCRIPTS:
        return SCRIPTS[name]
    return ('starts', 'facts', 'speed', 'hour', 'own', 'pictures', *PLAYED) if name == 'original.toml' else PLAYED


# -- picking checks after a change

def kind(path, code=''):
    """The kind of a file in a mod's folder and the checks it can touch, or None as checks when nobody can tell.
    `code` is the mod's src/lib.rs, which says whether the tests are left out of the mod itself."""
    for pattern, name, touched in KINDS:
        if re.fullmatch(pattern, path) and (name != 'tests' or re.search(r'#\[cfg\(test\)\]\s*mod tests;', code)):
            return name, touched
    return UNPLACED, None


def only_its_number(path, old, new):
    """Whether nothing changed in this file but the mod's own version."""
    if not old or not new:
        return False
    if path == 'Cargo.lock':  # what comes from elsewhere says so with `source`. Ours don't, and their code is looked at by itself
        out = lambda text: [re.sub(r'(?m)^version = .*$', '', part) if 'source = ' not in part else part for part in text.split('[[package]]')[1:]]  # noqa: E731
    elif path in ('Cargo.toml', 'horizon-mod.toml'):
        out = lambda text: re.sub(r'(?m)^version = ".*"$', '', text, count=1)  # noqa: E731
    else:
        return False
    return out(old) == out(new)


SAY = Path(__file__).resolve().parents[1] / 'shared/say.rs'


def plainly(text):
    """A program with every message written the old way, `eprintln!`, and without what the new way needs."""
    line = r'let _ = writeln!\(std::io::stderr\(\), (.*)\);'
    for new, old in ((r'(?m)^ *//.*\n', ''),  # what stands in a remark does nothing
                     (r'(?m)^#\[macro_use\]\nmod say;\n', ''), (r'(?m)^use std::io::Write as _;\n\n?', ''),
                     (r'\{\{\n *use std::io::Write as _;\n *' + line + r'\n *\}\};', r'{ eprintln!(\1) };'),
                     (r'(?m)\{ use std::io::Write as _; ' + line + r' \}$', r'eprintln!(\1);'),
                     (r'(?m)^( *)' + line + '$', r'\1eprintln!(\2);'), (r'\b(?:say|println)!\(', 'eprintln!(')):
        text = re.sub(new, old, text)
    return text


def undone(text):
    """The very text from before a mod got `say!`, or the text itself when it has none of it. For what is compared by its fingerprint."""
    line = r'let _ = writeln!\(std::io::stderr\(\), (.*)\);'
    for new, old in ((r'(?m)^ *// `eprintln!` stops the game when nobody reads its messages any more\.\n', ''), (r'(?m)^#\[macro_use\]\nmod say;\n', ''),
                     (r'(?m)^use std::io::Write as _;\n\n', ''), (r'(?m)\{ use std::io::Write as _; ' + line + r' \}$', r'eprintln!(\1);'),
                     (r'(?m)^( *)' + line + '$', r'\1eprintln!(\2);'), (r'\bsay!\(', 'eprintln!(')):
        text = re.sub(new, old, text)
    return text


def mark_of(path, blobs, text):
    """git's fingerprint of a file, as it was before its mod got `say!` (map, D212)."""
    if path.endswith('.rs') and path in blobs and (now := text(path)) != (before := undone(now)):
        said = before.encode()
        return hashlib.sha1(b'blob %d\0' % len(said) + said).hexdigest()
    return blobs.get(path)


def only_its_messages(path, old, new):
    """Whether nothing changed in this file but how the mod writes its messages: `say!` in place of `eprintln!`, which stopped the whole game once
    nobody read them (map, D212). What is said, and when, has to be the same to the letter."""
    if path == 'src/say.rs':
        return old is None and new == SAY.read_text()
    return bool(path.endswith('.rs') and old and new and plainly(old) == plainly(new))


def program_touches(old, new):
    """The checks that a change in one file of a mod's program can touch, from its text before and after. None: any check."""
    before, after = (old or '').splitlines(), (new or '').splitlines()
    if old is None or new is None:  # a file that came or went
        return None
    said, size = [], 0
    for what, a, b, c, d in difflib.SequenceMatcher(None, before, after, autojunk=False).get_opcodes():
        if what != 'equal':
            size += max(b - a, d - c)
            said += before[max(0, a - AROUND):b + AROUND] + after[max(0, c - AROUND):d + AROUND]
    if size > BIG:
        return None
    text = '\n'.join(said)
    return {'starts', 'facts', 'twin', 'own', *(('world', 'update') if re.search(SAVES, text) else ()), *(('parallel', 'regions') if re.search(SHARED, text) else ()), *(('pictures',) if re.search(SEEN, text) else ())}


def own_parts(mod, blobs, text):
    """{check: {file: what it says}} of all that a mod's checks read and no other mod's do: its lists, its programs, its test mod and the
    decisions about it. What a list says counts, not its remarks."""
    before, others = f'tools/twin/scripts/{mod}/', set()
    for path in blobs:
        if re.fullmatch(r'tools/twin/scripts/[^/]+/(original|own)\.toml', path) and not path.startswith(before):
            others |= set(re.findall(r'(?m)^(?:written_by|program) *= *"([^"]+)"', text(path)))
    named = {path for name in ('original', 'own') if f'{before}{name}.toml' in blobs
             for path in re.findall(r'(?m)^(?:written_by|program) *= *"([^"]+)"', text(f'{before}{name}.toml'))} - others
    found = {}
    for key, lines in made_of(mod, {**blobs, STILL: ''}, text).items():
        found[key] = {path: said for path, said in lines.items() if path.startswith(before) or path in named
                      # Our test mod only gives the situations and the mod's own programs something to do
                      or path and path not in blobs and not path.startswith('mods/') and (key in PLAYED or key == 'own')}
        for path in found[key]:
            if path.endswith('.toml') and path in blobs:
                try:
                    found[key][path] = tomllib.loads(text(path))
                except (tomllib.TOMLDecodeError, KeyError, subprocess.CalledProcessError):
                    pass
    return found


LESS = ('stop_loses',)  # words in a situation that only say what a stop may lose, so only the checks that stop the server read them


def differ(path, old, new, key=''):
    """What differs in one of a mod's own files, in words, or '' when what passed with the old one passes with the new one too."""
    if old == new:
        return ''
    if not isinstance(old, dict) or not isinstance(new, dict):
        return path.rpartition('/')[2]
    said = []
    for part in sorted(old.keys() | new.keys()):
        was, now = old.get(part), new.get(part)
        if was == now or part == 'why':
            continue
        rows = [{row.get('name', str(at)): {k: v for k, v in row.items() if k != 'why'} for at, row in enumerate(rows or [])}
                if isinstance(rows or [], list) and all(isinstance(row, dict) for row in rows or []) else None for rows in (was, now)]
        if None in rows:
            said.append(part)
            continue
        for name in rows[0].keys() | rows[1].keys():
            a, b = (dict(one.get(name) or {}) for one in rows)
            if path.endswith('/speed.toml') and a.get('up_to', 0) <= b.get('up_to', 0):  # what cost less than the old limit costs less than a higher one
                a.pop('up_to', None), b.pop('up_to', None)
            if key in ('twin', 'parallel', 'regions'):
                a, b = ({k: v for k, v in one.items() if k not in LESS} for one in (a, b))
            if name in rows[1] and a != b:  # one that is gone needs no playing
                said.append(f'"{name}"')
    return f'{path.rpartition("/")[2]}: {", ".join(sorted(said))}' if said else ''


def pick(names, runs, build, now, changed, code='', learned=(), unfit=(), texts=None, own=None):
    """({check: why it has to run}, {check: the kinds of changes that were judged not to touch it}).

    names     every check there is, in order
    runs      the mod's saved runs, the oldest first
    now       marks() of how it is now
    changed   gives the files of the mod that changed since a run, or None when nobody can tell
    learned   (kind of file, check) that an earlier pick got wrong
    unfit     mistakes made on purpose that no longer fit in the code
    texts     gives a file of the mod as (how a run saw it, how it is now), or None when nobody can tell
    own       gives what changed since a run in the mod's own lists and programs, {check: words}, or None when nobody can tell. A change in what
              all mods share never makes a passed check play again (map, D192)"""
    why, left = {}, {}
    seen, lists = {}, {}
    for key in names:
        if key in ALWAYS:
            why[key] = 'always, it is quick'
            continue
        last, status = None, ''
        for run in runs:
            for one in run['checks']:
                # A good answer about files that changed meanwhile says nothing
                if one['check'] == key and run['build'] == build and (run['marks'].get('checks') or one['status'] in ('FAIL', 'NOT TESTED')):
                    # Not played this time takes nothing away from an answer about the very same files
                    if one['status'] == 'NOT TESTED' and status in ('PASS', 'SKIPPED', 'NOT PROVEN') and run['marks'].get('mod') == last['marks'].get('mod'):
                        continue
                    last, status = run, one['status']
        if last and last['finished'] not in lists:
            lists[last['finished']] = own(last) if own else None
        ours = last and lists[last['finished']]
        if last is None:
            why[key] = 'never ran on this Horizon build'
        elif status in ('FAIL', 'NOT TESTED'):
            why[key] = f'its last run said {status}'
        elif ours is not None and ours.get(key):
            why[key] = f'the mod\'s own list changed, {ours[key]}'
        elif key not in now['checks'] or ours is None and last['marks'].get('checks', {}).get(key) != now['checks'][key]:
            why[key] = 'the check itself changed, or its script'
        elif key == 'mistakes' and unfit:
            why[key] = f'no longer fits in the code: {unfit[0]}'
        else:
            stamp = last['finished']
            if stamp not in seen:
                seen[stamp] = changed(last)
            files = seen[stamp]
            if files is None:
                why[key] = 'nobody can tell what changed since its last run'
                continue
            kinds = {}
            for path in files:
                name, touched = kind(path, code)
                both = texts(last, path) if texts and name in ('program', 'code') else None
                if both and only_its_number(path, *both):
                    name, touched = 'its version', ()
                elif both and only_its_messages(path, *both):
                    name, touched = 'how it writes messages', ()
                if name == 'program':
                    touched = both and program_touches(*both) or kind('Cargo.toml')[1]  # in doubt all that code can touch
                kinds.setdefault(name, path)
                if touched is None or key in touched or (name, key) in learned:
                    why.setdefault(key, f'{name} changed: {path}')
            if key not in why:
                left[key] = sorted(kinds)
    return why, left


def wrong_guesses(run, runs):
    """What a full run found that a quick run on the very same files had left out: [(kind of file, check)]."""
    found = set()
    for one in run['checks']:
        # A planted mistake that stays unseen says that a check is blind, not that a fix broke something
        if one['status'] != 'FAIL' or one['check'] == 'mistakes':
            continue
        for old in runs:
            if old.get('left') and old['marks']['mod'] == run['marks']['mod'] and old['build'] == run['build']:
                found |= {(name, one['check']) for name in old['left'].get(one['check'], ())}
    return sorted(found)

