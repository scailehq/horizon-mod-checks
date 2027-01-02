"""The things in a mod's code that all regions share, and a test build that pauses at each of them.

Two regions run at the same time. When they meet at a shared list in the few millionths of a second between two steps, one can
take the other's work, and playing the same script a hundred times never shows it. So this program

    shared.py MOD_FOLDER shared.toml --setup setup.toml --out FOLDER

looks at the reasons, and makes the game with the pauses in FOLDER/server. Ends with 0, with 1 when a reason is missing, and with
2 when the pauses can't be put in. When nothing that regions share can ever change there is no game, because it would be the same.

- every shared thing, a `static` or a lock in the mod's own state, needs its reason in `tools/twin/scripts/<mod>/shared.toml`, why it's safe there
- `pausing` puts a short pause before and after each touch, in a copy of the mod that is only played and thrown away

    [[shared]]
    file = "src/mixins/merging.rs"
    name = "SENT"
    why = "Each entry names its own item, and a region only takes the entries of its own items"
"""
import argparse
import re
import sys
import tomllib
from pathlib import Path

import breaks

PAUSE = 5  # ms, a tenth of a tick
REST = 40  # ms: a spot that is touched all the time pauses at most this often in one thread, or the game would stand still
# FramedBlocks touches shared things at 241 places. With a pause at each of them every 40 ms one play took 16 minutes, until every furnace in
# it had burned out. So in a mod with very many, a place that is touched all the time rests longer and longer. What is touched now and then,
# such as a list that somebody writes in, still pauses each time. Giving all places together half of the time was worse: then Curios' list
# that is copied and put back went wrong in 0 of 9 plays, because the pauses were used up before its turn
MANY = 150  # pauses in the code. Up to so many nothing changes
OFTEN = 4  # pauses at one place until it rests twice as long
ALONE = 5000  # ms: a place that nobody touched for so long begins anew
STRUCT = re.compile(r'\bstruct\s+\w+[^;{(]*\{')
UNNAMED = re.compile(r'\bstruct\s+(\w+)[^;{(]*\(')  # its parts have no names, such as `struct Wait(Mutex<...>)`: it goes by its own
FIELD = re.compile(r'(\w+)\s*:(?!:)\s*([^:].*?)(?=,\s*(?:#|pub\b|\w+\s*:(?!:))|,?\s*$)', re.S)
SYNC = r'(?:lock|try_lock|read|write|try_read|try_write|load|store|swap|fetch_\w+|compare_\w+|get|get_or_init|set|take)'
LOCAL = re.compile(r'\b(?:Cell|RefCell|OnceCell)\b')  # Rust never lets two threads have one of these, except in a static
STATIC = re.compile(r'\bstatic\s+(mut\s+)?(\w+)\s*:(.*?)\s=\s', re.S)
CHANGES = re.compile(r'\b(?:Mutex|RwLock|Atomic\w*|\w*Cell|Once\w*)\b|\*\s*mut\b')  # without one of these Rust itself makes sure that nobody changes it
HIDDEN = re.compile(r'//[^\n]*|/\*.*?\*/|r(#*)".*?"\1|"(?:\\.|[^"\\])*"|b?\'(?:\\.[^\']*|[^\\\'])\'', re.S)
TAKES = re.compile(r"\bfn\s+(\w+)\s*(?:<[^(]*>)?\s*\(\s*(\w+)\s*:\s*&\s*(?:'\w+\s+)?(?:Mutex|RwLock|Atomic\w+|OnceLock)\b")  # a function that is given a lock, such as `fn lock<T>(what: &Mutex<T>)`
PAIRS = {'(': ')', '[': ']', '{': '}'}


def blank(code):
    """The code with comments and texts blanked out, each character still in its place."""
    return HIDDEN.sub(lambda m: re.sub(r'[^\n]', ' ', m[0]), code)


def closing(code, at):
    """Where the bracket that opens at `at` closes. The code is blanked."""
    deep = 0
    for i in range(at, len(code)):
        deep += (code[i] in PAIRS) - (code[i] in PAIRS.values())
        if not deep:
            return i
    raise ValueError('a bracket never closes')


