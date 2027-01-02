"""How many servers play at once on this computer, over all the programs that start some.

Several checks of one mod play beside each other. Each asks here before it starts a server, so that together they never start more
than the computer can carry. A place is a locked file, so a program that breaks down gives its places back."""
import contextlib
import fcntl
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

PLACES = {
    'server': int(os.environ.get('TWIN_SERVERS', 6)),  # a server mostly waits for its next command, or for the next tick
    'pausing': 10,  # the game with pauses sleeps most of the time
    'starting': 3,  # but a server that starts uses all it can get
}
LOOK = 0.1  # seconds
# How many places can really be used depends on the computer and on what the servers do. On a computer that is too busy the games
# run behind, players are thrown out, and things look different that aren't. So one more only starts while this part of the
# processor has nothing to do, for so many seconds. The next one waits until the last one's start can be seen in that.
ROOMY = 2500  # megabytes that have to be free before one more starts: a server of ours takes about 600, Java's up to 2,000
FREE, WATCHED, SEEN = float(os.environ.get('TWIN_FREE', 0.2)), 1, 1.5


def folder():
    made = Path(os.environ.get('TWIN_ROOM') or Path(tempfile.gettempdir()) / f'twin-room-{os.getuid()}')
    made.mkdir(parents=True, exist_ok=True)
    return made


def lock(name, wait):
    """The locked file, or None when it's taken and nobody wants to wait."""
    file = (folder() / name).open('w')
    try:
        fcntl.flock(file, fcntl.LOCK_EX | (0 if wait else fcntl.LOCK_NB))
        return file
    except BlockingIOError:
        file.close()


def give_back(file):
    """Not only closed: a program that was started meanwhile holds the same file, and would keep the place, see apart.py."""
    fcntl.flock(file, fcntl.LOCK_UN)
    file.close()


def taken():
    """The places somebody plays in now."""
    there = []
    for name in (f'{kind}-{n}' for kind in ('server', 'pausing') for n in range(PLACES[kind])):
        file = lock(name, False)
        if file:
            give_back(file)
        else:
            there.append(name)
    return there


def idle():
    """The part of the processor that had nothing to do in the last seconds."""
    def now():
        numbers = [int(n) for n in Path('/proc/stat').read_text().split('\n', 1)[0].split()[1:9]]
        return sum(numbers), numbers[1] + numbers[3] + numbers[4]  # what is built meanwhile steps aside for a server, so it counts as nothing
    before = now()
    time.sleep(WATCHED)
    after = now()
    return (after[1] - before[1]) / max(1, after[0] - before[0])


def memory():
    """Megabytes that are free."""
    return int(next(line for line in Path('/proc/meminfo').read_text().splitlines() if line.startswith('MemAvailable')).split()[1]) // 1024


def when_there_is_time():
    """Waits until the computer can carry one more server, one after the other. The only one never has to wait."""
    last = folder() / 'last'
    door = lock('door', True)
    try:
        while len(taken()) > 1 and (last.exists() and time.time() - last.stat().st_mtime < SEEN or memory() < ROOMY or idle() < FREE):
            time.sleep(LOOK)
        last.touch()
    finally:
        give_back(door)


def tell(kind, asked, free, began):
    """One line about a place that was used, for whoever wants to know what a computer did all the time."""
    now, out = time.time(), sys.argv[sys.argv.index('--out') + 1] if '--out' in sys.argv[:-1] else sys.argv[0]
    with (folder() / 'timeline').open('a') as file:
        file.write(f'{time.strftime("%H:%M:%S", time.gmtime(asked))} {kind:8} waited {free - asked:4.0f} s for a place and {began - free:3.0f} s '
                   f'for the processor, took {now - began:4.0f} s: {"/".join(Path(out).parts[-2:])}\n')


@contextlib.contextmanager
def place(kind):
    """Waits for a free place of this kind, and holds it."""
    asked = time.time()
    while True:
        file = next(filter(None, (lock(f'{kind}-{n}', False) for n in range(PLACES[kind]))), None)
        if file:
            break
        time.sleep(LOOK)
    free = began = time.time()
    try:
        if kind != 'starting':
            when_there_is_time()
        began = time.time()
        yield
    finally:
        tell(kind, asked, free, began)
        give_back(file)


@contextlib.contextmanager
def all_of_it():
    """Waits until no server is left, and lets no other start. Everybody takes the places in the same order, so two that
    want this can't wait for each other."""
    held = []
    try:
        for kind in ('server', 'pausing'):
            held += [lock(f'{kind}-{n}', True) for n in range(PLACES[kind])]
        yield
    finally:
        for file in held:
            give_back(file)


if __name__ == '__main__':  # room.py PROGRAM ...: a program that starts servers itself plays when there is a place, one for all it starts
    with place('server'):
        sys.exit(subprocess.call([sys.executable, *sys.argv[1:]]))
