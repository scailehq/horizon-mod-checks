#!/usr/bin/env python3
"""Joins the parts of one full run that were played on several computers.

    tools/workshop/join.py REPORT.json...            # prints the report, and ends like checks.py does
    tools/workshop/join.py --save REPORT.json...     # and saves it for the map, on the computer that has the project's files
    tools/workshop/join.py --just mistakes --proofs REPORT.json...   # a run of only that check, and the proofs of its planted mistakes are saved

Each part is the report.json of one `checks.py MOD --pieces ...`, see split.py. It is strict: every piece of a full run has to
be there exactly once, or its check is NOT TESTED. After a repair a world may also be missing when worlds.py says that its last answer still counts, so a computer that broke off can't make a run look good. When several
parts did the same check, the worst answer counts. And parts that saw other files, another Horizon build or another mod are
refused.
"""
import argparse
import collections
import json
import os
import re
import sys
from pathlib import Path

import checks
import cut
import games
import worlds
from checks import CHECKS, FAIL, NOT_PROVEN, NOT_TESTED, PASS, SKIPPED

WORST = (FAIL, NOT_TESTED, NOT_PROVEN, PASS, SKIPPED)
LEFT_OUT = 'not asked for'


class Mixed(ValueError):
    pass


def counted(pieces):
    """({piece: how often it was done}, [what is missing of those that were cut]). One that was cut was done as often as its rarest part."""
    found, cuts = collections.Counter(), {}
    for piece in pieces:
        whole, part, of = cut.read(piece)
        if of == 1:
            found[whole] += 1
        else:
            cuts.setdefault(whole, {}).setdefault(of, collections.Counter())[part] += 1
    gone = []
    for whole, ways in cuts.items():
        for of, parts in ways.items():
            gone += [cut.named(whole, n, of) for n in range(1, of + 1) if not parts[n]]
            # Doubled parts, or parts of two ways of cutting, count as done more than once
            found[whole] += max(parts.values()) if all(parts[n] for n in range(1, of + 1)) else 0
    return found, gone


def good(rows, expected, done, silent, where):
    """The pieces that passed in a check that didn't as a whole: played exactly once, and only by computers where all of it passed."""
    bad = [r for r in rows if r['status'] != PASS]
    if any(not r.get('pieces') for r in bad):  # it broke in what it only played for something else, and nobody knows in which world
        return []
    lost = {cut.read(p)[0] for r in bad for p in r['pieces']}
    return [p for p in expected if done[p] == 1 and p not in lost and not (silent and (p not in where or where[p] & set(silent)))]