def left_out(code):
    """The parts that no two regions share: what each thread has for itself, and what is only in the mod's own tests."""
    found = []
    for m in re.finditer(r'\bthread_local!\s*[({\[]|#\[cfg\(test\)\][^{;]*\{', code):
        found.append((m.start(), closing(code, m.end() - 1)))
    return found


def spots(sources):
    """{(file, name): whether it can change} of everything shared, for {file: its code}."""
    found = {}
    for file, text in sorted(sources.items()):
        code = blank(text)
        skip = left_out(code)
        found |= {(file, m[2]): bool(m[1] or CHANGES.search(m[3])) for m in STATIC.finditer(code) if not any(a <= m.start() <= b for a, b in skip)}
        for m in STRUCT.finditer(code):  # a mod's own state is one for all regions too
            end = closing(code, m.end() - 1)
            if not any(a <= m.start() <= b for a, b in skip):
                found |= {(file, f[1]): True for f in FIELD.finditer(code[m.end():end]) if CHANGES.search(LOCAL.sub('', f[2]))}
        for m in UNNAMED.finditer(code):
            if CHANGES.search(LOCAL.sub('', code[m.end():closing(code, m.end() - 1)])) and not any(a <= m.start() <= b for a, b in skip):
                found[file, m[1]] = True
    return found


def unexplained(sources, plan):
    """What is wrong with the reasons: a shared thing without one, or a reason for something that isn't there."""
    rows = {(r['file'], r['name']): str(r.get('why', '')).strip() for r in tomllib.loads(plan).get('shared', [])}
    there = spots(sources)
    return [f'{file}: all regions share {name}, and shared.toml doesn\'t say why that is safe' for file, name in there if not rows.get((file, name))] + [
        f'shared.toml explains {name} in {file}, which isn\'t there any more' for file, name in rows if (file, name) not in there]


def longest(count):
    """How long a place rests at most, in ms, in a mod with so many pauses."""
    return max(REST, 4 * (count - MANY))


def pause(number, most=REST):
    """Rust that waits, but in one thread at most once in a while at the same spot."""
    if most == REST:
        return ('{ ::std::thread_local! { static LAST_%d: ::std::cell::Cell<Option<::std::time::Instant>> = const { ::std::cell::Cell::new(None) }; } '
                'if LAST_%d.with(|last| last.get().is_none_or(|at| at.elapsed().as_millis() >= %d)) { '
                '::std::thread::sleep(::std::time::Duration::from_millis(%d)); '
                'LAST_%d.with(|last| last.set(Some(::std::time::Instant::now()))); } }' % (number, number, REST, PAUSE, number))
    return ('{ ::std::thread_local! { static LAST_%d: ::std::cell::Cell<Option<(::std::time::Instant, u32)>> = const { ::std::cell::Cell::new(None) }; } '
            'let (since, often) = LAST_%d.with(|last| last.get()).map_or((u128::MAX, 0), |(at, often)| (at.elapsed().as_millis(), often)); '
            'let rest = u128::min(%d << u32::min(often / %d, 20), %s); '
            'if since >= rest { ::std::thread::sleep(::std::time::Duration::from_millis(%d)); '
            'LAST_%d.with(|last| last.set(Some((::std::time::Instant::now(), if since < %d { often + 1 } else { 0 })))); } }'
            % (number, number, REST, OFTEN, most, PAUSE, number, ALONE))


