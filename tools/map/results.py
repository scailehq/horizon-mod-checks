"""The result files of the automatic checks: tools/workshop/checks.py writes them, fill.py reads them.

One file for each run and mod, /mnt/project-files/checks/runs/<mod>/<time>.json. A file is never changed again, so what a
run found stays as it was. It carries fingerprints of what was checked and with what. A result only counts as long as the
mod, that check and the Horizon build are all still the same. What a check depends on is in tools/workshop/touches.py.
"""

import functools
import json
import os
import subprocess
import sys
import tomllib
from datetime import datetime, timezone
from pathlib import Path

OURS = Path(__file__).resolve().parents[2]
# fill.py may run main's copy of this from a folder that has no git. Then it has to ask the real clone, else every older result looks lost
REPO = Path(os.environ.get("MAP_REPO") or OURS)
sys.path.insert(0, str(OURS / "tools/workshop"))
import touches  # noqa: E402

# CHECKS_SAVED is for trying the checks out: another folder, and the dashboard hears nothing of it
SAVED = Path(os.environ.get("CHECKS_SAVED", "/mnt/project-files/checks"))
RUNS = SAVED / "runs"
TRIES = SAVED / "tries"  # of a test that isn't in main yet. The dashboard never reads them
STATUSES = ("PASS", "FAIL", "NOT PROVEN", "NOT TESTED", "SKIPPED")


def git(*words, given=None):
    return subprocess.run(["git", "-C", str(REPO), *words], input=given, capture_output=True, text=True, check=True).stdout


def lying(*folders):
    """{path: git's hash of the contents} of these folders as they lie here, saved in git or not."""
    listed = git("ls-files", "-z", "-co", "--exclude-standard", *folders).split("\0")
    paths = [p for p in dict.fromkeys(listed) if p and (REPO / p).is_file()]
    return dict(zip(paths, git("hash-object", "--stdin-paths", given="".join(f"{p}\n" for p in paths)).split(), strict=True))


def here(mod):
    """The fingerprints as the files lie in this folder."""
    text = lambda path: (REPO / path).read_text()  # noqa: E731
    return touches.marks(mod, lying(*(f"mods/{one}" for one in (mod, *touches.needed(mod, text))), "tools", touches.DECISIONS, touches.ALLOWED), text)


def texts(mod, run, path):
    """A file of the mod as (what this run saw, what it is now), each None when it wasn't there. None when nobody can tell any more."""
    try:
        name, commit = f"mods/{mod}/{path}", run["state"]["commit"]
        then = run["state"]["unsaved"].get(name, "") if name in run["state"]["unsaved"] else at(commit, mod).get(name)
        old = None if then is None else git("cat-file", "blob", then)
    except (KeyError, TypeError, subprocess.CalledProcessError):  # it was never saved in git
        return None
    return old, (REPO / name).read_text() if (REPO / name).is_file() else None


def contents(blobs):
    """{git's hash: the text} of many files at once."""
    names = sorted(set(blobs))
    out = subprocess.run(["git", "-C", str(REPO), "cat-file", "--batch"], input="".join(f"{name}\n" for name in names).encode(), capture_output=True, check=True).stdout
    found, place = {}, 0
    for name in names:
        end = out.index(b"\n", place)
        if out[place:end].endswith(b" missing"):  # a file that was never saved in git
            place = end + 1
            continue
        size = int(out[place:end].split()[2])
        found[name], place = out[end + 1:end + 1 + size].decode(errors="replace"), end + size + 2
    return found


def new_settings(mod, run, text):
    """Whether the mod's settings for Horizon, horizon-mod.toml, changed since this run in more than the mod's own version. `text` is how they are
    now. None when nobody can tell any more."""
    try:
        name = f"mods/{mod}/horizon-mod.toml"
        then = run["state"]["unsaved"][name] if name in run["state"]["unsaved"] else at(run["state"]["commit"], mod)[name]
        old = git("cat-file", "blob", then)
    except (KeyError, TypeError, subprocess.CalledProcessError):
        return None
    return old != text and not touches.only_its_number("horizon-mod.toml", old, text)


