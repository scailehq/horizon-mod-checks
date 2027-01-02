#!/usr/bin/env python3
"""How long a tick takes in both games, without the mod and with it, for one, many and very many copies of a scene.

    speed.py SCRIPT.toml --setup SETUP.toml --out FOLDER [--only SCENE]

SCRIPT.toml has one `[[scene]]` or more:

    name = "..."             what it shows
    copies = [100, 1000]     how many copies stand there; a new world for each, about 2 minutes
    apart = 2                blocks between two copies, which are placed in a square on a flat world
    do = ["..."]             the commands that make one copy, at its own place
    plain_do = ["..."]       instead of `do` without the mod, for a scene of the mod's own things: something of the
                             game itself that is as close as it gets
    count = "item"           a kind of entity that must still be there at the end, once for each copy
    at_most = 5000           with `count`: instead of all of them, no more than this may be left with the mod in, which
                             shows that the mod really did something
    row = "B12", up_to = 8   it may cost more than in Java: a row of PORT.md that a decision allows, and the most ms a tick it may cost
    dimensions, files        as in a world of the twin run

Instead of scenes it can say `nothing = "why"`, for a mod that does nothing by itself.

The game itself says how long its ticks take (`/tick query`). The games of a scene start together. After that only one clock runs at a time, first for the start of
each one and then in turns, a hundred ticks each, faster than usual so that more of them fit in the same time. A busy
computer makes the numbers worthless, so then nothing is measured. The others stand still, also for when one has to be read again.
The report is `speed.md` in the folder, `speed.json` for a program.
As soon as any native mod is there, Horizon does some work of its own, once for the whole pack. `--idle` is a game with
a mod in it that does nothing. Then ours is compared with that one, and what Horizon does by itself gets a column.
Work that is done once, such as drops that merge right after they fell, is over before that. So the slowest
tick of the first seconds counts too: that is the freeze a player would notice.
Ends with 0, with 1 when the mod costs clearly more than it does in Java, and with 2 when nothing could be measured.
"""
import argparse
import json
import re
import statistics
import subprocess
import sys
import time
import tomllib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from servers import ServerError, end_together
from twin import FLOOR, maker

USUAL = 5.2  # seconds the scene runs at the usual 20 ticks a second first: those are the ones a player would feel
RATE = 200  # ticks a second after that. A tick does the same work, only the waiting between two is shorter
WARM = 9, 15  # times 100 ticks before it counts, and seconds after which that is enough: Java compiles what it runs often, Horizon fills its lists
READINGS = 10, 5  # how many count, each of the last 100 ticks, and how many are enough when ticks are slow
LONG = 30  # seconds that all games together may take before that is enough
BUSY = 0.35  # part of the processor other programs may use at most
CLEARLY = 1.5, 1.0  # the mod costs clearly more than in Java: this many times as much, and this many milliseconds more
TRIES = 3  # how often a scene is played whose first seconds look slower the first time. The middle one of each number counts
AGAIN = 8  # and how many more readings of each game count when it looks slower while it runs, taken in turns
CAUGHT = 10  # seconds of the start that a play for just the first seconds writes down
AT_FIRST = 1.5, 100  # and the same for the slowest tick of the first seconds
TICK = 50  # milliseconds there are for one
SAME = 1.05  # two plays of the same game differ by about this much


class NotMeasured(RuntimeError):
    pass


def others_use(seconds=2):
    def now():
        numbers = [int(n) for n in Path('/proc/stat').read_text().split('\n', 1)[0].split()[1:]]
        return sum(numbers), numbers[3] + numbers[4]
    before = now()
    time.sleep(seconds)
    after = now()
    return 1 - (after[1] - before[1]) / (after[0] - before[0])


def calm(patience=60):
    """Waits until other programs leave the computer alone. Something can pass by, such as a computer that just started looking for
    updates of its own. Whoever stays longer spoils the numbers."""
    until = time.time() + patience
    while (busy := others_use()) > BUSY:
        if time.time() > until:
            raise NotMeasured(f'other programs use {busy:.0%} of the processor')


def memory(server):
    """MB that the server's processes really use: all that run in its folder."""
    total = 0
    for here in Path('/proc').glob('[0-9]*/cwd'):
        try:
            if here.readlink() == server.folder:
                total += int(re.search(r'VmRSS:\s+(\d+)', (here.parent / 'status').read_text())[1])
        except (OSError, TypeError):
            continue
    if total < 50_000:
        raise NotMeasured(f'the server seems to use {total} kB, so its processes were not found')
    return round(total / 1024)


