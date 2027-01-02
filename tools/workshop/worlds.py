"""Which worlds needn't be played again after a repair, and which planted mistakes keep their proof (map, D222).

A world has a server of its own, so what happens in one can't matter to another. touches.py picks whole checks. When it picks one because only the
mod's own test script changed, or because one world failed, the worlds that passed and are the same to the letter keep their answer. In doubt
nothing is kept, and everything is played.

A world keeps its answer only when all of this is so, and join.py looks at it again by itself, whatever was left out of the run:
- the last saved run of that check is about the same files of the mod, of the mods it needs and of our test mod, on the same Horizon build
- what it says it played is what its fingerprint says
- it passed there: the whole check did, or that world is in the run's list `passed`
- nobody wrote since that answers of that time can't be trusted (tools/map/not-trusted.toml). What was kept carries along when it was really played
- the world, its situations and all that the script's worlds have in common are the same as then
"""
import json
import re
import sys
import tomllib
from datetime import timezone
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(REPO / 'tools/map'), str(REPO / 'tools/workshop')]
import results as saved  # noqa: E402
import touches  # noqa: E402

KEEPS = ('twin', 'parallel', 'regions', 'world')  # `update` also needs the versions that were handed over before


def not_trusted(key, mod, played):
    """Whether an answer of this check and time counts for nothing any more. `played` is like 2026-12-30T03:50:00Z."""
    file = REPO / 'tools/map/not-trusted.toml'
    for case in tomllib.loads(file.read_text()).get('case', ()) if file.exists() else ():
        before = case['before'].replace(tzinfo=case['before'].tzinfo or timezone.utc).astimezone(timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')
        if case['check'] == key and played < before and ('mods' not in case or mod in case['mods']):
            return True
    return False


def said(what):
    return json.dumps(what, sort_keys=True, default=repr)


def prints(text):
    """(the fingerprint of what all worlds of a script have in common, {world: its own}). None when it isn't a script with situations."""
    script = tomllib.loads(text)
    if 'case' not in script:
        return None
    rest = {key: value for key, value in script.items() if key not in ('world', 'case')}
    names = [world['name'] for world in script['world']]
    if len(set(names)) != len(names) or {case['world'] for case in script['case']} - set(names):
        raise ValueError('its worlds can\'t be told apart')
    without_why = lambda row: {key: value for key, value in row.items() if key != 'why'}  # noqa: E731
    return touches.total([said(rest)]), {world['name']: touches.total([said([without_why(world), *(without_why(c) for c in script['case'] if c['world'] == world['name'])])])  # in this order
                                         for world in script['world']}


def same_worlds(key, then, now, old, new):
    """The pieces `check/script:world` that are the same. `then` and `now` are what the check was made of, see touches.made_of, and `old` and `new`
    read a file as it was and as it is."""
    scripts = {path: prints(new(path)) for path in now if path.startswith('tools/twin/scripts/') and path.endswith('.toml')}
    scripts = {path: about for path, about in scripts.items() if about}
    if any(then.get(path) != now.get(path) for path in {*then, *now} - {''} if path not in scripts and not script_gone(path, now, old)):
        return set()
    found = set()
    for path, (common, worlds) in scripts.items():
        before = prints(old(path)) if path in then else None
        if before and before[0] == common:
            found |= {f'{key}/{Path(path).stem}:{world}' for world, mark in worlds.items() if before[1].get(world) == mark}
    return found


def script_gone(path, now, old):
    """A whole script that is no longer there takes nothing from the worlds of the others."""
    return path not in now and path.startswith('tools/twin/scripts/') and path.endswith('.toml') and prints(old(path)) is not None


def kept(mod, build, runs=None):
    """{piece: {run, different}} of the worlds whose answer still counts. `run` is when they were really played."""
    wrong = []
    runs = saved.read(mod, wrong) if runs is None else runs
    if wrong:  # one that can't be read could be the one that failed
        return {}
    here, found, made, now, read = None, {}, {}, None, None
    for key in KEEPS:
        run = next((run for run in reversed(runs) if any(one['check'] == key for one in run['checks'])), None)
        if not run or run['build'] != build:
            continue
        row = next(one for one in run['checks'] if one['check'] == key)
        if row['status'] != 'PASS' and not row.get('passed'):
            continue
        try:
            if now is None:
                here, now, read = saved.here(mod), *saved.made_now(mod)
            if run['marks'].get('mod') != here['mod']:
                continue
            if run['finished'] not in made:
                made[run['finished']] = saved.made_then(mod, run)
            then, old = made[run['finished']]
            if touches.total(then[key].values()) != run['marks']['checks'].get(key):  # it didn't play the files that it says, such as lists nobody saved
                continue
            same = same_worlds(key, then[key], now[key], old, read)
        except (KeyError, TypeError, ValueError, SyntaxError, OSError, saved.subprocess.CalledProcessError):
            continue
        if row['status'] != 'PASS':
            same &= set(row['passed'])
        for piece in same:
            played = row.get('kept', {}).get(piece, run['finished'])
            if not not_trusted(key, mod, played):
                found[piece] = {'run': played, 'different': run.get('different', [])}
    return found


def of_checks(pieces, every, picked):
    """The kept pieces that a run may leave out: of a check that is picked, and never all of one. Something made it be picked, so then all is played."""
    mine = {key: [p for p in every if p.partition('/')[0] == key] for key in picked}
    return sorted(p for key, all_of_it in mine.items() if not set(all_of_it) <= set(pieces) for p in all_of_it if p in pieces)


# -- planted mistakes. Their proof has a fingerprint of the whole script (touches.planted). Beside it stand the worlds that were played with it


def narrow(mod, row, worlds, blobs, text, build, script=''):
    """The fingerprint of all that the proof of one planted mistake depends on, when only these worlds were played."""
    lines, path = dict(touches.made_of(mod, blobs, text)['mistakes']), f'tools/twin/scripts/{mod}/twin.toml'
    lines.pop(f'tools/twin/scripts/{mod}/breaks.toml', None)
    for other in [p for p in lines if p.startswith(f'tools/twin/scripts/{mod}/') and p.endswith('.toml') and p != path]:
        if prints(text(other)):  # mistakes are only played with twin.toml
            lines.pop(other)
    common, each = prints(script or text(path))
    lines[path] = said([common, [(world, each[world]) for world in sorted(worlds)]])
    return touches.total([build, *(f'{name}\n{line}' for name, line in sorted(lines.items())), said({k: v for k, v in row.items() if k != 'never_seen'}),
                          *([str(touches.mark_of(f'mods/{mod}/{row["file"]}', blobs, text))] if row['side'] != 'java' else [])])


def played_with(mod, parts):
    """{mistake: the worlds that its computer played for it} from the reports of a run. The mistakes of one computer share its worlds, and any of
    those can have shown it. None is all of them."""
    script, found = next((s for s in mod.scripts_there() if s.stem == 'twin'), None), {}
    rows = {row['name']: row for row in mod.planted()}
    for part in parts:
        pieces = [p for r in part['checks'] for p in r.get('pieces', ())]
        mine = [p.removeprefix('mistakes/') for p in pieces if p.startswith('mistakes/')]
        if not script or not set(mine) <= rows.keys():
            continue
        one = type(mod)(mod.id, mod.env, mod.out)
        one.pieces, one.__dict__['proven'] = pieces, {}
        for name in mine:
            found[name] = one.own_worlds('regions' if rows[name].get('threads') else 'twin', script)
    return found


def note_worlds(mod, parts, file):
    """Writes beside the proofs of this run which worlds they are from."""
    there, rows, count = proofs(file), {row['name']: row for row in mod.planted()}, 0
    proved = {name: proof for part in parts for r in part['checks'] for name, proof in r.get('proved', {}).items()}
    for name, worlds in played_with(mod, parts).items():
        proof = there.get(name, {})
        # Not noticed this time: then an older proof can still be there, and that is from other worlds
        if worlds and name in proved and all(proof.get(k) == proved[name][k] for k in ('key', 'run')) and proof['key'] == mod.keys.get(name):
            whole = sorted({re.sub(r' \(\d+ of \d+\)$', '', world) for world in worlds})
            proof |= {'worlds': whole, 'narrow': of_now(mod, rows[name], whole)}
            count += 1
    if count:
        write(file, there)
    return count


def renew(mod, file):
    """Gives a proof whose worlds are the same as they were the fingerprint of the whole script as it is now. The names of those mistakes."""
    there, found = proofs(file), []
    for row in mod.planted():
        proof = there.get(row['name'], {})
        played = re.sub(r'^(\S+) (\d+:\d+) UTC.*', r'\1T\2:00Z', proof.get('run', ''))
        if proof.get('worlds') and proof.get('key') != mod.keys[row['name']] and not not_trusted('mistakes', mod.id, played):
            try:
                if of_now(mod, row, proof['worlds']) == proof['narrow']:
                    proof['key'] = mod.keys[row['name']]
                    found.append(row['name'])
            except (KeyError, ValueError):  # a world that is no longer there
                pass
    if found:
        write(file, there)
    return found


def of_now(mod, row, worlds):
    writer, text = mod.writer(), lambda path: (REPO / path).read_text()
    names = (f'mods/{one}' for one in (mod.id, *touches.needed(mod.id, text)))
    return narrow(mod.id, row, worlds, saved.lying(*names, 'tools', touches.DECISIONS, touches.ALLOWED), text, mod.env['TAG'], mod.written(writer) if writer else '')


def proofs(file):
    try:
        return json.loads(file.read_text())
    except (OSError, ValueError):
        return {}


def write(file, there):
    part = file.with_suffix('.part')
    part.write_text(json.dumps(there, indent=1))
    part.replace(file)