def renewed(mod, run):
    """A run from before the shared checks had a number, with the fingerprints that it would have now. They come from the commit it was made
    on, and only when that commit gives exactly the fingerprints that the run wrote down. Otherwise nobody knows, and it stays as it is."""
    try:
        if "test" in run or run["state"]["unsaved"]:
            return run
        blobs = {}
        for line in git("ls-tree", "-r", "-z", run["state"]["commit"], "mods", "tools", touches.DECISIONS, touches.ALLOWED).split("\0"):
            if line:
                about, path = line.split("\t")
                blobs[path] = about.split()[2]
        held = contents(blob for path, blob in blobs.items() if path.endswith((".py", ".sh", ".toml", "PORT.md", ".json")) and not path.startswith("tools/tries/"))
        text = lambda path: held.get(blobs[path]) if blobs[path] in held else git("cat-file", "blob", blobs[path])  # noqa: E731
        beside = tuple(f"mods/{one}/" for one in (mod, *touches.needed(mod, text)))
        blobs = {path: blob for path, blob in blobs.items() if not path.startswith("mods/") or path.startswith(beside)}
        then = touches.made_of(mod, blobs, text, still=False)
        new = touches.marks(mod, {**blobs, touches.STILL: ""}, text)
        same = {key for key, lines in then.items() if touches.total(lines.values()) == run["marks"]["checks"].get(key)}
        return {**run, "marks": {"mod": run["marks"]["mod"], "checks": run["marks"]["checks"] | {key: new["checks"][key] for key in same}}}
    except (KeyError, TypeError, ValueError, SyntaxError, subprocess.CalledProcessError):
        return run


def blank(status, before):
    """Whether an answer says nothing new: not played this time takes nothing away from what passed on the very same mod."""
    return status == "NOT TESTED" and before in ("PASS", "SKIPPED", "NOT PROVEN")


def as_then(mod, run):
    """({path: git's hash}, how to read one) of the files that a run saw. An error when nobody can tell any more."""
    blobs = {}
    for line in git("ls-tree", "-r", "-z", run["state"]["commit"], "mods", "tools", touches.DECISIONS, touches.ALLOWED).split("\0"):
        if line:
            about, path = line.split("\t")
            blobs[path] = about.split()[2]
    blobs |= run["state"]["unsaved"] | run["state"].get("tools", {})
    blobs = {path: blob for path, blob in blobs.items() if blob}  # nothing is a file that was thrown away
    needed = {path: blob for path, blob in blobs.items() if blob and path.endswith((".py", ".sh", ".toml", "PORT.md", ".json")) and not path.startswith("tools/tries/")
              and (not path.startswith("mods/") or path.startswith(f"mods/{mod}/") or path.count("/") == 2)}
    held = contents(needed.values())
    text = lambda path: held.get(blobs[path]) if blobs[path] in held else git("cat-file", "blob", blobs[path])  # noqa: E731
    return blobs, text


def made_then(mod, run):
    """What each check was made of when this run played it, see touches.made_of, and how to read a file as it was."""
    blobs, text = as_then(mod, run)
    return touches.made_of(mod, {**blobs, touches.STILL: ""}, text), text


def made_now(mod):
    text = lambda path: (REPO / path).read_text()  # noqa: E731
    blobs = lying(*(f"mods/{one}" for one in (mod, *touches.needed(mod, text))), "tools", touches.DECISIONS, touches.ALLOWED)
    return touches.made_of(mod, {**blobs, touches.STILL: ""}, text), text


def own_changes(mod, run, ours=None, read=None):
    """What changed since this run in the mod's own lists and programs, {check: words}. None when nobody can tell. `ours` is {path: git's hash} of
    how everything is now and `read` gives a file of it: without them, as the files lie here."""
    try:
        blobs, text = as_then(mod, run)
        then = touches.own_parts(mod, blobs, text)
        if ours is None:
            read = lambda path: (REPO / path).read_text()  # noqa: E731
            ours = lying(*(f"mods/{one}" for one in (mod, *touches.needed(mod, read))), "tools", touches.DECISIONS, touches.ALLOWED)
        now = touches.own_parts(mod, ours, read)
        return {key: "; ".join(words for path in sorted(then.get(key, {}).keys() | new.keys())
                               if (words := touches.differ(path, then.get(key, {}).get(path), new.get(path), key))) for key, new in now.items()}
    except (KeyError, TypeError, ValueError, SyntaxError, subprocess.CalledProcessError):
        return None


