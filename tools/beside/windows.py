#!/usr/bin/env python3
"""Puts the real Java window and Horizon's own next to each other for one mod, does the same in both, and compares the pictures dot by dot.

    windows.py MOD start                     # opens both, on made-up screens. About a minute
    windows.py MOD start server              # the same, but ours also joins a real server, as Java's always does. For what friends see
    windows.py MOD blocks [WORD ...]         # every look of every block, from two sides, so all six faces are seen
    windows.py MOD icons [WORD ...]          # every item in the inventory
    windows.py MOD tips [WORD ...]           # the text when the mouse is on an item. The player's own figure is left out: it moves
    windows.py MOD --try FILE.py [NAME ...]  # your own: every function `look_...(w)` in FILE, or only the ones named
    windows.py MOD stop

A WORD takes only the names it is part of. `prepare.sh MOD windows` gets everything ready first. The names come from the original's own
files, so nothing is left out by hand, and a block or item that one of the games doesn't know is said.
The pictures land in ~/hz/beside/MOD/pictures: Java, ours, and what differs. They show other people's work: never in the repo or a public place.
This is no check: it saves no result, and nothing passes because of it. A still picture also says nothing about what moves.

In FILE, `w` is one window. Everything is done in both, and the pictures with the same name are compared:

    def look_wand_screen(w):
        w.run("item replace entity {me} weapon.mainhand with luminax:luminax_wand")
        w.key("v")
        w.click(200, 150)
        w.shot("screen", box=(50, 116, 802, 478))
"""

import argparse
import importlib.util
import json
import math
import os
import shutil
import signal
import subprocess
import sys
import time
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import quick

SCREENS = {"Java": ":77", "Ours": ":78"}
WIDE, HIGH = 854, 480
FAR = 4  # the same in both, or far and small things differ for no reason
APART = 30  # how much a dot may be off, of 255: the two games round light in their own way
MANY = 3  # and how many dots may be, of those that lie together
MANY_FAR = 4  # blocks stand further away: there one square of 2 by 2 is still rounding. So one wrong dot in a block's picture can slip through here
CENTRE = (4.5, 260.5, 4.5)
SIDE = 5
CELLS = [(x * 2, 260, z * 2) for z in range(SIDE) for x in range(SIDE)]
VIEWS = {"above": (-45, 45), "below": (135, -45)}
AWAY = 11.5
EYES = 1.62
INVENTORY = (250, 235, 604, 410)
FIGURE = (302, 86, 404, 232)  # the player in the inventory, who moves a little all the time
OPTIONS = {"guiScale": 2, "tutorialStep": "none", "onboardAccessibility": "false", "skipMultiplayerWarning": "true", "joinedFirstServer": "true",
           "renderDistance": FAR, "maxFps": 60, "fov": "0.0", "narrator": 0, "vignette": "false", "pauseOnLostFocus": "false", "bobView": "false",
           "soundCategory_master": "0.0", "chatVisibility": 2, "particles": 2}
PACK = None  # a folder with a resource pack that both windows start with
FLAT = {"level-type": "minecraft:flat", "generate-structures": "false", "gamemode": "creative", "spawn-protection": "0", "pause-when-empty-seconds": "0"}


def write_options(game):
    options = OPTIONS
    if PACK:
        shutil.copytree(PACK, game / "resourcepacks/ours")
        options = {**OPTIONS, "resourcePacks": '["vanilla","mod_resources","file/ours"]'}
    (game / "options.txt").write_text("".join(f"{key}:{value}\n" for key, value in options.items()))


# -- what there is to look at, from the original's own files

def looks(variants):
    """Every look a block's file names, as `facing=east,open=true`. In a file of parts, each part's own condition."""
    if "variants" in variants:
        return list(variants["variants"])
    found = [""]
    for part in variants.get("multipart", []):
        when = part.get("when", {})
        for one in when.get("OR", when.get("AND", [when])):
            text = ",".join(f"{key}={str(value).lower().split('|')[0]}" for key, value in one.items() if not isinstance(value, (list, dict)))
            if text not in found:
                found.append(text)
    return found


