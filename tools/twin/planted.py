#!/usr/bin/env python3
"""Plays a script on builds that were broken on purpose, and says which of those mistakes nobody noticed.

    planted.py SCRIPT.toml BREAKS.toml --setup SETUP.toml --reference FOLDER --out FOLDER

It is no part of twin.py, because every change in there makes the original play everything anew, and this never changes what a game says.
"""
import argparse
import contextlib
import functools
import json
import shutil
import sys
import threading
import time
import tomllib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import breaks
import switches
import twin
from rcon import RconError
from servers import ServerError, kill

MORE = 6  # how often a mistake with several threads is played again when it never showed, before it isn't proven. Ranged Pumps' showed in the third of three plays once, and the next time in none
AT_LEAST, TIMES = 300, 4  # seconds a server always gets, and how many times what the sound play of its world took
HUNG = 'hung.txt'
DIED, HANGS = 'our server broke down', 'it hangs'


SHAKY = 'The game with a switch for each mistake wasn\'t the sound one, so it plays again without any mistake:'
NOT_SOUND = 'The game with a switch for each mistake isn\'t the sound one, so each mistake gets a game of its own:'


class Games:
    """The games with the mistakes. All that can have a switch are in one game, so that it's built once, see switches.py. What the compiler
    doesn't take like that is built alone after all: first each half is tried."""
    def __init__(self, setup, folder):
        self.setup, self.folder, self.building = setup, folder, threading.Lock()  # one build already uses every core
        self.made, self.shared, self.tried = {}, [], 0

    def put_together(self, items):
        """Builds the shared game, or several when one doesn't compile."""
        if len(items) < 2:
            return
        self.tried += 1
        folder = self.folder / f'together-{self.tried}'
        try:
            made = breaks.together(items, self.setup, folder)
        except breaks.BuildError:
            shutil.rmtree(folder, ignore_errors=True)
            self.put_together(items[:len(items) // 2])
            self.put_together(items[len(items) // 2:])
        else:
            self.shared.append((items, made.pop(None)))
            self.made |= made

    def start(self, items):
        if source := self.setup.get('horizon', {}).get('source'):
            with self.building:
                self.put_together(switches.together(source, items))

    def of(self, item, folder, alone=False):
        """The setup with this mistake, and when its building began."""
        if 'setup' in item:
            return item['setup'], time.time()
        if item['name'] in self.made and not alone:
            return self.made[item['name']], time.time()
        with self.building:
            began = time.time()
            return breaks.build(item, self.setup, folder), began


def hung(place):
    return sorted(place.glob(f'*/{HUNG}'))


class Broke(Exception):
    """A play that ended before it said anything. `sign` is DIED, HANGS, or None when only the connection broke."""
    def __init__(self, sign, error, place):
        logs = [log.read_text(errors='replace').splitlines() for log in sorted(place.glob('*/twin-server.log'))]
        self.sign, self.last = sign, [line[:300] for log in logs for line in log[-3:]]
        super().__init__('\n'.join([f'{sign or "the connection broke"}: {str(error)[-600:]}', 'the last its log said:', *(self.last or ['nothing'])]))


def usual(reference, world):
    """Seconds the sound play of this world took, or None when nobody wrote that down."""
    took = [float(file.read_text()) for file in reference.glob('port*/*/took') if file.parts[-2] == world and file.parts[-3] != 'port-plain']
    return max(took, default=None)


@contextlib.contextmanager
def limited(make, limit):
    """A `make` for twin.play_all whose servers are stopped when they run longer than `limit(world folder's name)` says. Each world plays in a
    program of its own, so a file in its folder tells it, see `hung`."""
    over = threading.Event()

    def watch(server):
        while not over.wait(1):
            process, most = server.process, limit(server.folder.name)
            if process and process.poll() is None and most and time.time() - server.began > most:
                (server.folder / HUNG).touch()
                return kill(process.pid)

    def make_watched(*args):
        server = make(*args)
        threading.Thread(target=watch, args=(server,), daemon=True).start()
        return server
    try:
        yield make_watched
    finally:
        over.set()


def run_breaks(script, plan, setup, reference, out, only=(), every_world=False, at_once=5):
    """Plays the script on builds broken on purpose and says which breaks nobody noticed.

    A break of the original is compared with the sound original, a break of the port with the sound
    port. A break is done with at the first world that notices it, unless `every_world`, so only one
    that nobody notices costs a full run. A case marked `order_may_differ` only counts what is still different at the end, because
    that is all it would report in a real run.

    With several threads a mistake shows by chance. So it gets the pauses of shared.py, as in the check. The situations that can
    notice it (`by`, or all of the worlds in `try`) are played up to PLAYS times, until it shows. Each time is a start of its own on the ground
    where the sound game played them, as the check does it: on other ground the players have other names and stand elsewhere, and that alone
    is a difference (found with Curios, December 29, 2026). After that comes the whole script once, if it never showed, and then MORE plays with all that
    stands beside them in the check: Ranged Pumps' pump alone has one region, and the main thread, which knows everything, did it each time (January 2, 2027). A mistake that still doesn't show isn't proven to be harmless or impossible.

    The sound run can still be on its way from another computer, see ../workshop/games.py. Only the comparing waits for it, not the
    building and playing: whatever could still be needed is played meanwhile, each mistake in turn. Once it's there, a play stops at the first
    reading that differs, because up to there it was the same play as the sound one.

    A play whose connection or server broke, or that ran far longer than the sound one (see `limited`), says nothing yet. Such a mistake is
    played once more after all the others, alone on the computer. Dying twice or hanging twice is the mistake showing, because the sound
    game never does."""
    @functools.cache
    def sound():
        return json.loads((twin.there_now(reference) / 'runs.json').read_text())
    places, games = threading.Semaphore(at_once), Games(setup, out)
    running = script.get('running', False)

    def notices(case, broken):
        name = case['name'].rpartition(' #')[0] or case['name'] if running else case['name']
        if not running:
            if 'cannot_tell' in case:  # chance decides there, or Horizon itself: it can differ without the mistake too, and the check wouldn't call it different
                return False
            return twin.caught(script, case, (sound()['java'][0] if broken['side'] == 'java' else sound()['port'])[case['name']],
                               broken[case['name']])[0]
        runs = {'java': [r[name] for r in sound()['java'] if name in r], 'port': broken[case['name']],
                'java_plain': sound()['java_plain'].get(name), 'port_plain': sound()['port_plain'].get(name)}
        return twin.noticed_with_threads(script, case, runs)

    def there():
        return (reference / 'runs.json').exists() or reference.with_name(f'{reference.name}.none').exists()

    def stop_if_noticed(batch, engine):
        """One difference is enough, so the rest of that world isn't played. What only counts at the end is never judged before."""
        if not (reference / 'runs.json').exists():  # still on its way
            return
        right, found = sound()['java'][0] if engine == 'java' else sound()['port'], []
        for play in batch:
            case, since, until = play['case'], play.get('judged', 0), len(play['readings'])
            play['judged'] = until
            if since < until and case['name'] in right and not {'cannot_tell', 'order_may_differ'} & set(case):
                one, other = ({'readings': readings[since:until]} for readings in (right[case['name']]['readings'], play['readings']))
                if twin.caught(script, case, one, other)[0]:
                    found.append(case['name'])
        if found:
            raise twin.Enough(found)

    def attempt(number, item, before=None, alone=False, quiet=False):
        """Plays one mistake. With `quiet` once more only where it should show. `before` is how the first try broke, when this is the second. With `alone` it gets a game of its own."""
        begin = time.time()
        engine, folder = item['side'], out / f'{number:02}{"-alone" if alone else ""}{"-again" if before else ""}{"-quiet" if quiet else ""}'
        entry, waited = {'name': item['name'], 'side': engine, 'noticed': [], 'error': None, 'plays': 0}, []

        def wait_for_sound():
            since = time.time()
            places.release()  # another mistake can be played meanwhile
            try:
                sound()
            finally:
                places.acquire()
            waited.append(time.time() - since)

        def play_broken(cases, place):
            """What the broken game said, and the names of what noticed it before anything is compared."""
            def limit(folder):
                world = twin.world_of(script, folder)
                if not (reference / 'runs.json').exists():  # nobody knows yet how long is long
                    return None
                own = sum(c['world'] == world for c in script['case'])
                more = max(1, sum(c['world'] == world for c in cases) / max(1, own))  # with regions the same ones are played again and again
                return max(AT_LEAST, TIMES * more * (usual(reference, world) or 0))
            play = script if running or every_world else {**script, 'after_reading': lambda batch: stop_if_noticed(batch, engine)}
            try:
                with limited(twin.maker(built, engine), limit) as make:
                    broken = twin.play_all(play, cases, make, True, place)
                return cases, place, broken, []
            except twin.Enough as enough:
                return cases, place, None, enough.args[0]
            except (ServerError, RconError, OSError) as error:  # such as players thrown out because their region died, or all of it
                died = twin.broke_down(place)
                if hung(place) or isinstance(error, TimeoutError) or 'a tick never finished' in str(error):
                    raise Broke(HANGS, error, place) from error
                if not running or not died and 'threw out' not in str(error):
                    raise Broke(DIED if died else None, '\n'.join([*died[:1], str(error)]), place) from error
                return cases, place, None, [f'{cases[0]["world"]}: {line[:200]}' for line in died[:1] or [str(error)]]

        def judge(cases, place, broken, found):
            """The names of the cases that notice it. The sound run has to be there."""
            if broken:
                found = [c['name'] for c in cases if notices(c, {**broken, 'side': engine})]
            if running:
                found += [f'log: {line[:200]}' for line in twin.unexpected(twin.without_pauses(twin.new_complaints(place, reference / 'port-plain', reference / 'java-1')), setup)[0]]
            return found

        try:
            built, begin = games.of(item, folder / 'build', alone)  # not while it waits for the others
            # Only the order, a break nobody notices still plays them all: first where its maker says that it shows
            likely, plays, unjudged = item.get('try') or {c['world'] for c in script['case'] if c['name'] in item.get('by', [])}, [], []
            if running:
                able = [c for c in script['case'] if (c['name'] in item['by'] if 'by' in item else c['world'] in likely)]
                if not able:
                    raise twin.ScriptError('no situation of that name or world is played with regions')
                entry['situations'] = len(able)
                plays = [([{**c, 'name': f'{c["name"]} #{n}'} for c in able], folder / f'again{n}') for n in range(1, twin.PLAYS + 1)]
            plays += [(cases, folder / 'once') for world in sorted(item.get('worlds', script['worlds']), key=lambda name: name not in likely)
                      if (not quiet or world in likely) and (cases := [c for c in script['case'] if c['world'] == world])]
            if running and not str(item.get('never_seen', '')).strip():  # one that shows in a third of the plays doesn't show in three of them that often
                beside = twin.with_neighbours(script['case'], {c['name'] for c in able}, True)  # a single region can stay with the main thread every time
                plays += [([{**c, 'name': f'{c["name"]} #{n}'} for c in beside], folder / f'again{n}') for n in range(twin.PLAYS + 1, twin.PLAYS + MORE + 1)]
            for cases, place in plays:
                if entry['noticed'] and not every_world:
                    break
                unjudged.append(play_broken(cases, place))
                if place.name != 'once':
                    entry['plays'] += sum(c['name'].rpartition(' #')[0] in {own['name'] for own in able} for c in cases)
                if there():
                    wait_for_sound()
                    while unjudged and (every_world or not entry['noticed']):
                        entry['noticed'] += judge(*unjudged.pop(0))
                else:  # it plays on meanwhile, in turn with the others
                    places.release()
                    places.acquire()
            if unjudged:
                wait_for_sound()
                while unjudged and (every_world or not entry['noticed']):
                    entry['noticed'] += judge(*unjudged.pop(0))
        except Broke as broke:
            entry['error'], entry['broke'] = str(broke)[-1500:], broke.sign or 'the connection'
            if before and broke.sign and before['broke'] == broke.sign:
                try:
                    wait_for_sound()  # it has to be there and sound, or nothing can be said
                    entry['noticed'], entry['error'] = [f'{broke.sign}, twice: {" | ".join(broke.last[-1:])}'], None
                except twin.ScriptError as error:
                    entry['error'] = str(error)
        except (ServerError, twin.ScriptError, RconError, OSError, breaks.BuildError) as error:
            entry['error'] = str(error)[-1500:]
        shutil.rmtree(folder / 'build', ignore_errors=True)  # a built game is over a gigabyte
        if before:
            entry['first_try'] = before['error']
        state = 'AGAIN' if 'broke' in entry and not before else 'ERROR' if entry['error'] else 'caught' if entry['noticed'] else 'NOT PROVEN' if running else 'MISSED'
        often = f' of {entry["plays"]} plays' if running else ' cases'
        if 'setup' not in item:
            print(f'{state:10} {item["name"]} ({engine}): {len(entry["noticed"])}{often}', flush=True)
        entry['took'] = round(time.time() - begin - sum(waited))
        return entry

    chosen = [(i + 1, b) for i, b in enumerate(plan['break'])
              if (b['name'] in only if only else b.get('threads', False) == running)]
    def in_turn(numbered, **how):
        with places:
            return attempt(*numbered, **how)

    def same_as_sound(number, made, worlds):
        """The situations in which the game with all the switches off isn't always the sound one: what they noticed says nothing. None when it
        never is. One that differs once and not the second time came out like that by chance. Building every mistake alone for it cost
        Curios eight minutes (January 2, 2027)."""
        shaky = []
        for again in range(2) if worlds else ():
            said = in_turn((number + 20 * again, {'name': 'no mistake at all', 'side': 'horizon', 'setup': made, 'worlds': worlds}))
            if not said['noticed'] and not said['error']:
                break
            print(f'{NOT_SOUND if again else SHAKY} {said["error"] or ", ".join(said["noticed"])}', flush=True)
            if again and (said['error'] or not shaky or set(shaky) & set(said['noticed'])):
                return None
            shaky += said['noticed']
        return set(shaky)

    def may_show(items):
        return {c['world'] for c in script['case'] for item in items if c['name'] in item.get('by', []) or c['world'] in item.get('try', [])}
    games.start([item for _, item in chosen])
    with ThreadPoolExecutor(len(chosen) + len(games.shared) or 1) as pool:
        first = [pool.submit(same_as_sound, 900 + n, made, may_show(items)) for n, (items, made) in enumerate(games.shared)]
        results = list(pool.map(in_turn, chosen))
        at = {item['name']: i for i, (_, item) in enumerate(chosen)}
        for n, (items, made) in enumerate(games.shared):
            noticed, where = {name for item in items for name in results[at[item['name']]]['noticed']}, {c['name']: c['world'] for c in script['case']}
            # One that broke the server doesn't say in which world
            showed = {where[name] for name in noticed} if noticed <= set(where) else {c['world'] for c in script['case']}
            shaky = first[n].result()
            more = same_as_sound(950 + n, made, showed - may_show(items)) if shaky is not None else None
            alone = [item for item in items if more is None or (by := set(results[at[item['name']]]['noticed'])) and by <= shaky | more]
            for item, said in zip(alone, pool.map(lambda item: in_turn(chosen[at[item['name']]], alone=True), alone)):
                results[at[item['name']]] = said
    for i, first in enumerate(results):
        if 'broke' in first:
            print(f'{first["name"]} is played once more, alone, because the first try broke: {first["error"]}', flush=True)
            with places:
                results[i] = attempt(*chosen[i], before=first)
    for i, missed in enumerate(results) if not running else ():
        _, item = chosen[i]
        if not missed['noticed'] and not missed['error'] and may_show([item]):
            # Nature's Compass searches for so many seconds of a fast computer. On a busy one the search was still going on when the situation
            # had waited long enough, and then two of its mistakes didn't show that test 1 had noticed (January 2, 2027)
            print(f'{item["name"]} is played once more where it should show, with nothing beside it', flush=True)
            with places:
                once_more = attempt(*chosen[i], quiet=True)
            if once_more['noticed']:
                results[i] = once_more | {'took': missed['took'] + once_more['took']}
    for folder in out.glob('together-*'):
        shutil.rmtree(folder, ignore_errors=True)
    ran = [r for r in results if not r['error']]
    print(f'{sum(bool(r["noticed"]) for r in ran)} of {len(ran)} breaks caught, '
          f'{len(results) - len(ran)} could not be tried')
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('script', type=Path)
    parser.add_argument('plan', type=Path)
    parser.add_argument('--setup', type=Path, required=True)
    parser.add_argument('--reference', type=Path, required=True, help='the --out folder of a sound run. It may still be coming: a FOLDER.none beside it says that it won\'t')
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--only', action='append', default=[])
    parser.add_argument('--threads', choices=('off', 'regions'), default='off',
                      help='regions: the breaks marked `threads = true`, with pauses at what regions share; --reference was played that way too')
    parser.add_argument('--world', action='append', default=[], help='only this world, when --reference has no other. A break nobody notices there is told as missed')
    parser.add_argument('--every-world', action='store_true', help='count all cases that notice a break')
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True)
    script, setup = twin.load_script(args.script), tomllib.loads(args.setup.read_text())
    script['running'], setup['horizon']['threads'] = args.threads == 'regions', args.threads
    script['case'] = [c for c in script['case'] if args.threads not in c.get('not_with', {}) and (not args.world or c['world'] in args.world)]
    results = run_breaks(script, tomllib.loads(args.plan.read_text()), setup, args.reference, out, args.only,
                         args.every_world, **({'at_once': 2} if script['running'] else {}))
    (out / 'breaks.json').write_text(json.dumps(results, indent=1))
    return 1 if any(not r['noticed'] and not r['error'] for r in results) else 2 if any(r['error'] for r in results) else 0


if __name__ == '__main__':
    sys.exit(main())
