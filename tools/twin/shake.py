#!/usr/bin/env python3
"""Plays a healthy mod's situations several times on a busy computer, before the big test counts them (B482).

    shake.py SCRIPT.toml --setup SETUP.toml --out FOLDER [--plays 5] [--only SITUATION] [--world WORLD] [--engine java]

The same game with the same mod has to say the same each time. What doesn't is shaky: the test reads it at a wrong moment, or our mod has a
bug that comes and goes. This can't tell which of the two, so somebody looks. What comes out doesn't depend on Java, so Java only plays with
`--engine java`, which finds situations in which Java differs from itself. The clock stands still, as in the check `twin`.
Other programs keep the processor busy meanwhile, because a busy computer is where a wrong moment shows.
`shaky.json` in the folder says for each such situation how many plays differed, and where. Ends with 1 when there is one, with 2 when something didn't play.
"""
import argparse
import contextlib
import json
import os
import subprocess
import sys
import tomllib
from pathlib import Path

import breaks
import compare
import twin
from servers import end_together

LOAD = 'import time\nwhile True:\n    end = time.time() + .05\n    while time.time() < end: pass\n    time.sleep(.05)\n'  # each takes half a core


@contextlib.contextmanager
def busy(count):
    """Programs that take a part of the processor. They end with this one, however it ends."""
    some = [subprocess.Popen([sys.executable, '-c', f'import ctypes, signal\nctypes.CDLL(None).prctl(1, signal.SIGKILL)\n{LOAD}']) for _ in range(count)]
    try:
        yield
    finally:
        for one in some:
            one.kill()
            one.wait()


def shaky(script, cases, plays):
    """({situation: {plays that say something else than most, where}}, {situation: why it didn't play})."""
    found, not_played = {}, {}
    for case in cases:
        said = [json.loads(json.dumps(play.get(case['name']) or {'error': 'it is not there'})) for play in plays]
        if broken := [one['error'] for one in said if 'error' in one]:
            not_played[case['name']] = broken[0]
            continue
        drop = [one['path'] for one in [*script.get('ignore', []), *case.get('ignore', [])]]
        alike = []  # the plays in groups that say the same
        for number, one in enumerate(said):
            for group in alike:
                if not compare.compare(said[group[0]]['readings'], one['readings'], drop, script.get('tolerance', 0.0))['paths']:
                    group.append(number)
                    break
            else:
                alike.append([number])
        alike.sort(key=len, reverse=True)
        if len(alike) > 1:
            other = compare.compare(said[alike[0][0]]['readings'], said[alike[1][0]]['readings'], drop, script.get('tolerance', 0.0))
            found[case['name']] = {'differ': sum(map(len, alike[1:])), 'of': len(said), 'first_at': other['first'], 'where': other['paths'][:5]}
    return found, not_played


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('script', type=Path)
    parser.add_argument('--setup', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--plays', type=int, default=5)
    parser.add_argument('--only', action='append', default=[])
    parser.add_argument('--world', action='append', default=[])
    parser.add_argument('--engine', choices=('horizon', 'java'), default='horizon')
    args = parser.parse_args()
    if args.plays < 2:
        parser.error('one play can only be the same as itself: --plays 2 or more')
    script, setup, out = twin.load_script(args.script), tomllib.loads(args.setup.read_text()), args.out.resolve()
    out.mkdir(parents=True)
    script['running'], setup['horizon']['threads'] = False, 'off'
    cases = [c for c in script['case'] if 'off' not in c.get('not_with', {}) and 'cannot_tell' not in c and 'stops_because' not in c
             and 'stops_because' not in script['worlds'][c['world']]
             and (not args.only or c['name'] in args.only) and (not args.world or c['world'] in args.world)]
    if not cases:
        parser.error('no situation has that name or world')
    if args.engine == 'horizon' and not {'with_mods', 'mods'} & set(setup['horizon']):
        setup['horizon']['with_mods'] = breaks.export(setup['horizon'], out / 'build')
    make = twin.maker(setup, args.engine)
    with busy(max(1, (os.cpu_count() or 2) // 2)):
        said = twin.play_sets(script, cases, {f'{args.engine}-{n + 1}': (make, True, out / f'play-{n + 1}') for n in range(args.plays)}, go_on=True)
    found, not_played = shaky(script, cases, list(said.values()))
    (out / 'shaky.json').write_text(json.dumps({'shaky': found, 'not_played': not_played, 'situations': len(cases), 'plays': args.plays}, indent=1))
    for name, one in found.items():
        print(f'SHAKY         {name}: {one["differ"]} of {one["of"]} plays say something else, first at tick {one["first_at"]}: {", ".join(one["where"])}')
    for name, why in not_played.items():
        print(f'NOT PLAYED    {name}: {why[-300:]}')
    print(f'{len(cases) - len(found) - len(not_played)} of {len(cases)} situations said the same in all {args.plays} plays')
    return 2 if not_played else bool(found)


if __name__ == '__main__':
    end_together()
    sys.exit(main())