def of_the_original(jars):
    blocks, items = [], []
    for jar in jars:
        with zipfile.ZipFile(jar) as inside:
            for name in sorted(inside.namelist()):
                parts = name.split("/", 3)
                if len(parts) < 4 or parts[0] != "assets" or parts[1] == "minecraft" or not name.endswith(".json"):
                    continue
                thing = f"{parts[1]}:{parts[3].removesuffix('.json')}"
                if parts[2] == "blockstates":
                    blocks += [(thing, look) for look in looks(json.loads(inside.read(name)))]
                elif parts[2] == "items":
                    items.append(thing)
    return blocks, items


# -- the two pictures

def place(view, away=AWAY):
    """Where the eyes are, so that the middle of the blocks is in the middle of the picture."""
    yaw, pitch = map(math.radians, VIEWS[view])
    ahead = -math.sin(yaw) * math.cos(pitch), -math.sin(pitch), math.cos(yaw) * math.cos(pitch)
    return tuple(middle - away * step for middle, step in zip(CENTRE, ahead))


def on_screen(point, view):
    """(x, y, how big one block is there) in the picture, for the game's normal angle of 70 degrees."""
    yaw, pitch = map(math.radians, VIEWS[view])
    ahead = -math.sin(yaw) * math.cos(pitch), -math.sin(pitch), math.cos(yaw) * math.cos(pitch)
    right = -math.cos(yaw), 0, -math.sin(yaw)
    up = right[1] * ahead[2] - right[2] * ahead[1], right[2] * ahead[0] - right[0] * ahead[2], right[0] * ahead[1] - right[1] * ahead[0]
    way = [a - b for a, b in zip(point, place(view))]
    x, y, z = (sum(a * b for a, b in zip(way, line)) for line in (right, up, ahead))
    size = HIGH / 2 / math.tan(math.radians(35)) / z
    return WIDE / 2 + x * size, HIGH / 2 - y * size, size


def difference(one, other, apart=APART):
    """A picture that is white where the two differ."""
    from PIL import ImageChops
    red, green, blue = ImageChops.difference(one, other).split()
    return ImageChops.lighter(ImageChops.lighter(red, green), blue).point(lambda dot: 255 if dot > apart else 0)


def dots(picture):
    """How many dots differ in squares of at least 2 by 2. A line of one dot at the edge of a block is only rounding."""
    from PIL import ImageChops
    wide = picture.crop((-1, -1, picture.width + 1, picture.height + 1))
    corner = wide
    for way in ((-1, 0), (0, -1), (-1, -1)):
        corner = ImageChops.darker(corner, ImageChops.offset(wide, *way))
    # every corner of a full square stands for its four dots
    whole = ImageChops.lighter(ImageChops.lighter(corner, ImageChops.offset(corner, 1, 0)), ImageChops.lighter(ImageChops.offset(corner, 0, 1), ImageChops.offset(corner, 1, 1)))
    return whole.histogram()[255]


def squares(picture):
    """How many dots differ with all eight around them: nothing that is only one or two dots wide."""
    from PIL import ImageFilter
    return picture.filter(ImageFilter.MinFilter(3)).histogram()[255]


def solid(picture, lines=300):
    """`squares`, and everything when there are so many thin lines that they can't be rounding."""
    thin = dots(picture)
    return thin if thin > lines else squares(picture)


def screen_of(file):
    """What is on a made-up screen, straight from the file that Xvfb keeps it in: a hundred times as fast as asking the screen."""
    import struct
    from PIL import Image
    data = file.read_bytes()
    size, _, _, _, wide, high, *_ = head = struct.unpack(">25I", data[:100])
    line, colors = head[12], head[19]
    return Image.frombuffer("RGB", (wide, high), data[size + 12 * colors:][:line * high], "raw", "BGRX", line, 1).copy()


def beside(one, other, wrong, path):
    from PIL import Image
    sheet = Image.new("RGB", (one.width * 3, one.height))
    for at, picture in enumerate((one, other, wrong.convert("RGB"))):
        sheet.paste(picture, (one.width * at, 0))
    path.parent.mkdir(parents=True, exist_ok=True)
    sheet.save(path)