def pack(scene, copies, with_mod):
    side = int(copies ** 0.5 + 0.999)
    do = scene['do'] if with_mod else scene.get('plain_do', scene['do'])
    lines = [f'execute positioned ~{(i % side - side // 2) * scene["apart"]} ~ ~{(i // side - side // 2) * scene["apart"]} run {c}'
             for i in range(copies) for c in do]
    parts = [lines[i:i + 10000] for i in range(0, len(lines), 10000)]  # a function has a limit
    files = {f'data/speed/function/p{i}.mcfunction': '\n'.join(part) for i, part in enumerate(parts)}
    return side, len(parts), {'speed': files | {
        'pack.mcmeta': '{"pack":{"description":"speed","min_format":1,"max_format":9999}}'}}


def query(answer):
    found = re.search(r'Average time per tick: ([\d.]+)ms.*?P95: ([\d.]+)ms.*?P99: ([\d.]+)ms', answer, re.S)
    if not found:
        raise NotMeasured(f'no times in {answer!r}')
    return tuple(map(float, found.groups()))


def hundred(mean):
    """Seconds to wait for 100 new ticks, when one takes so many milliseconds."""
    return min(USUAL, 0.1 * max(1000 / RATE, mean) * 1.04 + 0.05)  # in a very slow game most of them are new, as at the usual speed


def start(make, scene, copies, with_mod, folder):
    """A game with an empty world whose ground is there and whose clock stands still, as (the server, how many functions make the scene,
    its memory). Several can get ready beside each other, because nothing is measured yet."""
    side, parts, packs = pack(scene, copies, with_mod)
    world = {'files': scene.get('files', {}), 'properties': {}}
    server = make(world, with_mod, folder)
    server.setup['packs'] = packs  # a twin run without the mod has none, but this scene needs its own there too
    server.QUICK = ()  # here a run is long enough for Java's best code
    server.__enter__()
    try:
        reach = side * scene['apart'] // 2 + 16
        for rule in ('spawn_mobs false', 'doMobSpawning false', 'advance_weather false', 'doWeatherCycle false'):
            server.run('gamerule ' + rule)
        for x in range(-reach, reach + 1, 240):  # /forceload takes 256 chunks at a time
            for z in range(-reach, reach + 1, 240):
                server.run(f'forceload add {x} {z} {min(x + 239, reach)} {min(z + 239, reach)}')
        deadline = time.time() + 120
        for x, z in ((-reach, -reach), (reach, reach), (0, 0)):
            while 'not loaded' in server.run(f'execute positioned {x} {FLOOR} {z} run data get block ~ ~ ~').lower():
                if time.time() > deadline:
                    raise NotMeasured('the ground never loaded')
                time.sleep(0.5)
        server.run('tick freeze')
        return server, parts, memory(server)
    except BaseException:
        server.stop()
        raise


def stand_still(server):
    """A frozen game still looks at its players and at the console each tick, so at the usual speed again, or it would keep the computer busy."""
    server.run('tick freeze')
    server.run('tick rate 20')


def begin_with(started, only_first=False):
    """The first seconds of one side: how slow its slowest tick was. Its clock stands still again afterwards, when what is done just once is over.
    With `only_first` it stops after those: then there's no server left."""
    server, parts, empty = started
    try:
        calm()
        server.run('tick unfreeze')
        time.sleep(1)
        if only_first and server.engine == 'Horizon':
            server.run(f'horizon-report {CAUGHT}')  # these seconds were slow in an earlier play, so now it writes down what it does in them
        for part in range(parts):
            if 'nknown' in (said := server.run(f'execute positioned 0 {FLOOR + 1} 0 run function speed:p{part}')):
                raise NotMeasured(said)
        first = 0
        for _ in range(2):
            time.sleep(USUAL / 2)
            last = query(server.run('tick query'))
            first = max(first, last[2])  # of 100 ticks P99 is the slowest
        server.run(f'tick rate {RATE}')
        report = server.engine == 'Horizon' and not only_first and server.run('horizon-report 5')
        began = time.time()
        for _ in range(2 * WARM[0]):  # what was done at once falls out of the last 100 ticks after a while
            time.sleep(hundred(last[0]) / 2)
            last = query(server.run('tick query'))
            first = max(first, last[2])
            if time.time() > began + WARM[1]:
                break
        time.sleep(max(0, began + (CAUGHT if only_first else 6.5 if report else 0) - time.time()))  # until its report is written
        server.stop() if only_first else stand_still(server)
    except BaseException:
        server.stop()
        raise
    caught = sorted(server.folder.glob('reports/*.hzperf'))
    return {'first': first, 'memory_empty': empty, 'where': str(caught[-1]) if caught else ''}


