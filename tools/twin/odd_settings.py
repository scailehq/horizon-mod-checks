"""A mod's settings files, changed while the game runs in the ways in which people get them wrong. Both games write the same file the first
time, so the same program changes it for both, and afterwards both files have to say the same again: what was wrong is put right, or stays."""
import re
import time

LINE = re.compile(r'(?m)^([ \t]*"?[\w .:-]+"?)[ \t]*=[ \t]*(?![\[{][^\]}\n]*$)(.+?)[ \t]*$')  # a setting on one line


def kind(value):
    return 'switch' if value in ('true', 'false') else 'number' if re.fullmatch(r'[-+]?[\d_]+', value) else 'part' if re.fullmatch(r'[-+]?[\d_.eE+-]+', value) else 'words' if value[:1] in '"\'' else 'list'


def each(text, new):
    return LINE.sub(lambda found: f'{found[1]} = {new(found[2])}', text)


WAYS = {
    'numbers far too big': lambda text: each(text, lambda v: {'number': '99999999999', 'part': '1e300'}.get(kind(v), v)),
    'numbers far too small': lambda text: each(text, lambda v: {'number': '-99999999999', 'part': '-1e300'}.get(kind(v), v)),
    'another kind of thing': lambda text: each(text, lambda v: {'switch': '3', 'number': '"many"', 'part': '"many"', 'words': '7', 'list': 'true'}[kind(v)]),
    'every switch the other way, as people type it': lambda text: each(text.replace('\n', '  # mine\n\n', 1), lambda v: {'true': ' false   # off', 'false': 'true'}.get(v, v)).rstrip('\n'),
    'more than there is': lambda text: 'twin_first = 1\n' + text.rstrip('\n') + '\n\n[twin_section]\n\ttwin_last = "x"\n',
    'only the first half': lambda text: text[:len(text) // 2],
    'nothing in it': lambda text: '',
}


def text_of(file, longest=2):
    """What a file says. NeoForge takes a file away and puts the repaired one in its place, so for a moment there is none."""
    until = time.time() + longest
    while True:
        try:
            return file.read_text(errors='replace')
        except FileNotFoundError:
            if time.time() > until:
                raise
            time.sleep(.02)


def files(folder, mod):
    """{its path: what it says} of every settings file of this mod, in the game's folder and in the world's own."""
    found = [file for place in ('config', 'world/serverconfig') for file in sorted((folder / place).glob('**/*.toml')) if mod in str(file.relative_to(folder)).lower()]
    return {str(file.relative_to(folder)): text_of(file) for file in found}


def change(folder, mod, way, known, longest=5):
    """Writes the files in this way, or `as they were`, and waits until the game wrote them anew. One that has nothing to say about it never
    does, so that takes the longest. `known` keeps what they said at first."""
    for name, text in files(folder, mod).items():
        known.setdefault(name, text)
    written = {name: text if way == 'as they were' else WAYS[way](text) for name, text in known.items()}
    for name, text in written.items():
        (folder / name).write_text(text)
    until = time.time() + longest
    while time.time() < until and any(text_of(folder / name) == text for name, text in written.items()):
        time.sleep(.1)
    time.sleep(.5)


def said(folder, mod):
    return {name: text.split('\n') for name, text in files(folder, mod).items()}