def around(point, view):
    x, y, size = on_screen(point, view)
    return tuple(map(round, (x - size * .8, y - size * .8, x + size * .8, y + size * .8)))


# -- the two windows

ANSWERS = 120  # seconds in which the game answers a question about itself. Without an end one that hung kept a computer for 36 minutes


class Window:
    def __init__(self, name, state):
        self.name, self.state = name, state
        self.env = {**os.environ, "DISPLAY": SCREENS[name]}
        self.rcon = None
        at = "" if name == "Java" else "ours_"
        self.me = "Tester" if f"{at}port" in state else "@s"
        self.pictures, self.answers = {}, {}
        if f"{at}port" in state:
            from rcon import Rcon
            self.rcon = Rcon(state[f"{at}port"], state[f"{at}password"])
        if name == "Ours":
            subprocess.run("xdotool windowfocus $(xdotool search --name Horizon | tail -1)", shell=True, env=self.env, capture_output=True)

    def control(self, *words):
        done = subprocess.run([self.state["ctl"], "--socket", self.state["socket"], *map(str, words)], capture_output=True, text=True, timeout=ANSWERS)
        return done.stdout + done.stderr

    def run(self, command):
        """A command, and what the game says. `{me}` is the player."""
        command = command.replace("{me}", self.me)
        if self.rcon:
            return self.rcon.run(command).strip()
        said = self.control("command", command)
        try:
            return "\n".join(json.loads(said).get("chat", [said])).strip()
        except ValueError:
            return said.strip()

    def tool(self, *words):
        subprocess.run(["xdotool", *map(str, words)], env=self.env, check=True, capture_output=True)

    def key(self, name):
        """Held for a moment, as a finger does: ours looks once a picture, and a slow computer draws few."""
        self.tool("keydown", name)
        time.sleep(.1)
        self.tool("keyup", name)
        time.sleep(.1)

    def write(self, text):
        self.tool("type", "--delay", "60", text)

    def move(self, x, y):
        self.tool("mousemove", x, y)

    def click(self, x, y, button=1):
        self.move(x, y)
        time.sleep(.15)
        self.tool("mousedown", button)
        time.sleep(.2)
        self.tool("mouseup", button)
        time.sleep(.1)

    def drag(self, *points):
        self.move(*points[0])
        self.tool("mousedown", 1)
        for point in points[1:]:
            self.move(*point)
        self.tool("mouseup", 1)
        time.sleep(.1)

    def inventory(self):
        self.key("e") if self.name == "Java" else self.control("open-inventory")
        time.sleep(.8)

    def close(self):
        self.key("Escape") if self.name == "Java" else self.control("close")
        time.sleep(.3)

    def select(self, number):
        """One of the nine places at the bottom, counted from 1."""
        self.key(str(number)) if self.name == "Java" else self.control("select", number)

    def in_menu(self):
        """Whether Java shows its own menu: the white letters of "Game Menu" have this many dots at this size."""
        return self.picture((360, 78, 492, 98)).convert("L").point(lambda dot: 255 if dot > 245 else 0).histogram()[255] == 460

    def leave(self):
        """Back to the world from any window. Java is asked with Escape until its own menu shows, which is the last one before the world."""
        if self.name == "Ours":
            self.control("close")
            return time.sleep(.3)
        for _ in range(6):
            self.key("Escape")
            for _ in range(15):
                time.sleep(.1)
                if self.in_menu():
                    self.key("Escape")
                    return time.sleep(.3)
        raise RuntimeError("Java's window doesn't come back to the world")

    def hide_bars(self):
        self.key("F1") if self.name == "Java" else self.control("key", "f1", "tap")
        time.sleep(.5)

    def wait(self, seconds):
        time.sleep(seconds)

    def picture(self, box=None):
        from PIL import Image
        try:
            picture = screen_of(Path(self.state["work"]) / f"{self.name}-screen/Xvfb_screen0")
        except (OSError, ValueError):  # opened by an older one of this program
            file = self.state["work"] + f"/{self.name}.png"
            subprocess.run(["import", "-window", "root", file], env=self.env, check=True)
            picture = Image.open(file).convert("RGB")
        return picture.crop(box) if box else picture

    def shot(self, name, box=None):
        self.pictures[name] = self.picture(box)

    def note(self, name, value):
        self.answers[name] = value

    def knows(self, commands):
        """The ones of these commands that the game says no to."""
        return {command for command in commands if "passed" not in self.run(command)}


