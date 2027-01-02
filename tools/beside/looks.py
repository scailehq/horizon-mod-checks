"""What the picture check has to look at for a mod, in pieces that several computers can share, see pictures.py. The planner needs this without
any game and without the program that reads pictures."""
import re
import sys
import tomllib
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / 'tools/twin'))
import everyday as ordinary  # noqa: E402

# Seconds for each block or item, measured with FramedBlocks on January 2, 2027. The blocks count once for every way they can stand that is looked at
EACH = {'blocks': .5, 'dark': .25, 'icons': .2, 'texts': 1.2, 'hand': 1.6, 'shown': .3, 'opens': 5}
ONCE = {'search': 15, 'usual': 60}
KEY = 5  # and for each of its keys
SLOWER = 1.5  # GitHub's computers
LONG = 150  # seconds that a piece may take


def pieces(mod):
    """{what, such as 'hand 2 of 3': about how many seconds}. Empty for a mod that shows nothing."""
    known, out = ordinary.Mod(REPO / 'mods' / mod), {}
    blocks, items = len(known.blocks), len(known.items)
    kinds = len(known.some(known.blocks, known.kind)) if blocks else 0
    clicked = kinds + len(set(known.items) - set(known.blocks))
    for what, many in {'blocks': blocks, 'dark': blocks, 'icons': items, 'texts': items, 'hand': items, 'shown': items, 'opens': clicked}.items():
        if many:
            took = many * EACH[what] * SLOWER
            of = max(1, min(many, round(took / LONG + .49)))
            out |= {f'{what} {n} of {of}': round(took / of) for n in range(1, of + 1)}
    if items:
        out['search 1 of 1'] = ONCE['search']
    notes = ordinary.NOTES / f'{mod}.toml'
    if many := len(tomllib.loads(notes.read_text()).get('minecrafts_tabs', {})) if notes.exists() else 0:
        out['tabs 1 of 1'] = 8 * many
    texts = [file.read_text() for file in (REPO / 'mods' / mod).glob('assets/*/lang/en_us.json')]
    if keys := {key for text in texts for key in re.findall(r'"([\w.]*\bkey\.[\w.]*)"', text)}:
        out['keys 1 of 1'] = KEY * len(keys)
    if out or (REPO / 'mods' / mod / 'assets').exists():  # a mod that shows nothing can't change Minecraft's windows
        out['usual 1 of 1'] = ONCE['usual']
    return out


def read(piece):
    """('hand', (2, 3)) of 'hand 2 of 3'."""
    what, number, _, of = piece.split()
    return what, (int(number), int(of))
