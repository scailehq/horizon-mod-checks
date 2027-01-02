#!/usr/bin/env python3
"""Tries something at once in the real Java game and in ours, and says what differs. The quickest look there is, before a script exists.

    quick.py MOD "command" "command" ...          # each command in both games, and both answers when they differ
    quick.py MOD --try FILE.py [NAME ...]         # small programs: every function `try_...(t)` in FILE, or only the ones named
    quick.py MOD --all ...                        # also shows what is the same
    quick.py MOD --engines "Java,Ours regions"    # which games: Java, Ours, Ours regions, Java plain, Horizon plain, Horizon plain regions

First, once: `tools/beside/prepare.sh MOD`, and again after a change in the mod. It gets both games ready.
This is no check: it saves no result, and nothing passes because of it.

In FILE, `t` is one game with a player, Anna, who stands at t.X, t.Y, t.Z above an empty place. Write what you see with `t.note(name, value)`:

    def try_button(t):
        t.clear()
        t.set((t.X, t.Y, t.Z), "stone")
        t.hands("my_mod:my_button 5")
        t.look(20, 40)
        t.use((t.X, t.Y, t.Z), face=1)
        t.settle()
        t.note("on top", t.props((t.X, t.Y + 1, t.Z), "my_mod:my_button", {"face": ["floor", "wall"]}))

`t.p` is the twin run's Players and `t.b` its test player, so everything of tools/twin works too.
"""

import argparse
import importlib.util
import json
import os
import shutil
import struct
import sys
import tempfile
import threading
import time
import tomllib
import traceback
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
HZ = Path(os.environ.get("HZ", Path.home() / "hz"))
sys.path.insert(0, str(REPO / "tools/twin"))
import players  # noqa: E402
import servers  # noqa: E402
from bot import varint  # noqa: E402

GAMES = {"Java": ("java", True, "off"), "Java plain": ("java", False, "off"), "Ours": ("horizon", True, "off"),
         "Ours regions": ("horizon", True, "regions"), "Horizon plain": ("horizon", False, "off"),
         "Horizon plain regions": ("horizon", False, "regions")}


def setup_of(mod, hz=None):
    if given := os.environ.get("BESIDE_SETUP"):  # the checks made it, and the game with the mod is in it
        return tomllib.loads(Path(given).read_text())
    found = sorted((hz or HZ).glob(f"twin/{mod}-*.toml"))
    if not found:
        raise SystemExit(f"The two games for {mod} aren't ready on this computer. Run: tools/beside/prepare.sh {mod}")
    return tomllib.loads(max(found, key=lambda path: path.stat().st_mtime).read_text())


def engine_of(mod):
    """The game with this mod in it. Never the launcher check's own game: that can hold another mod."""
    if os.environ.get("BESIDE_SETUP"):
        return Path(setup_of(mod)["horizon"]["with_mods"])
    own = HZ / "beside" / mod / "engine/horizon-engine"
    if not own.exists():
        raise SystemExit(f"Our game with {mod} in it isn't built yet. Run: tools/beside/prepare.sh {mod}")
    return own


def channels_of(mod):
    """What the original's own messages are called: NeoForge refuses a player who doesn't know them. From the twin run's script."""
    script = REPO / "tools/twin/scripts" / mod / "twin.toml"
    return tomllib.loads(script.read_text()).get("channels", []) if script.exists() else []


class Try:
    X, Y, Z = 8, 100, 8

    def __init__(self, server, channels=()):
        self.s, self.out, self.engine = server, {}, server.engine
        for command in ("gamerule advance_time false", "gamerule advance_weather false", "gamerule random_tick_speed 0", "gamerule spawn_mobs false",
                        "tick rate 1000"):
            self.run(command)
        self.p = players.Players(server, channels)
        self.p.join(0, "Anna", [self.X + .5, self.Y + 0.0, self.Z - 1.5], "creative")
        self.b, self.name = self.p.bots[0, "Anna"], self.p.name(0, "Anna")

    def run(self, command):
        return "".join(line.strip() if line.startswith("...") else f"\n{line}" for line in self.s.run(command).strip().splitlines()).strip()  # Java breaks its errors in two

    def many(self, commands):
        """{command: answer}, much quicker than one by one. Only for commands that may come in any order."""
        return self.s.ask(commands)

    def note(self, name, value):
        self.out[name] = value

    def clear(self, around=3, up=6):
        x, y, z = self.X, self.Y, self.Z
        self.run(f"fill {x - around} {y - 2} {z - around} {x + around} {y + up} {z + around} air strict")

    def set(self, at, block, how="strict"):
        self.run(f"setblock {at[0]} {at[1]} {at[2]} {block} {how}")

    def is_(self, at, block):
        return "passed" in self.run(f"execute if block {at[0]} {at[1]} {at[2]} {block}")

    def props(self, at, block, values):
        """What a block says about itself, such as `face=floor`. `values` has every answer it could give. None when it's another block."""
        if not self.is_(at, block):
            return None
        asks = {(key, value): f"execute if block {at[0]} {at[1]} {at[2]} {block}[{key}={value}]" for key, all_ in values.items() for value in all_}
        said = self.many(asks.values())
        return " ".join(f"{key}={next((value for value in all_ if 'passed' in said[asks[key, value]]), '?')}" for key, all_ in values.items())

    def hands(self, main="air", off="air"):
        self.run(f"item replace entity {self.name} weapon.mainhand with {main}")
        self.run(f"item replace entity {self.name} weapon.offhand with {off}")

    def look(self, yaw, pitch):
        self.b.rotation = (float(yaw), float(pitch))
        self.b.stand()

    def use(self, at, face=1, cursor=(.5, .5, .5), hand=0):
        """A right click on one spot of one side of a block. `use_on` of the test player always takes the middle."""
        self.b.sequence += 1
        x, y, z = at
        place = (x & 0x3ffffff) << 38 | (z & 0x3ffffff) << 12 | y & 0xfff
        self.b.send("use_item_on", varint(hand) + struct.pack(">Q", place) + varint(face) + struct.pack(">3f", *cursor) + b"\0\0" + varint(self.b.sequence))

    def settle(self):
        self.p.settle([self.b])