def both(windows, job, *more):
    with ThreadPoolExecutor(2) as pool:
        return list(pool.map(lambda one: job(one, *more), windows))


def room(w):
    """A closed room with light from both sides, high above the clouds."""
    if w.name == "Ours":
        w.control("options-set", "vignette", "false")  # it doesn't take these from its file
        w.control("options-set", "particles", "2")
    for command in ("gamerule advance_time false", "gamerule advance_weather false", "gamerule spawn_mobs false", "gamerule random_tick_speed 0",
                    "time set noon", "weather clear", "gamemode spectator {me}", "tp {me} 4.5 260 4.5 0 0", "kill @e[type=!player]"):
        w.run(command)
    time.sleep(4)
    w.run("fill -9 246 -9 18 275 18 light_gray_concrete hollow")
    w.run("fill -9 246 -9 18 246 18 glowstone")
    w.run("fill -9 275 -9 18 275 18 glowstone")
    w.run("effect give {me} night_vision infinite 0 true")
    w.run("recipe give {me} *")  # or every new item brings a message in the corner
    return w.run("execute if block -9 260 0 light_gray_concrete")


# -- what can be looked at

def show(w, part, view):
    if view == "above":
        w.run("fill -1 259 -1 12 263 12 air strict")
        for (x, y, z), (block, look) in zip(CELLS, part):
            w.run(f"setblock {x} {y} {z} {block}[{look}] strict")
        w.run("kill @e[type=item]")
    x, y, z = place(view)
    yaw, pitch = VIEWS[view]
    w.run(f"tp {{me}} {x:.3f} {y - EYES:.3f} {z:.3f} {yaw} {pitch}")
    time.sleep(1.3)
    return w.picture()


def blocks(windows, wanted, folder):
    """[lines], how many looks were compared."""
    lines, parts = [], [wanted[at:at + len(CELLS)] for at in range(0, len(wanted), len(CELLS))]
    print(f"{len(wanted)} looks in {len(parts)} pictures from two sides", flush=True)
    both(windows, lambda w: w.run("gamemode spectator {me}"))
    both(windows, Window.hide_bars)
    try:
        for number, part in enumerate(parts):
            wrong = {}
            for view in VIEWS:
                one, other = both(windows, show, part, view)
                apart = difference(one, other)
                here = [(name, dots(apart.crop(around([p + .5 for p in cell], view)))) for cell, name in zip(CELLS, part)]
                found = [(name, much) for name, much in here if much > MANY_FAR]
                for name, much in found:
                    wrong.setdefault(name, []).append(f"{much} dots from {view}")
                rest = apart.copy()
                for cell in CELLS:
                    rest.paste(0, around([p + .5 for p in cell], view))
                if found or dots(rest) > MANY_FAR:
                    beside(one, other, apart, folder / f"blocks-{number}-{view}.png")
                    if dots(rest) > MANY_FAR:
                        lines.append(f"DIFFERENT something beside the blocks: {dots(rest)} dots from {view}, see blocks-{number}-{view}.png")
            asked = {f"execute if block {x} {y} {z} {block}[{look}]": (block, look) for (x, y, z), (block, look) in zip(CELLS, part)}
            for window, unknown in zip(windows, both(windows, lambda w: w.knows(asked))):
                lines += [f"NOT THERE in {window.name}: {asked[one][0]}[{asked[one][1]}], so it wasn't compared" for one in sorted(unknown)]
            lines += [f"DIFFERENT {block}[{look}]: {', '.join(said)}, see blocks-{number}" for (block, look), said in wrong.items()]
    finally:
        both(windows, Window.hide_bars)
    return lines, len(wanted)