def in_turns(servers, rounds, enough):
    """{side: [what `/tick query` says of 100 new ticks]} of games whose clocks stood still. They take turns, so whatever this computer does
    meanwhile hits them all alike."""
    last = {side: query(server.run('tick query'))[0] for side, server in servers.items()}
    found = {side: [] for side in servers}
    began = time.time()
    for number in range(rounds):
        if number >= enough and time.time() > began + LONG:
            break
        for side, server in servers.items():
            server.run(f'tick rate {RATE}')
            server.run('tick unfreeze')
            time.sleep(hundred(last[side]))  # by then the last 100 ticks are all new ones
            found[side].append(query(server.run('tick query')))
            last[side] = found[side][-1][0]
            stand_still(server)
    return found


def measure(servers, scene, copies, with_mod):
    """What each side costs while it runs. `with_mod` says which sides have the mod."""
    calm()
    found = {side: {'mean': statistics.median(r[0] for r in readings), 'p99': statistics.median(r[2] for r in readings),
                    'worst': max(r[2] for r in readings), 'memory': memory(servers[side])} for side, readings in in_turns(servers, *READINGS).items()}
    if kind := scene.get('count'):
        for side, server in servers.items():
            there = len(re.findall('has the following entity data', server.run(f'execute as @e[type={kind}] run data get entity @s Pos')))
            if there > scene['at_most'] and with_mod[side] if 'at_most' in scene else there != copies:
                raise NotMeasured(f'{there} of {copies} were left at the end')
    return found


def read_on(servers):
    """How long a tick takes in some games, once more."""
    return {side: statistics.median(r[0] for r in readings) for side, readings in in_turns(servers, AGAIN, 6).items()}


def slowest(reader, capture, mod):
    """What Horizon's own reader says about a capture: the parts of a tick, and the functions that take the most time."""
    if not reader or not capture:
        return 'Nothing: Horizon\'s reader for its captures (`--reader`) or the capture is missing.'
    done = subprocess.run([reader, 'summary', capture], capture_output=True, text=True)
    if done.returncode:
        raise NotMeasured(f'horizon-perf: {done.stderr[-500:]}')
    kept, on = [], False
    for line in done.stdout.splitlines():
        on = line.startswith(('tick phases', 'hot functions', 'by entity type', 'by block type')) or on and line.startswith(' ')
        if on:
            kept.append(re.sub(r' +\[\w:[^]]*\]$', '', line)[:140])
    if mod:
        done = subprocess.run([reader, 'query', 'hot', '--by', 'total', '--match', mod, '--limit', '8', capture], capture_output=True, text=True)
        found = json.loads(done.stdout)['rows'] if not done.returncode else []
        kept.append("the mod's own functions" + ('' if found else ': too quick to be seen'))
        kept += [f'  {row["full"].rpartition(f"{mod}::")[2][:48]:48} {row["self"]:8.2f} {row["total"]:13.2f}' for row in found]
    return '\n'.join(kept)


def slow_moment(reader, capture):
    """What Horizon did in its slowest ticks, by its own reader."""
    if not reader or not capture:
        return ''
    done = subprocess.run([reader, 'summary', capture, '--slow', '--side', 'server'], capture_output=True, text=True)
    return '\n'.join(line[:160] for line in (done.stdout or done.stderr).splitlines()[:70])


def clearly(java, port, limits):
    return port > java * limits[0] and port - java > limits[1]


def falls_behind(row):
    """Ours needs more than the time there is for a tick, and Java doesn't. A hair over it beside a Java that is a hair under it is the same."""
    return row['port']['mean'] > TICK >= row['java']['mean'] and row['port']['mean'] > SAME * row['java']['mean']


def judge(row):
    """`cost` is what the mod adds, and `any` what Horizon adds for any native mod. Less than nothing is noise."""
    def more_than(one, other, what='mean'):
        return max(0.0, row[one][what] - row[other][what])

    without = 'port_idle' if 'port_idle' in row else 'port_plain'
    cost = {'java': more_than('java', 'java_plain'), 'port': more_than('port', without), 'any': more_than(without, 'port_plain'),
            'java_first': more_than('java', 'java_plain', 'first'), 'port_first': more_than('port', without, 'first')}
    slower = clearly(cost['java'], cost['port'], CLEARLY) or clearly(cost['java_first'], cost['port_first'], AT_FIRST)
    return cost, 'slower' if slower or falls_behind(row) else 'fine'