def joined(key, title, rows, expected, situations=None, kept=None, where=None):
    """One check's answer from all computers. `expected` is every piece of it: each has to be there exactly once. A computer
    can also have played it only as the base for something else; that adds no piece, but when it failed there it counts.
    `kept` are pieces whose answer from an earlier run still counts, see worlds.py: {piece: {run, situations, different}}."""
    if not rows:
        return {'check': key, 'name': title, 'status': NOT_TESTED, 'note': 'no computer gave an answer', 'details': [], 'took': 0,
                **({'passed': [*still], 'kept': still} if (still := {p: kept[p]['run'] for p in sorted(kept or ()) if p in expected}) else {})}
    worst = min(rows, key=lambda r: WORST.index(r['status']))
    if all('pieces' not in r for r in rows):  # whole checks, such as one that was done again here
        return worst
    done, parts_gone = counted(piece for r in rows for piece in r.get('pieces', expected))
    if strange := set(done) - set(expected):
        raise Mixed(f'nobody knows these pieces: {", ".join(sorted(strange))}')
    main = [r for r in rows if r.get('pieces', expected)]
    said = {**worst, 'took': max(r['took'] for r in rows), 'details': list(dict.fromkeys(d for r in rows for d in r['details'])),
            'note': '; '.join(dict.fromkeys(r['note'] for r in main if r['note']))}
    if all(found := [re.fullmatch(r'(\d+) of (\d+) noticed', r['note']) for r in main if r['note']]) and len(found) > 1:
        said['note'] = f'{sum(int(f[1]) for f in found)} of {sum(int(f[2]) for f in found)} noticed'
    if any('different' in r for r in rows):
        every = [one for r in rows for one in r.get('different', ())]
        said['different'] = [one for i, one in enumerate(every) if one not in every[:i]]
    whys = [r.get('explained') for r in rows if r['status'] == NOT_PROVEN]
    said.pop('explained', None)
    # What was played now counts, also when it could have been kept
    kept = {p: about for p, about in (kept or {}).items() if p in expected and not done[p] and not any(cut.read(g)[0] == p for g in parts_gone)}
    missing, twice = [p for p in expected if not done[p] and p not in kept], [p for p in expected if done[p] > 1]
    told = [f'{len(expected) - len(missing) - len(twice) - len(kept)} of {len(expected)} pieces done exactly once'] if len(expected) > 1 or missing or twice else []
    if kept:
        said['kept'] = {p: about['run'] for p, about in sorted(kept.items())}
        told += [f'{len(kept)} not played again, nothing they depend on changed since the run of {" and ".join(sorted({about["run"] for about in kept.values()}))}']
        if before := [one for about in kept.values() for one in about['different']]:
            every = [*said.get('different', []), *before]
            said['different'] = [one for i, one in enumerate(every) if one not in every[:i]]
    said['note'] = '. '.join([*told, *([said['note']] if said['note'] else [])])
    said['details'] += [f'no answer: {p}' for p in missing] + [f'done {done[p]} times: {p}' for p in twice] + [f'no answer: {p}' for p in parts_gone]
    # Every computer left it out for one and the same reason, such as the first version: then there is nothing to have an answer about
    same_reason = main and all(r['status'] == SKIPPED and r['note'] and r['note'] == main[0]['note'] for r in main)
    situations = (situations or set()) - {one for about in kept.values() for one in about['situations']}
    silent = []
    if situations and not same_reason and (silent := sorted(situations - {one for r in main for one in r.get('situations', ())})):
        said['details'] += [f'no answer about {len(silent)} of {len(situations)} situations: {", ".join(silent)}'[:600]]
        missing = missing or silent
    missing = missing or parts_gone
    said.pop('situations', None)
    if (missing or twice) and said['status'] != FAIL:
        said['status'] = NOT_TESTED
    skipped = [r for r in main if r['status'] == SKIPPED]
    if skipped and len(skipped) != len(main) and said['status'] not in (FAIL, NOT_TESTED):
        said['status'] = NOT_TESTED  # what passed elsewhere says nothing about these
        said['details'] += [f'skipped on one computer and not on another: {", ".join(r.get("pieces", expected))}. {r["note"]}' for r in skipped]
    if key in worlds.KEEPS and said['status'] in (FAIL, NOT_TESTED) and (passed := sorted({*good(rows, expected, done, silent, where or {}), *kept})):
        said['passed'] = passed
    if said['status'] == NOT_PROVEN and all(whys):
        said['explained'] = [why for part in whys for why in part]
    return said


def seen(parts):
    """The fingerprints of the whole run: each check's from the parts that did it. The public project hasn't got the files of
    a check it doesn't do, so what a part says about a check it left out doesn't matter."""
    marks = {'mod': parts[0]['marks']['mod'], 'checks': {}}
    for part in parts:
        if part['marks']['mod'] != marks['mod']:
            raise Mixed('the parts are not of the same run: they saw other files of the mod')
        for row in part['checks']:
            if row['note'] != LEFT_OUT:
                key, mark = row['check'], part['marks']['checks'].get(row['check'])
                if marks['checks'].setdefault(key, mark) != mark:
                    raise Mixed(f'the parts are not of the same run: "{key}" was not the same check everywhere')
    return marks