def pausing(sources, most=None):
    """({file: code with the pauses}, how many touches have them, the touches it couldn't do). What never changes needs none."""
    there = {spot for spot, changes in spots(sources).items() if changes}
    names = sorted({name for file, name in there if re.search(rf'\bstatic\s+(?:mut\s+)?{name}\b', blank(sources[file]))})
    fields = sorted({name for _, name in there} - set(names))
    # A static by its path, and a part of a mod's state by what it is part of, such as self.state.kept.lock()
    kinds = [r'(?<![\w.])(?:\w+\s*::\s*)*(%s)\b' % '|'.join(names)] * bool(names) + [
        r'(?<![\w.])(?:\w+\s*\.\s*)+(%s)\b(?=\s*(?:\[|\.\s*%s\s*\())' % ('|'.join(fields), SYNC),
        r'(?<=&)(?<!&&)(?:\w+\s*\.\s*)+(%s)\b(?=\s*[,);])' % '|'.join(fields)] * bool(fields)
    # A constant in another file may have the name of a shared thing: MOVABLE there, and settings::MOVABLE anywhere else
    constant = {(file, name) for file in sources for name in names if re.search(rf'\bconst\s+{name}\b', blank(sources[file])) and (file, name) not in there}
    givers = '|'.join(sorted({m[1] for text in sources.values() for m in TAKES.finditer(blank(text))}))
    given = [rf'(?<![\w.])(?:\w+\s*::\s*)*(?:{givers})\s*\(\s*&\s*{path}(?=\s*[,)])' for path in (
        [r'(?:\w+\s*::\s*)*(%s)\b' % '|'.join(names)] * bool(names) + [r'(?:\w+(?:\s*\(\s*\))?\s*(?:\.|::)\s*)+(%s)\b' % '|'.join(fields)] * bool(fields))] * bool(givers)
    # And one that already is a reference, such as lock(self.0) or now.lock()
    loose = [rf'(?<![\w.])(?:\w+\s*::\s*)*(?:{givers})\s*\(\s*(?:\w+\s*\.\s*)*(\w+)(?=\s*[,)])'] * bool(givers) + [r'(?<![\w.])\w+\s*\.\s*(?:try_)?lock\s*(?=\()']
    modules = {part for file in sources for part in Path(file).with_suffix('').parts} | {'self', 'super', 'crate'} | {
        name for text in sources.values() for name in re.findall(r'\b(?:mod|as)\s+(\w+)', blank(text))}
    out, count, not_done, touched, reached = {}, 0, [], set(), set()
    for file, text in sources.items():
        code, skip, puts = blank(text), left_out(blank(text)), []
        # Such as self.0.lock(), in the file of a struct whose parts have no names
        unnamed = {m[1] for m in UNNAMED.finditer(code) if (file, m[1]) in there}
        own = [r'(?<![\w.])(?:\w+\s*\.\s*)+(\d+)\b(?=\s*\.\s*%s\s*\()' % SYNC] * bool(unnamed)

        def around(begin, end):
            # As a part of something, so that Rust doesn't want its type before the lock is open, such as in f(&lock(&self.kept))
            nonlocal count
            puts.extend([(begin, '({ %s let touched = ' % pause(count, most or REST)), (end, '; %s (touched,) }).0' % pause(count + 1, most or REST))])
            count += 2

        def hidden(at):
            return any(a <= at <= b for a, b in skip)
        passed = []  # where a shared thing is given to a function that locks it, such as lock(&self.kept): all of the call is the touch
        for m in (m for kind in given for m in re.finditer(kind, code)):
            if not hidden(m.start()):
                around(m.start(), closing(code, code.index('(', m.start())) + 1)
                passed.append((m.start(1), m.end(1)))
                touched.add(m[1])
        for m in (m for kind in loose for m in re.finditer(kind, code)):
            if not hidden(m.start()) and not re.match(r'(?:%s)\b' % ('|'.join(names) or ' '), m[0]) and code[m.start() - 3:m.start()] != 'fn ':
                around(m.start(), closing(code, code.index('(', m.start())) + 1)
                reached.add(file)
        for m in TAKES.finditer(code):  # and what such a function does with it
            body = code.index('{', closing(code, code.index('(', m.end(1))))
            for use in re.compile(r'(?<![\w.])%s\s*\.\s*(?!(?:try_)?lock\b)%s\s*\(' % (m[2], SYNC)).finditer(code, body, closing(code, body)):
                if not hidden(use.start()):
                    around(use.start(), closing(code, use.end() - 1) + 1)
        for m in (m for kind in kinds + own for m in re.finditer(kind, code)):
            if (m.start(1), m.end(1)) in passed:
                continue
            before, path = code[:m.start()].rstrip(), re.findall(r'\w+', m[0])
            if len(path) > 1 and '::' in m[0] and (path[-2][0].isupper() or path[-2] not in modules):
                continue  # such as Direction::ALL, because nothing shared belongs to a type, or a name of the game's
            if len(path) == 1 and any(name == m[1] and re.search(rf'\buse\b[^;]*\b{Path(home).stem}\s*::\s*(?:{{[^;]*)?\b{name}\b', code) for home, name in constant):
                continue
            if (file, m[1]) in constant if len(path) == 1 else any(name == m[1] and Path(home).stem == path[-2] for home, name in constant):
                continue
            if hidden(m.start()) or re.search(r'\bstatic(\s+mut)?$', before) or re.search(
                    r'(?:^|[;}])\s*(?:pub(?:\([^)]*\))?\s+)?use\b[^;]*$', before):
                continue
            after = closing(code, m.end()) + 1 if code[m.end()] == '[' else m.end()
            call = re.match(r'\s*\.\s*\w+\s*(?:::\s*<[^()]*>\s*)?\(', code[after:])
            if not call and re.search(r'(?<!&)&$', before) and re.match(r'\s*[,)};]', code[after:]):  # it's handed on, to a list or a game function
                puts.append((before.rindex('&'), '({ %s ' % pause(count, most or REST)))
                puts.append((after, ' })'))
                count += 2
                touched.add(m[1])
                continue
            if not call and m[1] in fields and code[m.start() - 1] != ':' and '.' in m[0]:
                continue  # a list of the same name somewhere else. One that is never touched is told below
            if not call:
                not_done.append(f'{file}:{code.count(chr(10), 0, m.start()) + 1}: {m[1]}')
                continue
            end = closing(code, after + call.end() - 1) + 1
            around(m.start(), end)
            touched |= unnamed if m[1].isdigit() else {m[1]}
        for at, put in sorted(puts, reverse=True):
            text = text[:at] + put + text[at:]
        out[file] = text
    if not most and longest(count) > REST:
        return pausing(sources, longest(count))
    return out, count // 2, not_done + [f'{file}: {name}' for file, name in sorted(there) if name not in touched and file not in reached and not any(name in n.split(': ')[1:] for n in not_done)]


