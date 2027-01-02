"""Cuts a world's situations in parts for several computers: `land (2 of 3)` is the second third of the world `land`.

With the clock running a server plays them in batches, and two regions that work at the same time is what finds a bug with
several threads. So a part has never fewer than FEWEST of those, each with a region of its own or more. (A part gets smaller when a way
of playing leaves one of its situations out, and all ways are cut at the same spots, because they share what the original did.)"""
import re

BATCH = 8  # cases played at once with the clock running: each has two players or more
FEWEST = 3  # and in a part of a world, when there are as many. Each has a region of its own, and another one that comes and goes
LANE = 2  # batches a server plays, when others can play the rest of its world beside it
JAVAS_LANE = 3  # Java takes long to start and much memory, but each batch takes it twice as long
LONG_WAIT = 240  # seconds of `!wait` a server does, when others can play the rest of its world beside it: waiting costs a computer nothing
NEVER_OPENS = 'the server has to refuse this world, so there is nothing to open again'
PART = re.compile(r'(.*) \((\d+) of (\d+)\)', re.S)


def read(name):
    """(the whole thing's name, which part, of how many)."""
    found = PART.fullmatch(name)
    return (found[1], int(found[2]), int(found[3])) if found else (name, 1, 1)


def named(name, part, parts):
    return f'{name} ({part} of {parts})' if parts > 1 else name


def batches(cases):
    """The cases of one world as they are played with the clock running, those that play `alone` last."""
    together, alone = [c for c in cases if not c.get('alone')], [[c] for c in cases if c.get('alone')]
    return [*(together[i:i + BATCH] for i in range(0, len(together), BATCH)), *alone]


def lanes(cases, batches_each=LANE):
    """What several servers on one computer play beside each other of a world whose clock runs: so many batches each. There a server mostly waits,
    so one that plays all batches of a big world one after another leaves the computer standing still."""
    parts = max(1, min(-(-len(batches(cases)) // batches_each), len(units(cases, True))))
    return [cut(cases, part + 1, parts, True) for part in range(parts)]


def waits(cases):
    """The seconds these situations say that they wait, one after another."""
    return sum(float(found[1]) for case in cases for step in case.get('do', ()) if isinstance(step, str) and (found := re.match(r'!wait ([\d.]+)', step)))


def waiting_lanes(cases):
    """The same as `lanes` for a world whose clock stands still, where every situation is a unit of its own. There only what waits long is shared
    out: six searches of two minutes each kept Nature's Compass' computer standing still for eleven minutes (January 2, 2027)."""
    parts = max(1, min(-(-int(waits(cases)) // LONG_WAIT), len(cases)))
    return [cut(cases, part + 1, parts, False) for part in range(parts)]


def units(cases, running):
    """What is never cut."""
    if not running:
        return [[c] for c in cases]
    together, alone = [c for c in cases if not c.get('alone')], [[c] for c in cases if c.get('alone')]
    many = max(1, len(together) // FEWEST)  # what is left over goes with the last ones
    return [*filter(None, (together[i * FEWEST:(i + 1) * FEWEST if i < many - 1 else None] for i in range(many))), *alone]


def cut(cases, part, parts, running):
    """The cases of one part. All parts together are all of them, each once."""
    whole = units(cases, running)
    if not 1 <= part <= parts <= max(1, len(whole)):
        raise ValueError(f'part {part} of {parts} can\'t be cut from {len(whole)}')
    return [c for i, unit in enumerate(whole) if i * parts // len(whole) == part - 1 for c in unit]