def play(game, mod, jobs, folder):
    """One game from start to end: {name: what was seen}. What goes wrong is in it too, so it can't pass for the same."""
    which, with_mod, threads = GAMES[game]
    setup = dict(setup_of(mod)[which])
    setup |= {"threads": threads, "properties": {"allow-flight": "true"}}
    if which == "java":
        kind, setup["mods"] = servers.JavaServer, setup["mods"] if with_mod else []
    else:
        kind, packed = servers.HorizonServer, setup.get("mods", [])
        setup["engine_path"] = str(engine_of(mod)) if with_mod and not packed else setup["plain"]
        setup["mods"] = packed if with_mod else []
    out = {}
    try:
        with kind(folder, setup) as server:
            t = Try(server, channels_of(mod))
            out = t.out
            for job in jobs:
                try:
                    job(t)
                except Exception as error:
                    out[f"{job.__name__} stopped"] = f"in {game}: {error!r}"
                    print(f"{game}: {traceback.format_exc(limit=-3)}", file=sys.stderr, flush=True)
            Path(f"{folder}.log").write_text(server.log_text())
    except Exception as error:
        out["the game stopped"] = f"{game}: {str(error)[-1500:]}"
    return out


def differ(one, other):
    """[(name, what one game says, what the other says)] for everything that isn't the same. Something that only one of them noted differs too."""
    nothing = "nothing noted"
    return [(name, one.get(name, nothing), other.get(name, nothing)) for name in {**one, **other} if one.get(name, nothing) != other.get(name, nothing)]


def report(games, results, show_all=False):
    first, *others = games
    lines, names = [], {name for one in results.values() for name in one}
    for other in others:
        wrong = differ(results[first], results[other])
        for name, a, b in wrong:
            lines += [f"DIFFERENT {name}", f"  {first}: {a}", f"  {other}: {b}"]
        if show_all:
            same = [name for name in results[first] if name not in {one[0] for one in wrong}]
            lines += [f"same {name}: {results[first][name]}" for name in same]
        lines.append(f"{first} and {other}: {len(names)} answers, {len(wrong)} differ")
    if not names:
        lines.append("Nothing was noted, so nothing was compared.")
    return lines


def programs(path, only, begin="try_"):
    spec = importlib.util.spec_from_file_location("tries", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    found = {name.removeprefix(begin): job for name, job in vars(module).items() if name.startswith(begin) and callable(job)}
    if strange := set(only) - found.keys() or not found:
        raise SystemExit(f"{path} has no {', '.join(sorted(strange)) if found else f'function that starts with {begin}'}. It has: {', '.join(found)}")
    return [job for name, job in found.items() if not only or name in only]


def commands(lines):
    def asked(t):
        for line in lines:
            t.note(line, t.run(line))
    return [asked]


def main():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("mod")
    ask.add_argument("what", nargs="*", help="commands, or with --try the names of programs")
    ask.add_argument("--try", dest="file", type=Path)
    ask.add_argument("--engines", default="Java,Ours")
    ask.add_argument("--all", action="store_true")
    args = ask.parse_args()
    games = [one.strip() for one in args.engines.split(",")]
    if strange := set(games) - GAMES.keys():
        ask.error(f"no game is called {', '.join(strange)}. There are: {', '.join(GAMES)}")
    if len(games) < 2 or not args.file and not args.what:
        ask.error("name two games and something to try")
    jobs = programs(args.file, args.what) if args.file else commands(args.what)
    if "source" in setup_of(args.mod)["horizon"] and any(GAMES[one][0] == "horizon" and GAMES[one][1] for one in games):
        engine_of(args.mod)
    folder, results, begin = Path(tempfile.mkdtemp(prefix=f"quick-{args.mod}-")), {}, time.time()
    threads = [threading.Thread(target=lambda game=game: results.__setitem__(game, play(game, args.mod, jobs, folder / game.replace(" ", "-")))) for game in games]
    for one in threads:
        one.start()
    for one in threads:
        one.join()
    (folder / "answers.json").write_text(json.dumps(results, indent=1, default=str))
    print("\n".join(report(games, results, args.all)))
    print(f"{time.time() - begin:.0f} seconds. The logs and answers are in {folder}")
    for game in games:
        shutil.rmtree(folder / game.replace(" ", "-"), ignore_errors=True)
    return any(differ(results[games[0]], results[other]) for other in games[1:]) or not any(results.values())


if __name__ == "__main__":
    sys.exit(main())