def other_messages(mod, runs, now, ours, read):
    """The same runs, where a run counts for the mod as it is now when nothing in the mod changed since then but how it writes its messages (map,
    D212), or its number (D245): not what it says or does, see touches.only_its_messages. Such a run gets a word, "messages" or "number". `now` is {mod, checks, build}, and `ours` and
    `read` are as in own_changes.

    The mods it needs are in the fingerprint of each check. Where one of those only got other messages or a number too, a check gets the fingerprint of now,
    unless its own lists changed as well."""
    found = list(runs)

    def changed_in(one, run):
        """"other" when more changed in this mod than its messages and number, "messages", "number" when only that did, or "" when nothing did."""
        folder, said = f"mods/{one}/", ""
        then = at(run["state"]["commit"], one) | (run["state"]["unsaved"] if one == mod else {})
        new = {path: blob for path, blob in ours.items() if path.startswith(folder)}
        for path in {*then, *new}:
            if path.endswith(".md") or then.get(path) == new.get(path):
                continue
            old, text = blob_text(then[path]) if then.get(path) else None, read(path) if path in new else None
            if touches.only_its_messages(path.removeprefix(folder), old, text):
                said = "messages"
            elif touches.only_its_number(path.removeprefix(folder), old, text):
                said = said or "number"
            else:
                return "other"
        return said
    for place in reversed(range(len(runs))):
        run = runs[place]
        if run["build"] != now["build"]:
            continue
        try:
            same = run["marks"]["mod"] == now["mod"]
            if not same and (what := changed_in(mod, run)) not in ("messages", "number"):
                if what == "other":
                    break  # an older run is further away still
                continue
            marks = run["marks"].get("checks", {})
            if bool(run.get("test")) == bool(now.get("test")) and any(marks[key] != now["checks"].get(key, marks[key]) for key in marks):
                beside = {changed_in(one, run) for one in touches.needed(mod, read)}
                if beside & {"messages", "number"} and "other" not in beside and (lists := own_changes(mod, run, ours, read)) is not None:
                    marks = {key: mark if lists.get(key) else now["checks"].get(key, mark) for key, mark in marks.items()}
        except (KeyError, TypeError, AttributeError, subprocess.CalledProcessError):
            continue
        found[place] = {**run, "marks": {"mod": now["mod"], "checks": marks}, **({} if same else {"messages": what})}
        if run.get("full"):  # what was before a whole run says nothing any more
            break
    return found


def carried(runs, now):
    """The same runs, and before the first one on the mod as it is now what still counts from the version before. `now` is {mod, checks, build}.

    A repair needs no second whole run (dashboard, D192): what a quick run on the new version left out, because the repair can't touch it (`left`, see
    touches.pick), stays as good as it was. That goes on from version to version, and never without a whole run at first. Whether the settings for
    Horizon changed since that whole run is asked by fill.automatic, see new_settings."""
    kept, there, base, whole, version, place = {}, {}, {}, False, None, 0
    good = lambda run: {key: base[key] for key in run.get("left") or () if whole and key in base and base[key][1]["status"] in ("PASS", "SKIPPED", "NOT PROVEN")}  # noqa: E731
    for at_run, run in enumerate(runs):
        if run["build"] != now["build"]:
            continue
        ran, mod = {one["check"]: (run, one) for one in run["checks"]}, run["marks"]["mod"]
        if run.get("full"):
            there, base, kept, whole = ran, {}, {}, True
        elif mod == version:  # a FAIL stays until the check or its script changed, or somebody could try until it's green
            mark = lambda one, key: one["marks"].get("checks", {}).get(key)  # noqa: E731
            there |= {key: one for key, one in ran.items() if key not in there or (there[key][1]["status"] != "FAIL" or key in touches.PAGES
                      or mark(run, key) != mark(there[key][0], key)) and not blank(one[1]["status"], there[key][1]["status"])}
            more = {key: one for key, one in good(run).items() if key not in there}  # every small test of a version says what it can't touch
            kept, there = kept | more, there | more
        else:
            base = base | there  # what each check said last, however many versions ago: `left` is judged against that
            kept = good(run)
            there, place = kept | ran, at_run
        version = mod
    if version != now["mod"]:
        return runs
    more = []
    for run in runs:
        if rows := [one for key, (source, one) in kept.items() if source is run]:
            more.append({**run, "marks": {**run["marks"], "mod": version}, "checks": rows, "full": not more, "carried": True})
    if whole and not more and set(runs[place]["names"]) <= set(there):  # a repair that touched everything, and everything was played on this version, in however many runs
        more = [{**runs[place], "checks": [], "full": True, "carried": True}]
    return [*runs[:place], *more, *runs[place:]]