def one_test(parts):
    """Which test all parts were played with, as each says itself. The files here can be newer ones by now, so they don't count."""
    told = [part.get('played with') for part in parts]
    if not all(told):
        raise Mixed('a part doesn\'t say which test it was played with')
    if any(one != told[0] for one in told):
        raise Mixed('the parts were played with different tests')
    return told[0]


def compared(parts):
    """The parts without the answers about planted mistakes that were compared with the sound play of another computer, when none here played
    that very one and passed: that computer broke off, or a check failed there. Nobody knows what those say, so their pieces have no answer."""
    told = [(part, line.split()) for part in parts for r in part['checks'] if r['check'] == 'mistakes' for line in r['details']
            if line.startswith((games.FROM_ANOTHER, games.PLAYED_HERE))]
    good = {(mode, mark) for part, (*said, mode, mark) in told if ' '.join(said) == games.PLAYED_HERE
            and any(r['check'] == mode and r['status'] == PASS for r in part['checks'])}
    lost = {id(part) for part, (*said, mode, mark) in told if ' '.join(said) == games.FROM_ANOTHER and (mode, mark) not in good}
    return [{**part, 'checks': [r for r in part['checks'] if r['check'] != 'mistakes']} if id(part) in lost else part for part in parts]


def join(parts, expected, situations=None, kept=None, where=None):
    """One list of results with every check there is, from the reports of the parts and every piece of a full run. `situations` are
    all that each check has to have an answer about, `kept` is what nobody had to play again, and `where` has
    the situations of each world: {piece: {situation}}."""
    if not parts:
        raise Mixed('no parts')
    for what in ('mod', 'version', 'build'):
        if any(part[what] != parts[0][what] for part in parts):
            raise Mixed(f'the parts are not of the same run: they differ in "{what}"')
    seen(parts)
    parts = compared(parts)
    packed = {r['note'] for part in parts for r in part['checks'] if r['check'] == 'package' and r['status'] == PASS}
    if len(packed) > 1:  # each computer packs it itself
        raise Mixed(f'the computers did not play the same package: {", ".join(sorted(packed))}')
    return [joined(key, title, [r for part in parts for r in part['checks'] if r['check'] == key and r['note'] != LEFT_OUT],
                   [p for p in expected if p.partition('/')[0] == key], (situations or {}).get(key), kept, where) for key, (title, *_) in CHECKS.items()]


def relied(parts, keys):
    """The planted mistakes that a part didn't play because of an old proof. Every one has to fit the files here."""
    found = {}
    for row in (r for part in parts for r in part['checks'] if r['check'] == 'mistakes'):
        for name, key in row.get('relied', {}).items():
            if keys.get(name) != key:
                raise Mixed(f'the proof of the planted mistake "{name}" is about other files than these')
            found[name] = key
    return found


def of_worlds(mod):
    return {f'{key}/{script.stem}:{world}': {f'{script.stem}: {case["name"]}' for case in cases}
            for key in worlds.KEEPS for script in mod.scripts_there() for world, cases in checks.situations(script, key).items()}


