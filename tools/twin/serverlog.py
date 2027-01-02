"""Reads everything a server said since its first start, and how it ended."""
import gzip
import re

from servers import ENDED

GLUED = re.compile(r'(?<=[^\n])(?=\[\d\d:\d\d:\d\d\] \[)')  # two threads that write at the same moment leave out the end of a line
LINE = re.compile(r'^\[[\d:.]+\] \[(.*?)/(INFO|WARN|ERROR|FATAL)\](?: \[[^\]]*\])?: (.*)')
# What isn't a complaint: how busy this computer is, and what the script itself does
SLOW = 'regions: a merge took', 'regions: a split took', 'regions: a spare game took', '[Anticheat] Calibration warning'
BUSY = "Can't keep up! Is the server overloaded?"
MOJANG = 'Failed to request Minecraft Services public key'  # Mojang's site didn't answer this computer. The game asks it by itself, once at its start
NO_COMPLAINT = 'Chat, message commands, signs, books and anvil names are not filtered', BUSY, 'Rover_', *SLOW, MOJANG, '[lan] before play last minute: '  # the last one is a table that is mostly zeros
# Regions come and go because our own players fly around, more often the longer a play takes
OUR_FLIGHTS = re.compile(r'regions: region \d+ (split off|merged into) region \d+')
# Horizon repeats every answer and every word of a player as information. The twin run compares the answers themselves
TALK = 'System chat:', '[Not Secure]', '<', '[CHAT]'
DIED = re.compile(r'panicked at|memory allocation of|stack overflow|overflowed its stack|SIG(SEGV|ABRT|BUS|ILL)|the game stopped unexpectedly')
# Words of trouble, in lines that only call themselves information or have no form at all
BAD = re.compile(r"\b(lost|losing|skip(s|ped|ping)?|refus\w*|fail(s|ed|ure|ures)?|could ?n[o']t|cannot|can't|unable|missing|left out|ignored|ignoring|invalid|corrupt\w*|"
                 r'errors?|exceptions?|abort\w*|recovered|overflow\w*|not correct|dropped)\b', re.I)
OWN = re.compile(r'^\[[a-z][a-z0-9_]*\] ')  # how a mod of ours starts what it says by itself
STARTED = re.compile(r'\]: Done \([\d.]+s\)!')
GONE = re.compile(r'\b(lost|skipped|dropped|left out|missing|failed)\b', re.I)  # here the number matters too
OFTEN = 10, 20  # a complaint that the plain game has too is a new one when it comes this many times as often, and this many more
FLOOD = 300  # an ordinary line that only the mod's server says this often fills the log


def said(folder):
    """Every line of one server, the ones it packed away at each new start too. The console's text and the log repeat
    each other, so they come apart: ([lines of the console], [lines of the log])."""
    console = folder / 'twin-server.log'
    ended = folder / ENDED
    lines = [*(GLUED.sub(r'\n', console.read_text(errors='replace')).splitlines() if console.exists() else ()), *(ended.read_text().splitlines() if ended.exists() else ())]
    kept = []
    for path in sorted(folder.glob('logs/*.log.gz')):
        try:
            kept += gzip.decompress(path.read_bytes()).decode(errors='replace').splitlines()
        except (OSError, EOFError):  # it was killed while packing
            kept.append(f'the log {path.name} can\'t be read, so nobody knows what the server said')
    latest = folder / 'logs/latest.log'
    return lines, kept + (latest.read_text(errors='replace').splitlines() if latest.exists() else [])


def ways_of_ending(folder):
    path = folder / ENDED
    return path.read_text().splitlines() if path.exists() else []


def trouble(line):
    """What a line complains about, or None."""
    found = LINE.match(line)
    text = found[3] if found else line
    if text.startswith(NO_COMPLAINT) or 'leave was dropped' in text or text.endswith(('lost connection: Disconnected', 'lost connection: Server closed')):
        return None
    if DIED.search(line) or found and found[2] != 'INFO':
        return text
    if text.startswith(TALK):
        return None
    return text if BAD.search(text) or not found and (OWN.match(text) or text.startswith('the server ')) else None


class Heard:
    """What the servers of one set said: how often each kind of line came, and the biggest number in it."""

    def __init__(self, folder):
        self.complaints, self.ordinary, self.starts = {}, {}, 0
        for server in sorted(p for p in folder.glob('*') if p.is_dir()):
            both = said(server)
            self.starts += max(1, *(sum(bool(STARTED.search(line)) for line in lines) for lines in both))
            for kind, pick in ((self.complaints, trouble), (self.ordinary, ordinary)):
                sides = [self.counted(server, lines, pick) for lines in both]
                for key in dict.fromkeys(key for side in sides for key in side):
                    times, most, example = max((side[key] for side in sides if key in side), key=lambda s: s[0])
                    before = kind.get(key, (0, 0, example))
                    kind[key] = before[0] + times, max(before[1], most), before[2]

    @staticmethod
    def counted(server, lines, pick):
        out = {}
        for line in lines:
            if (text := pick(line)) is None:
                continue
            numbers = [int(n) for n in re.findall(r'\d+', text)]
            times, most, example = out.get(key := re.sub(r'\d+', '#', text), (0, 0, f'{server.name}: {text}'))
            out[key] = times + 1, max([most, *numbers]), example
        return out


def ordinary(line):
    found = LINE.match(line)
    return found[3] if found and found[2] == 'INFO' and not found[3].startswith((*TALK, *NO_COMPLAINT)) and not OUR_FLIGHTS.match(found[3]) else None


def crashes(folder):
    """What Horizon's servers of one set died of. In a real run it stops the check, so a planted mistake that does it is noticed."""
    return [line for path in sorted(folder.glob('*/twin-server.log')) for line in path.read_text(errors='replace').splitlines() if DIED.search(line)]


def new_complaints(port, plain, java=None):
    """Complaints that only come with the port, or much more often. Such a line can be the only sign that a part of the
    port never ran, as when Horizon refuses a call and skips the rest of the hook. What the original in `java` complains
    about in the same words is no news when our mod says it too."""
    ours, theirs, out = Heard(port), Heard(plain), []
    original = Heard(java).complaints if java and java.exists() else {}

    def far_more(now, before):
        before *= max(1, ours.starts / max(1, theirs.starts))  # what a server says at each start comes as often as it starts
        return now > before * OFTEN[0] and now > before + OFTEN[1]
    for key, (times, most, line) in ours.complaints.items():
        known = theirs.complaints.get(key)
        if not known and OWN.match(key):
            same = [times for said, (times, *_) in original.items() if said.endswith(OWN.sub('', key))]
            known = (sum(same), most) if same else None
        if not known:
            out.append(line + (f' ({times} times)' if times > 3 else ''))
        elif far_more(times, known[0]):
            out.append(f'{line} ({times} times, and {known[0]} in the other game)')
        elif GONE.search(line) and far_more(most, known[1]):
            out.append(f'{line} (up to {most}, and {known[1]} without the mod)')
    return out + [f'{line} ({times} times, which fills the log)' for key, (times, _, line) in ours.ordinary.items()
                  if key not in ours.complaints and times >= FLOOD and far_more(times, theirs.ordinary.get(key, (0,))[0])]