SHARED = ("tools/twin/", "tools/launcher-build/", "tools/workshop/")  # where the programs lie that every mod's test shares


def tests(ref="origin/main"):
    """[{test, commit, since, files}] of every state that the shared checks had in main since they have numbers, the oldest first."""
    found = []
    for row in git("log", "--first-parent", "--reverse", "--format=%H %cI", ref, "--", touches.STILL).splitlines():
        commit, since = row.split()
        said = tomllib.loads(git("show", f"{commit}:{touches.STILL}"))
        if not found or (found[-1]["test"], found[-1]["files"]) != (said["test"], said["files"]):
            found.append({"test": said["test"], "files": said["files"], "commit": commit, "since": since})
    return found


def only_a_try(played):
    """Whether this test isn't in main yet, so that it's only being tried itself. Nothing that it says counts for a mod (dashboard, D192)."""
    return not any((one["test"], one["files"]) == (played["test"], played["files"]) for one in tests())


def belongs_to(mod):
    """The number of the test that a mod belongs to: the one of its last whole run. Those from before the tests had numbers go on with the first.
    None when it had no whole run yet, so it takes the newest."""
    return next((run.get("test") or 1 for run in reversed(read(mod, [])) if run.get("full")), None)


def another_test(mod, played, full):
    """Why a run may not stand beside the others of this mod, or None: a small test only adds something to a big one with the same test."""
    if not full and belongs_to(mod) not in (None, played["test"]):
        return f"{mod} belongs to test {belongs_to(mod)}, and this small one was played with test {played['test']}. See tools/workshop/own_test.py"
    return None


def test():
    """The number of the shared checks as they are here, see still.toml."""
    file = REPO / touches.STILL
    return tomllib.loads(file.read_text())["test"] if file.exists() else 1


def played_with():
    """Which test plays here: {"test": its number, "files": the fingerprint of all its files}. The number only counts when those files are exactly
    the ones that still.toml says, so a changed test can never pass for one with a number: then it's an error."""
    said = tomllib.loads((REPO / touches.STILL).read_text())
    found = touches.shared_now(lying("tools"), lambda path: (REPO / path).read_text())
    if not isinstance(said.get("test"), int) or found != said.get("files"):
        raise ValueError(f"the shared checks here are not test {said.get('test')} any more: something in them was changed. See {touches.STILL}")
    return {"test": said["test"], "files": found}


def state(mod):
    """Enough to tell later which of the mod's files changed: the newest commit, and what differs from it."""
    def differs(now, saved):
        return {p: now.get(p) for p in now.keys() | saved.keys() if now.get(p) != saved.get(p)}
    # "tools" has the mod's own test lists in it, which nobody saved in git yet either
    return {"commit": git("rev-parse", "HEAD").strip(), "unsaved": differs(lying(f"mods/{mod}"), at("HEAD", mod)), "tools": differs(lying("tools"), under("HEAD", "tools"))}


@functools.lru_cache(maxsize=None)
def blob_text(name):
    return git("cat-file", "blob", name)


def at(commit, mod):
    return dict(files_at(commit, mod))


@functools.lru_cache(maxsize=None)
def files_at(commit, mod):
    return tuple(under(commit, f"mods/{mod}").items())


def under(commit, folder):
    lines = [line.split("\t") for line in git("ls-tree", "-r", "-z", commit, folder).split("\0") if line]
    return {path: about.split()[2] for about, path in lines}