def read(folder):
    """{file: its code}, without the files that are only in the mod's own tests."""
    files = {str(p.relative_to(folder)): p.read_text() for p in sorted(Path(folder).glob('src/**/*.rs'))}
    tests = {Path(name).stem for text in files.values() for name in re.findall(r'#\[cfg\(test\)\]\s*#\[path\s*=\s*"([^"]+)"\]', text)}
    tests |= {name for text in files.values() for name in re.findall(r'#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;', text)}
    return {file: text for file, text in files.items() if not (Path(file).stem in tests and 'test' in file)}


def put_in(folder):
    """Puts the pauses in this copy of a mod. Says how many touches have them, and the touches it couldn't do."""
    made, count, not_done = pausing(read(folder))
    for file, text in made.items():
        (Path(folder) / file).write_text(text)
    return count, not_done


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('mod', type=Path)
    parser.add_argument('plan', type=Path)
    parser.add_argument('--setup', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    sources = read(args.mod)
    if wrong := unexplained(sources, args.plan.read_text() if args.plan.exists() else ''):
        print('\n'.join(wrong))
        return 1
    there = spots(sources)
    if not any(there.values()):
        print(f'{len(there)} shared things, and none of them can change' if there else 'regions share nothing in this mod')
        return 0
    _, count, not_done = pausing(sources)
    if not_done or not count:
        print('no pause can be put at: ' + ', '.join(not_done or ['any of them']))
        return 2

    try:
        breaks.export(tomllib.loads(args.setup.read_text())['horizon'], args.out, put_in)
    except breaks.BuildError as error:
        print(error)
        return 2
    print(f'pauses at {count} spots that touch {sum(there.values())} shared things')
    return 0


if __name__ == '__main__':
    sys.exit(main())