def size(scene, copies):
    """The name of one size of a scene."""
    return f'{scene["name"]} x{copies}'


def chosen(scenes, only):
    """The scenes to play, each with the sizes that were asked for."""
    if not only:
        return scenes
    found = [{**scene, 'copies': [n for n in scene['copies'] if {scene['name'], size(scene, n)} & set(only)]} for scene in scenes]
    if unknown := set(only) - {name for scene in scenes for name in (scene['name'], *(size(scene, n) for n in scene['copies']))}:
        raise NotMeasured(f'no scene has that name: {", ".join(sorted(unknown))}')
    return [scene for scene in found if scene['copies']]


def middle(tries):
    """One row from several plays of the same scene: the middle one of every number, with all of them kept."""
    row = {**tries[0], 'tries': tries}
    for side in [side for side, said in tries[0].items() if isinstance(said, dict)]:
        row[side] = {what: statistics.median(t[side][what] for t in tries if what in t.get(side, ())) if isinstance(value, (int, float)) else value
                     for what, value in tries[0][side].items()}
    return row


def sure(tries):
    """What the middle ones will say whatever a third play measures, or None when that can still change it. With two plays the middle one of
    three can't leave the space between them, so the best and the worst that ours can still get are known."""
    said = set()
    for hopeful in (True, False):
        row = {}
        for side in [side for side, said_there in tries[0].items() if isinstance(said_there, dict)]:
            low = hopeful == (side in ('port', 'java_plain'))  # quick plays with our mod speak for it, and slow ones of Java with the original
            row[side] = {}
            for what in ('mean', 'first'):
                values = sorted(t[side][what] for t in tries if what in t.get(side, ()))
                row[side][what] = values[0 if low else -1] if len(values) == 2 else statistics.median(values)
        said.add(judge(row)[1])
    return said.pop() if len(said) == 1 else None


def played(play, sides, read_on, read_all=None):
    """A scene's plays as a list. `play(number, side, only_first)` plays the first seconds of one side, `read_all(sides)` then measures
    all of them in turns, and `read_on(sides)` reads some again.
    One reading can be slow by chance. So a mod that looks slower while it runs is read again in turns with the game without it, and the
    original only when ours is still slower then: those numbers count. What was slow in just the first seconds needs a new start, so
    that is played three times in all: Horizon's sides first, since most of the time it was one of those, and the original's only when
    ours is still slower then. Two plays are enough when no third could change the answer."""
    tries = [{side: play(1, side, False) for side in sides}]
    first = tries[0]
    for side, said in (read_all(sides) if read_all else {}).items():
        first[side] |= said

    def slow_while_it_runs():
        return clearly(judge(first)[0]['java'], judge(first)[0]['port'], CLEARLY) or falls_behind(first)
    ours, original = ('port', 'port_idle' if 'port_idle' in sides else 'port_plain'), ('java_plain', 'java')
    for some in (ours, original):
        if slow_while_it_runs():
            for side, mean in read_on(some).items():
                first[side] |= {'mean': mean, 'mean_at_first': first[side]['mean']}
    if slow_while_it_runs() or judge(first)[1] == 'fine':
        return tries
    tries += [{} for _ in range(TRIES - 1)]

    def again(number, some):
        tries[number - 1] |= {side: play(number, side, True) for side in some if side not in tries[number - 1]}
        return sure(tries)
    if not (again(2, ours) or again(3, ours)) or judge(middle(tries))[1] == 'slower':
        if not again(2, original):
            again(3, (*ours, *original))
    return [some for some in tries if some]