def changed(mod, run):
    """The files of the mod, as paths in its folder, that are different now from what this run saw. None when nobody can tell."""
    try:
        then = at(run["state"]["commit"], mod) | run["state"]["unsaved"]
    except (KeyError, TypeError, subprocess.CalledProcessError):  # an old form, or a commit that was never pushed
        return None
    now = lying(f"mods/{mod}")
    return sorted(p.removeprefix(f"mods/{mod}/") for p in now.keys() | then.keys() if now.get(p) != then.get(p))


def differences(rows):
    """What the checks found different from the original: {check, where, what, java, ours, decision, why}. What several checks
    found is there once, under the first."""
    found = {}
    for row in rows:
        for one in row.get("different", ()):
            found.setdefault(json.dumps(one, sort_keys=True), {"check": row["check"], **one})
    return list(found.values())


def save(mod, version, build, before, results, checks, left=None, played=None):
    """Writes one run down and lets the dashboard follow. `before` is what here() gave when the run began, `results` the
    list checks.py makes, and `checks` every check there is, {key: (name, ...)}. `left` is what a quick run left out: {check:
    the kinds of changes that were judged not to touch it}. `played` is what played_with() said where it was played, else it was here."""
    now, played = datetime.now(timezone.utc), played or played_with()
    if not isinstance(played.get("test"), int) or not played.get("files"):
        raise ValueError("nothing is saved without the number of the test")
    ran = [r for r in results if r["note"] != "not asked for"]
    full = len(ran) == len(checks)
    trying = only_a_try(played)
    if not trying and (why := another_test(mod, played, full)):
        raise ValueError(why)
    # "test" is the number of the shared checks that played it, "files" their fingerprint. A run without one is older than the numbers: which
    # ones those were is worked out by ../workshop/which_test.py
    run = {"mod": mod, "version": version, "build": build, "test": played["test"], "files": played["files"], "finished": now.strftime("%Y-%m-%dT%H:%M:%SZ"),
           # A mod that changed while it was checked: nobody knows which files a check saw, so this fits none
           "marks": before if here(mod) == before else {"mod": "changed while it was being checked", "checks": {}},
           "state": state(mod), "full": full, "left": left or {},
           "names": {key: about[0] for key, about in checks.items()},
           # "explained" is why a planted mistake was never seen. Without it a NOT PROVEN holds the mod up
           # "passed" of a check that didn't: the worlds that did, so that they needn't be played again, see ../workshop/worlds.py
           # "kept" are the worlds that weren't played in this run, with the time of the run that did
           # Everything in which ours isn't like the original, see docs/checks.md
           **({"different": differences(ran)} if any("different" in r for r in ran) else {}),
           "checks": [{key: r[key] for key in ("check", "status", "note", "took", "explained", "passed", "kept") if key in r} for r in ran]}
    folder = TRIES / f"test-{played['test']}" / mod if trying else RUNS / mod
    folder.mkdir(parents=True, exist_ok=True)
    file = folder / f"{now:%Y%m%d-%H%M%S}.json"
    part = file.with_suffix(".part")
    part.write_text(json.dumps(run, indent=1))
    part.replace(file)
    if "CHECKS_SAVED" not in os.environ and not trying:
        subprocess.run([sys.executable, str(REPO / "tools/map/fill.py"), "--quiet"], check=False)
    return file


def read(mod, wrong):
    """Every run of a mod, the oldest first. One that can't be read is named in `wrong` and left out."""
    runs = []
    for file in sorted((RUNS / mod).glob("*.json")):
        try:
            run = json.loads(file.read_text())
            datetime.strptime(run["finished"], "%Y-%m-%dT%H:%M:%SZ")
            # "tools" is how it was until December 27, 2026: one fingerprint for all checks, so those runs only count as old
            if run["mod"] != mod or "mod" not in run["marks"] or not {"checks", "tools"} & set(run["marks"]) or not run["build"] or not run["names"] or not run["checks"]:
                raise ValueError("something is missing")
            for one in run["checks"]:
                if one["status"] not in STATUSES or one["check"] not in run["names"]:
                    raise ValueError(f"unknown status or check: {one['status']}, {one['check']}")
        except (OSError, ValueError, KeyError, TypeError) as error:
            wrong.append(f"checks/runs/{mod}/{file.name} is broken ({error}). That run doesn't count, the ones before it do.")
            continue
        runs.append(run)
    return sorted(runs, key=lambda run: run["finished"])