def still_good(mod, told=None):
    """What nobody had to play again, looked up here and not told by the one who picked. With the situations of each world. Only GitHub's own
    report, which nobody saves, goes by what it was `told`: the earlier runs aren't there."""
    found, where = {}, of_worlds(mod)
    there = worlds.kept(mod.id, mod.env['TAG']) if told is None else {p: {'run': 'before', 'different': []} for p in told}
    for piece in worlds.of_checks(there, checks.every_piece(mod), worlds.KEEPS):  # never all worlds of a check, as when it was picked
        about = there[piece]
        names = {name.partition(': ')[2] for name in where[piece]}
        # What differs is saved without its world, so only by the name of the situation
        found[piece] = {'run': about['run'], 'situations': where[piece],
                        'different': [{k: v for k, v in one.items() if k != 'check'} for one in about['different'] if one.get('where') in names]}
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('report', nargs='*', type=Path)
    parser.add_argument('--save', action='store_true', help='for the map. With --just the answers come on top of what is saved already')
    parser.add_argument('--just', action='append', default=[], choices=CHECKS, help='tell only about this check, because the run played no other. Can be repeated')
    parser.add_argument('--proofs', action='store_true', help='save which planted mistakes were noticed, for the next runs')
    parser.add_argument('--after-fixes', action='store_true', help='with --just and --save: refuses when a repair can touch more than was played')
    parser.add_argument('--told', type=json.loads, default=[], metavar='LIST', help='the worlds that this run was told to leave out. Only for a report that nobody saves')
    # A run of only some checks is never a full run
    args = parser.parse_args()
    if args.told and (args.save or args.proofs or args.after_fixes):
        parser.error('what is saved looks up by itself what was left out')
    try:
        parts = [json.loads(path.read_text()) for path in args.report]
        env = os.environ | checks.workshop()
        mod = checks.Mod(parts[0]['mod'], env, Path())
        results = join(parts, checks.every_piece(mod, relied(parts, mod.keys)), checks.every_situation(mod),
                       still_good(mod) if args.after_fixes else still_good(mod, args.told) if args.told else None, of_worlds(mod))
    except (OSError, ValueError, KeyError, IndexError) as error:
        print(f'NOT TESTED: the parts can\'t be joined: {error}')
        return 2
    one = parts[0]
    left = {}
    if args.just and args.save:  # what these can't be touched by counts from the run before, also when only some of the others were played
        why, left = checks.after_fixes(one['mod'], one['build'])
        if args.after_fixes and (lost := sorted(set(why) - set(args.just))):
            print(f'NOT TESTED: the repair can also touch {", ".join(lost)}, and nobody played that')
            return 2
        left = {key: kinds for key, kinds in left.items() if key not in args.just}
    if args.just:
        results = [r for r in results if r['check'] in args.just]
    print(checks.report(f'{one["title"]}, from {len(parts)} computers', results, one['build'], Path('the part of each check')))
    if args.proofs and not checks.saved.only_a_try(one_test(parts)):
        print(f'{checks.keep_proofs(one["mod"], env, [r for part in compared(parts) for r in part["checks"]])} proofs saved')
    if args.save:
        here = checks.saved.here(one['mod'])
        played = seen(parts)
        # A check that no computer gave an answer about has no fingerprint here, and is saved as NOT TESTED
        blank = {r['check'] for r in results if r['status'] == NOT_TESTED}
        if played['mod'] != here['mod'] or any(here['checks'].get(key) != mark for key, mark in played['checks'].items()) \
                or not args.just and here['checks'].keys() - played['checks'].keys() - blank:
            print('NOT SAVED for the map: the mod or the checks here are not the ones that were played')
            return 2
        try:
            test = one_test(parts)
        except Mixed as error:
            print(f'NOT SAVED for the map: {error}')
            return 2
        if checks.saved.only_a_try(test):  # test and mod aren't to blame for each other yet: no proof, no place on the map
            file = checks.saved.save(one['mod'], one['version'], one['build'], here, results, CHECKS, left, test)
            print(f'Test {test["test"]} isn\'t in main yet, so this only tried the test itself, and the map doesn\'t know of it: {file}')
            return checks.code(results)
        if why := checks.saved.another_test(one['mod'], test, not args.just):
            print(f'NOT SAVED for the map: {why}')
            return 2
        checks.keep_proofs(one['mod'], env, [r for part in compared(parts) for r in part['checks']])
        worlds.note_worlds(checks.Mod(one['mod'], env, Path()), compared(parts), checks.PROOFS / f'{one["mod"]}.json')
        if not args.just and blank:
            print(f'This big test is incomplete. After the repairs --after-fixes also plays: {", ".join(key for key in CHECKS if key in blank)}')
        print(f'Saved for the map: {checks.saved.save(one["mod"], one["version"], one["build"], here, results, CHECKS, left, test)}')
    return checks.code(results)


if __name__ == '__main__':
    sys.exit(main())
