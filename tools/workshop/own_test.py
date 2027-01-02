#!/usr/bin/env python3
"""Plays a mod with the test that it belongs to, also when a newer one is in main (map, D192: a mod keeps its number).

    tools/workshop/own_test.py MOD                  # says which test that is, and where its programs come from
    tools/workshop/own_test.py MOD --make [NUMBER]  # makes the folder with them and says where it is

A mod belongs to the test of its last saved whole run. One from before the tests had numbers goes on with
test 1, and a mod without any takes the test that lies here. checks.py and ../public/there.py ask
this by themselves, so nobody has to think of it, and no run ever has parts of two tests in it: the folder has all programs as they were in
main the last time before the next test came, and from here only the mod itself, its own lists and programs, and the Horizon build.
`--test NUMBER` at those two chooses another one, such as for a mod that goes on with the newest.
"""
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(REPO / 'tools/map'), str(REPO / 'tools/workshop')]
import results  # noqa: E402
import touches  # noqa: E402

INSIDE = 'OWN_TEST'  # set for what runs in such a folder, so that it doesn't look again


def git(*words, **more):
    return subprocess.run(['git', '-C', str(REPO), *words], capture_output=True, text=True, check=True, **more).stdout


def listed(tree, *folders):
    """{path: its line for git's index} of everything in a commit or tree."""
    return {line.split('\t', 1)[1]: line for line in git('ls-tree', '-r', '-z', tree, *folders).split('\0') if line}


def last(number, ref='origin/main'):
    """The commit in main that had this test last."""
    states = results.tests(ref)
    newer = next((one['commit'] for one in states if one['test'] > number), None)
    if not any(one['test'] == number for one in states):
        raise ValueError(f'main never had a test {number}')
    return git('rev-parse', f'{newer}^1' if newer else ref).strip()


def of_the_mod(mod, blobs, text):
    """Whether a file in tools/ is the mod's own, or says which Horizon is played. All others belong to the test."""
    own = set().union(*(only for _, only in touches.both_files(mod, blobs, text).values()))
    folders = {'/'.join(path.split('/')[:2]) + '/' for path in own if path.count('/') > 1 and not path.startswith(results.SHARED)}
    times = re.compile(rf'tools/workshop/times/(\w+/)?{re.escape(mod)}\.json')
    return lambda path: path in own or path == touches.VERSIONS or path.startswith(('tools/twin/scripts/', *folders)) or bool(times.fullmatch(path))


def mixed(mod, number, now):
    """A tree for git: the files of `now`, a commit, with the programs of test `number`."""
    here, then = listed(now), listed(last(number), 'tools')
    blobs = {path: line.split()[2] for path, line in here.items()}
    held = {}

    def text(path):
        if path not in held:
            held[path] = git('cat-file', 'blob', blobs[path])
        return held[path]
    own = of_the_mod(mod, blobs, text)
    lines = [line for path, line in here.items() if not path.startswith('tools/') or own(path)] + [line for path, line in then.items() if not own(path)]
    with tempfile.TemporaryDirectory() as folder:
        env = os.environ | {'GIT_INDEX_FILE': f'{folder}/index'}
        git('update-index', '-z', '--index-info', input=''.join(line + '\0' for line in lines), env=env)
        return git('write-tree', env=env).strip()


def saved_files():
    """A commit of all files as they lie here now, saved or not. Only this folder's git has it."""
    with tempfile.TemporaryDirectory() as folder:
        env = os.environ | {'GIT_INDEX_FILE': f'{folder}/index'}
        git('read-tree', 'HEAD', env=env)
        git('add', '-A', env=env)
        return git('-c', 'user.name=own_test.py', '-c', 'user.email=none', 'commit-tree', git('write-tree', env=env).strip(), '-p', 'HEAD', '-m', 'What is played').strip()


def make(mod, number, place):
    """The folder with this mod and the programs of test `number`. It stays, so that the next build there is quick."""
    tree, head = mixed(mod, number, saved_files()), git('rev-parse', 'HEAD').strip()
    if not (place / '.git').exists():
        place.parent.mkdir(parents=True, exist_ok=True)
        git('worktree', 'prune')
        git('worktree', 'add', '-q', '--detach', '--no-checkout', str(place), head)
    there = lambda *words: subprocess.run(['git', '-C', str(place), *words], check=True)  # noqa: E731
    there('update-ref', '--no-deref', 'HEAD', head)
    there('read-tree', '-q', '-u', '--reset', tree)
    return place


def instead(mod, asked, hz):
    """Plays this very command in the folder of the mod's own test and gives how it ended, or None when the programs here are the right ones."""
    if INSIDE in os.environ:
        return None
    here, number = results.test(), asked or results.belongs_to(mod)
    if number in (None, here):
        return None
    print(f'{mod} belongs to test {number}, and here is test {here}. So it plays with the programs of test {number}.', flush=True)
    place = make(mod, number, Path(hz) / 'tests' / f'{mod}-{number}')
    words, skip = [], False
    for word in sys.argv[1:]:  # the older program doesn't know --test
        if not skip and not word.startswith('--test='):
            skip = word == '--test'
            words += [] if skip else [word]
        else:
            skip = False
    ended = subprocess.run([sys.executable, str(place / Path(sys.argv[0]).resolve().relative_to(REPO)), *words], env=os.environ | {INSIDE: str(number)}).returncode
    for file in (place / 'tools/workshop/times').rglob(f'{mod}.json'):  # what this run measured is for the next plan
        target = REPO / file.relative_to(place)
        target.parent.mkdir(exist_ok=True)
        shutil.copyfile(file, target)
    return ended


def main():
    mod, rest = sys.argv[1], sys.argv[2:]
    number = int(rest[1]) if len(rest) > 1 else results.belongs_to(mod) or results.test()
    if '--make' in rest:
        print(make(mod, number, Path(os.environ.get('HZ', '/root/hz')) / 'tests' / f'{mod}-{number}'))
    else:
        print(f'{mod} plays test {number}. Its programs: {last(number)[:12]} in main')


if __name__ == '__main__':
    main()