def table(rows):
    lines = ['| Scene | Copies | Java | Java with the mod | Horizon | Horizon with our mod | The mod costs, Java / ours | Horizon adds for any mod | It adds to the slowest tick of the first seconds, Java / ours | Slowest ticks, Java / ours | Memory, Java / ours |',
             '|---|---|---|---|---|---|---|---|---|---|---|']
    for r in rows:
        lines.append(f'| {r["scene"]} | {r["copies"]} | {r["java_plain"]["mean"]:.1f} ms | {r["java"]["mean"]:.1f} ms | '
                     f'{r["port_plain"]["mean"]:.1f} ms | {r["port"]["mean"]:.1f} ms | {r["cost"]["java"]:.1f} / {r["cost"]["port"]:.1f} ms'
                     f'{" **slower**" if r["verdict"] == "slower" else ""} | {r["cost"]["any"]:.1f} ms | {r["cost"]["java_first"]:.0f} / {r["cost"]["port_first"]:.0f} ms | {r["java"]["p99"]:.1f} / {r["port"]["p99"]:.1f} ms | '
                     f'{r["java"]["memory"]} / {r["port"]["memory"]} MB |')
    return '\n'.join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('script', type=Path)
    parser.add_argument('--setup', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--mod', help="its id, to name the mod's own functions")
    parser.add_argument('--reader', type=Path, help="Horizon's own program horizon-perf, which names the slowest parts")
    parser.add_argument('--only', action='append', help='play this scene, or only one size of it: "NAME x1000"')
    parser.add_argument('--idle', type=Path, help='the game with a mod in it that does nothing')
    args = parser.parse_args()
    setup, out = tomllib.loads(args.setup.read_text()), args.out.resolve()
    out.mkdir(parents=True)
    sides = {'java_plain': ('java', False), 'java': ('java', True), 'port_plain': ('horizon', False), 'port': ('horizon', True)}
    if args.idle:
        sides['port_idle'] = 'idle', False
        setup['idle'] = {**setup['horizon'], 'plain': str(args.idle)}
    rows, silent, where = [], [], ''
    try:
        scenes = chosen(tomllib.loads(args.script.read_text())['scene'], args.only)
        for number, scene in enumerate(scenes):
            for copies in scene['copies']:
                began, usual, open_ones = time.time(), 0, {}
                place = out / f'{number}-{copies}'

                def begin(side, number=1):
                    engine, with_mod = sides[side]
                    started = start(maker(setup, engine), scene, copies, with_mod, folder(side, number))
                    if number == 1:
                        open_ones[side] = started[0]
                    return started

                def folder(side, number):
                    return place.with_name(place.name + f'-{number}' * (number > 1)) / side

                def play(number, side, only_first):
                    said = begin_with(waiting.pop(side) if number == 1 else begin(side, number), only_first)
                    print(f'{scene["name"]}, {copies}, {side}: slowest tick at the start {said["first"]:.0f} ms', flush=True)
                    if only_first and side == 'port':
                        print(f'What ours does in its slowest ticks:\n{slow_moment(args.reader, said["where"])}', flush=True)
                    return said

                def read_all(some):
                    nonlocal usual
                    found = measure(open_ones, scene, copies, {side: sides[side][1] for side in some})
                    usual = time.time() - began  # playing it again is by chance, so nobody plans with that
                    print(f'{scene["name"]}, {copies}: ' + ', '.join(f'{side} {said["mean"]:.2f} ms and {said["memory"]} MB' for side, said in found.items()), flush=True)
                    return found

                def once_more(some):
                    means = read_on({side: open_ones[side] for side in some})
                    print(f'{scene["name"]}, {copies}, read again: ' + ', '.join(f'{side} {mean:.2f} ms' for side, mean in means.items()), flush=True)
                    return means
                try:
                    with ThreadPoolExecutor() as at_once:  # all get ready together, and then only one clock runs at a time
                        waiting = dict(zip(sides, at_once.map(begin, sides)))
                    time.sleep(USUAL)  # so that the slowest of the last 100 ticks is never one of getting ready
                    tries = [{'scene': scene['name'], 'copies': copies} | said for said in played(play, sides, once_more, read_all)]
                except (NotMeasured, ServerError) as error:  # the other scenes can still show that something is slow
                    print(f'Not measured: {size(scene, copies)}: {error}', flush=True)
                    silent.append(f'{size(scene, copies)}: {str(error)[-400:]}')
                    continue
                finally:
                    with ThreadPoolExecutor() as at_once:
                        list(at_once.map(lambda server: server.stop(), open_ones.values()))
                row = middle(tries) if len(tries) > 1 else tries[0]
                row['cost'], row['verdict'] = judge(row)
                rows.append(row | {'took': round(time.time() - began), 'again': round(time.time() - began - usual)})
        if rows:
            where = slowest(args.reader, rows[-1]['port']['where'], args.mod)
    except (NotMeasured, ServerError) as error:
        print(f'Not measured: {error}')
        return 2
    (out / 'speed.md').write_text(f'{table(rows)}\n\nWhere Horizon spends its time in the last scene with our mod:\n\n```text\n'
                                  f'{where}\n```\n')
    (out / 'speed.json').write_text(json.dumps(rows, indent=1))
    (out / 'not-measured.json').write_text(json.dumps(silent))
    print((out / 'speed.md').read_text())
    return 1 if any(r['verdict'] == 'slower' for r in rows) else 2 if silent else 0


if __name__ == '__main__':
    end_together()
    sys.exit(main())