def fill(w, part):
    w.run("clear {me}")
    said = {}
    for at, item in enumerate(part):
        slot = f"hotbar.{at}" if at < 9 else f"inventory.{at - 9}"
        said[item] = w.run(f"item replace entity {{me}} {slot} with {item}")
    unknown = {item for item, answer in said.items() if "nknown item" in answer}
    time.sleep(.4)
    return unknown


def slot(at):
    """The middle of a place in the inventory. At twice the size it is 352 by 332 dots."""
    left, top = WIDE // 2 - 176, HIGH // 2 - 166
    row = 142 if at < 9 else 84 + 18 * (at // 9 - 1)
    return left + 2 * (8 + 18 * (at % 9)) + 16, top + 2 * row + 16


def ready_for_items(w):
    for command in ("gamemode survival {me}", "fill 4 259 4 7 259 7 stone", "fill 3 260 3 5 262 4 light[level=15]", "tp {me} 4.5 260 4.5 0 0", "effect clear {me}"):
        w.run(command)
    time.sleep(1)


def items(windows, wanted, folder, tips=False):
    lines = []
    both(windows, ready_for_items)
    print(f"{len(wanted)} items", flush=True)
    for number, part in enumerate(wanted[at:at + 36] for at in range(0, len(wanted), 36)):
        for window, unknown in zip(windows, both(windows, fill, part)):
            lines += [f"NOT THERE in {window.name}: {item}, so it wasn't compared" for item in sorted(unknown)]
        both(windows, lambda w: (w.inventory(), w.move(9, 9), w.move(5, 5), w.wait(.3)))  # opening it puts the mouse in the middle
        kind = "tips" if tips else "icons"
        if tips:
            for at, item in enumerate(part):
                def hover(w):
                    w.move(*slot(at))
                    time.sleep(.4)
                    picture = w.picture()
                    picture.paste(0, FIGURE)
                    return picture
                one, other = both(windows, hover)
                apart = difference(one, other)
                if dots(apart) > MANY:
                    name = f"{kind}-{item.replace(':', '-').replace('/', '-')}.png"
                    beside(one, other, apart, folder / name)
                    lines.append(f"DIFFERENT {item}: {dots(apart)} dots, see {name}")
        else:
            one, other = both(windows, Window.picture)
            apart = difference(one, other)
            for at, item in enumerate(part):
                x, y = slot(at)
                if (much := dots(apart.crop((x - 18, y - 18, x + 18, y + 18)))) > MANY:
                    lines.append(f"DIFFERENT {item}: {much} dots, see {kind}-{number}.png")
            if dots(apart.crop(INVENTORY)):
                beside(one, other, apart, folder / f"{kind}-{number}.png")
        both(windows, Window.close)
    both(windows, lambda w: (w.run("clear {me}"), w.run("gamemode spectator {me}"), w.run("effect give {me} night_vision infinite 0 true")))
    return lines, len(wanted)


def tries(windows, jobs, folder):
    lines, count = [], 0
    for job in jobs:
        for w in windows:
            w.pictures, w.answers = {}, {}
        both(windows, job)
        one, other = windows
        name = job.__name__.removeprefix("look_")
        for shot in sorted({**one.pictures, **other.pictures}):
            count += 1
            if shot not in one.pictures or shot not in other.pictures:
                lines.append(f"DIFFERENT {name}, {shot}: only one of the two has this picture")
                continue
            apart = difference(one.pictures[shot], other.pictures[shot])
            beside(one.pictures[shot], other.pictures[shot], apart, folder / f"{name}-{shot}.png")
            if dots(apart) > MANY:
                lines.append(f"DIFFERENT {name}, {shot}: {dots(apart)} dots, see {name}-{shot}.png")
        wrong = quick.differ(one.answers, other.answers)
        count += len({**one.answers, **other.answers})
        lines += [f"DIFFERENT {name}, {what}: Java says {a}, ours {b}" for what, a, b in wrong]
    return lines, count


# -- starting and stopping

def client_folder():
    """The folder of Java's window, with its settings."""
    import client
    return client.ROOT / "game"


def open_java(mod, setup, work, state):
    """Java's server and window. Returns what has to be stopped."""
    import servers
    import client
    game = client.ROOT / "game"
    shutil.rmtree(game, ignore_errors=True)
    (game / "mods").mkdir(parents=True)
    for jar in setup["mods"]:
        shutil.copy2(jar, game / "mods")
    write_options(game)
    shutil.rmtree(work / "java-server", ignore_errors=True)
    server = servers.JavaServer(work / "java-server", {**setup, "properties": FLAT})
    server.__enter__()
    state |= {"port": server.rcon_port, "password": server.password}
    start = json.loads(client.get_ready(mod).read_text())
    env = {key: value for key, value in os.environ.items() if key not in ("JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS")}
    window = subprocess.Popen([setup["java"], *start, "--quickPlayMultiplayer", f"127.0.0.1:{server.port}"], cwd=game, stderr=subprocess.STDOUT,
                              env={**env, "DISPLAY": SCREENS["Java"], "LIBGL_ALWAYS_SOFTWARE": "1"}, stdout=open(work / "java.log", "w"))
    return server, window


def open_ours(mod, setup, work, state, join=None):
    game, plain = work / "ours", Path(setup["plain"])
    shutil.rmtree(game, ignore_errors=True)
    (game / "run").mkdir(parents=True, mode=0o700)
    write_options(game)
    packed = setup.get("mods", [])
    engine = plain if packed else quick.engine_of(mod)
    for one in packed:
        (game / "mods").mkdir(exist_ok=True)
        shutil.copy2(one, game / "mods")
    state |= {"ctl": str(plain.with_name("horizon-ctl")), "socket": str(game / "run/control.sock")}
    world = ["--server", join] if join else ["--creative", "--test-terrain", "--world", "Look"]
    return subprocess.Popen([str(engine), "--resources", setup["resources"], "--game-dir", str(game), "--home", str(game / "home"), "--width", str(WIDE),
                             "--height", str(HIGH), *world, "--render-distance", str(FAR), "--control", "--control-socket", state["socket"],
                             "--name", "Tester"], cwd=game, stderr=subprocess.STDOUT, stdout=open(work / "ours.log", "w"),
                            env={**os.environ, "DISPLAY": SCREENS["Ours"], "XDG_RUNTIME_DIR": str(game / "run"), "HORIZON_NO_AUDIO": "1"})


def our_server(mod, setup, work, state):
    """A real server of ours, with the mod in it."""
    import servers
    for folder in (work / "ours-server", work / "ours-server-home"):
        shutil.rmtree(folder, ignore_errors=True)
    packed = setup.get("mods", [])
    server = servers.HorizonServer(work / "ours-server", {**setup, "engine_path": setup["plain"] if packed else quick.engine_of(mod), "properties": FLAT})
    server.__enter__()
    state |= {"ours_port": server.rcon_port, "ours_password": server.password}
    return server


def stay(mod, join=False):
    """Holds everything until `stop`, or until one of the windows is gone."""
    work, setup = work_of(mod), quick.setup_of(mod)
    state, running, servers = {"pid": os.getpid(), "work": str(work)}, [], []

    def end(*_):
        raise SystemExit
    signal.signal(signal.SIGTERM, end)
    try:
        for name, screen in SCREENS.items():
            (work / f"{name}-screen").mkdir(exist_ok=True)
            running.append(subprocess.Popen(["Xvfb", screen, "-screen", "0", f"{WIDE}x{HIGH}x24", "-nocursor", "-fbdir", str(work / f"{name}-screen")], stderr=subprocess.DEVNULL))
        time.sleep(1)
        if join:
            servers.append(our_server(mod, setup["horizon"], work, state))
        ours = open_ours(mod, setup["horizon"], work, state, f"127.0.0.1:{servers[0].port}" if join else None)
        running.append(ours)
        server, java = open_java(mod, setup["java"], work, state)
        servers.append(server)
        running.append(java)
        (work / "windows.part").write_text(json.dumps(state))
        (work / "windows.part").replace(work / "windows.json")
        while all(one.poll() is None for one in running):
            time.sleep(1)
        print(f"one of the windows stopped by itself: {[one.args[0] for one in running if one.poll() is not None]}", flush=True)
    finally:
        (work / "windows.json").unlink(missing_ok=True)
        for one in reversed(running):
            if one.poll() is None:
                one.terminate()
                try:
                    one.wait(20)
                except subprocess.TimeoutExpired:
                    one.kill()
        for server in servers:
            server.__exit__(None, None, None)


def stop(mod, longest=40):
    state, end = state_of(mod), time.time() + longest
    if state:
        os.kill(state["pid"], signal.SIGTERM)
    while state and Path(f"/proc/{state['pid']}").exists() and time.time() < end:  # until all it held is gone: the screens can't be there twice
        time.sleep(.2)
    return bool(state)


def work_of(mod):
    return quick.HZ / "beside" / mod


def state_of(mod):
    try:
        return json.loads((work_of(mod) / "windows.json").read_text())
    except FileNotFoundError:
        return None


def start(mod, join=False, wait=300):
    if state_of(mod):
        return "They are open already."
    work = work_of(mod)
    work.mkdir(parents=True, exist_ok=True)
    log = open(work / "windows.log", "w")
    holder = subprocess.Popen([sys.executable, __file__, mod, "stay", *["server"] * join], stdout=log, stderr=log, stdin=subprocess.DEVNULL, start_new_session=True)
    end = time.time() + wait
    while time.time() < end:
        if holder.poll() is not None:
            raise SystemExit(f"They didn't open:\n{(work / 'windows.log').read_text()[-3000:]}")
        if state := state_of(mod):
            windows = [Window(name, state) for name in SCREENS]
            ready = "Tester" in windows[0].run("list") and '"world"' in windows[1].control("state")
            if ready:
                said = both(windows, room)
                both(windows, lambda w: (w.click(WIDE // 2, HIGH // 2, 3), w.leave()))  # the first click only gives ours the mouse
                time.sleep(15)  # the dark edge of the screen needs this long to settle
                return "Both windows are open." if all("passed" in one for one in said) else f"The room isn't right: {said}"
        time.sleep(1)
    os.kill(holder.pid, signal.SIGTERM)
    raise SystemExit(f"Not both were in a world after {wait} seconds. See java.log, ours.log and windows.log in {work}")


def main():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("mod")
    ask.add_argument("what", nargs="*")
    ask.add_argument("--try", dest="file", type=Path)
    args = ask.parse_args()
    what, words = (None, args.what) if args.file else (args.what[0] if args.what else None, args.what[1:])
    if what == "stay":
        return stay(args.mod, "server" in words)
    if what == "start":
        return print(start(args.mod, "server" in words))
    state = state_of(args.mod)
    if what == "stop":
        return print("Stopped." if stop(args.mod) else "They weren't open.")
    if not args.file and what not in ("blocks", "icons", "tips"):
        ask.error("say start, blocks, icons, tips, stop, or --try FILE.py")
    if not state:
        raise SystemExit(f"First: windows.py {args.mod} start")
    windows, folder = [Window(name, state) for name in SCREENS], work_of(args.mod) / "pictures"
    begin = time.time()
    if args.file:
        lines, count = tries(windows, quick.programs(args.file, words, "look_"), folder)
    else:
        found = of_the_original(quick.setup_of(args.mod)["java"]["mods"])
        wanted = [one for one in found[what != "blocks"] if not words or any(word in str(one) for word in words)]
        lines, count = blocks(windows, wanted, folder) if what == "blocks" else items(windows, wanted, folder, what == "tips")
    print("\n".join(lines))
    print(f"{count} compared, {len(lines)} to look at, in {time.time() - begin:.0f} seconds. Pictures: {folder}" if count else "Nothing was compared.")
    return bool(lines) or not count


if __name__ == "__main__":
    sys.exit(main())
