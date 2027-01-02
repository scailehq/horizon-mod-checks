"""One computer builds a game that several need, and hands it to the others that play the same mod. ../public/games.sh brings it
from one to the other. Without that, as on our own computers, everybody builds their own.

GAMES is the folder: what this computer made for others goes in GAMES/out, and what others made comes in GAMES/in.
GIVES and GETS name the checks whose game this computer hands over or waits for.

The same way one computer hands over what the sound game said in the worlds where planted mistakes should show: `sound-twin-3` is the
play for `twin` of group 3. The others only build and play their mistakes, and compare when it arrives.
"""
import hashlib
import json
import shutil
import time
from pathlib import Path

BEGAN = time.monotonic()
PATIENCE = 480  # seconds after the checks began. After that a computer builds the game itself
PATIENCE_SOUND = 1500  # the same for a sound play, which takes ten minutes when the original has to play too
# How a computer says what it compared its mistakes with. join.py looks for the first in one report and for the second in another
FROM_ANOTHER, PLAYED_HERE = 'compared with the sound play of another computer:', 'compared with its own sound play:'


def mark(mod, key):
    """Only a game from the same files counts: those of one commit."""
    return [mod.env.get('GITHUB_SHA'), mod.env['TAG'], mod.id, mod.version, key]


def named(mod, key, what):
    return bool(mod.env.get('GAMES')) and key in mod.env.get(what, '').split()


def asked(mod, start, what):
    """The full name of what GIVES or GETS says about this, such as `sound-twin-3` for `sound-twin`, or None."""
    return next((key for key in mod.env.get(what, '').split() if key.rpartition('-')[0] == start and named(mod, key, what)), None)


def print_of(folder):
    """The fingerprint of what a sound play said."""
    return hashlib.sha256((folder / 'runs.json').read_bytes()).hexdigest()[:16]


def get(mod, key, patience=PATIENCE, file=None):
    """(the game another computer built for this check, what it said about it), or None when this one has to build it."""
    if not named(mod, key, 'GETS'):
        return None
    there = Path(mod.env['GAMES']) / 'in' / key
    while not there.exists():  # it is put there whole
        if time.monotonic() - BEGAN > patience:
            return None
        time.sleep(min(1, patience / 10))
    try:
        said = json.loads((there / 'said.json').read_text())
    except (OSError, ValueError):
        return None
    game = there / 'game' / (file or mod.engine.name)
    return (game, said['note']) if said['mark'] == mark(mod, key) and said['made'] and game.is_file() else None


def give(mod, key, game, note=''):
    """Puts a game where the others get it from. `game` is None when there is none, so that nobody waits for it."""
    if not named(mod, key, 'GIVES'):
        return
    there = Path(mod.env['GAMES']) / 'out' / key
    half = there.with_name(f'{key}.half')
    shutil.rmtree(half, ignore_errors=True)
    half.mkdir(parents=True)
    if game:
        shutil.copytree(game.parent, half / 'game')
    (half / 'said.json').write_text(json.dumps({'mark': mark(mod, key), 'made': bool(game), 'note': note}))
    half.rename(there)
