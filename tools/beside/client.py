#!/usr/bin/env python3
"""Gets the real Java game's own window ready for windows.py: `client.py MOD`. prepare.sh MOD windows runs it.

It uses what tools/twin/setup.py fetched, and adds the original's Minecraft, its pictures and NeoForge, about 700 MB in ~/hz/beside/client.
Everything comes from Mojang and NeoForge themselves, and each file is checked with the number they give for it. None of it goes in the repo.
"""

import json
import os
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import quick

sys.path.insert(0, str(quick.REPO / "tools/twin"))
import setup as twin  # noqa: E402

ROOT = quick.HZ / "beside/client"
SIZE = ("854", "480")


def for_us(library):
    """Whether a library is for Linux, by Mojang's own rules."""
    allowed = not library.get("rules")
    for rule in library.get("rules", []):
        if rule.get("os", {}).get("name", "linux") == "linux" and "arch" not in rule.get("os", {}):
            allowed = rule["action"] == "allow"
    return allowed


def libraries(versions):
    """{who made it and what it is: the library}. NeoForge comes last, so its own version of a library wins."""
    found = {}
    for version in versions:
        for one in filter(for_us, version["libraries"]):
            maker, name, _, *kind = one["name"].split(":")
            found[maker, name, *kind] = one["downloads"]["artifact"]
    return found


def command(root, game, plain, loader, version, found):
    """How the real launcher would start the game, without an account."""
    words = {"library_directory": root / "libraries", "classpath_separator": ":", "version_name": loader["id"], "natives_directory": root / "natives",
             "launcher_name": "beside", "launcher_version": "1"}

    def filled(text):
        for word, value in words.items():
            text = text.replace("${" + word + "}", str(value))
        return text
    path = ":".join([*(str(root / "libraries" / one["path"]) for one in found.values()), str(root / f"versions/{version}/{version}.jar")])
    given = loader["arguments"]
    return ["-Xmx2G", "-XX:+UseSerialGC", f"-Djava.library.path={root / 'natives'}", *(filled(one) for one in given.get("jvm", []) if isinstance(one, str)),
            "-cp", path, loader["mainClass"], *(filled(one) for one in given["game"] if isinstance(one, str)),
            "--username", "Tester", "--version", "beside", "--gameDir", str(game), "--assetsDir", str(root / "assets"),
            "--assetIndex", plain["assetIndex"]["id"], "--uuid", "0" * 32, "--accessToken", "0", "--versionType", "release",
            "--width", SIZE[0], "--height", SIZE[1]]


def get_ready(mod):
    java = quick.setup_of(mod)["java"]
    neoforge = Path(java["home"]).name.removeprefix("neoforge-")
    version = ".".join(neoforge.split(".")[:3])
    done = ROOT / f"start-{neoforge}.json"
    if done.exists():
        return done
    plain = twin.about_version(ROOT, version)
    twin.fetch(plain["downloads"]["client"]["url"], ROOT / f"versions/{version}/{version}.jar", ("sha1", plain["downloads"]["client"]["sha1"]))
    about = ROOT / f"versions/neoforge-{neoforge}/neoforge-{neoforge}.json"
    if not about.exists():
        (ROOT / "launcher_profiles.json").write_text('{"profiles": {}}')
        installer = twin.fetch(twin.NEOFORGE.format(neoforge), ROOT / f"neoforge-{neoforge}-installer.jar")
        env = {**os.environ, "JAVA_HOME": str(Path(java["java"]).parent.parent)}
        subprocess.run([java["java"], "-jar", installer, "--install-client", ROOT], check=True, env=env, cwd=ROOT, stdout=subprocess.DEVNULL)
    loader = json.loads(about.read_text())
    found, index = libraries([plain, loader]), plain["assetIndex"]
    jobs = {ROOT / "libraries" / one["path"]: (one["url"], one["sha1"]) for one in found.values() if one.get("url")}
    things = json.loads(twin.fetch(index["url"], ROOT / f"assets/indexes/{index['id']}.json", ("sha1", index["sha1"])).read_text())["objects"]
    for one in things.values():
        name = f"{one['hash'][:2]}/{one['hash']}"
        here = ROOT / "assets/objects" / name
        there = quick.HZ / "twin/mc/assets/objects" / name
        if there.exists() and not here.exists():
            here.parent.mkdir(parents=True, exist_ok=True)
            os.link(there, here)
        elif not here.exists():
            jobs[here] = (f"{twin.OBJECTS}/{name}", one["hash"])
    print(f"The Java window needs {len(jobs)} files", flush=True)
    with ThreadPoolExecutor(32) as pool:
        list(pool.map(lambda job: twin.fetch(job[1][0], job[0], ("sha1", job[1][1])), jobs.items()))
    if missing := [str(ROOT / "libraries" / one["path"]) for one in found.values() if not (ROOT / "libraries" / one["path"]).exists()]:
        raise SystemExit("These libraries aren't there: " + ", ".join(missing))
    done.write_text(json.dumps(command(ROOT, ROOT / "game", plain, loader, version, found)))
    return done


if __name__ == "__main__":
    print(f"Ready: {get_ready(sys.argv[1])}")
