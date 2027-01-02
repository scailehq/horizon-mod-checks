#!/usr/bin/env python3
"""Do the same geodes grow in the same places? Makes the same land with the Java mod and with ours, and compares every
block of the mod in it. Every ore is switched on, with five times as many geodes, so there is plenty to compare.

    geodes.py --setup SETUP.toml --engine HORIZON_ENGINE_WITH_THE_MOD --out FOLDER [--seed N] [--defaults]
              [--dimension NAME] [--place N] [--small] [--pack]

A few blocks in a thousand differ, for the game's own amethyst too: which block of a geode is a budding one. So it ends with 1 when
more than one in 200 differ (100 blocks where there's little land), or when a geode is missing, somewhere else or much smaller.
SETUP.toml is the twin run's. The game's own amethyst is compared too: where that differs, Minecraft itself changed.
With --small a difference is looked at again: both games make the land from its four sides, and every chunk is compared with the play
that is most like it, see `closest`.
A folder an earlier run made isn't made again, only read.
"""
import argparse
import collections
import gzip
import io
import json
import re
import struct
import sys
import time
import tomllib
import zipfile
import zlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "tools/twin"))
import servers  # noqa: E402

DEFAULTS = (REPO / "mods/geore/src/common.toml").read_text()
SIDE = 32  # chunks
PLACES = {"minecraft:overworld": [(64, 64), (-400, 200)], "minecraft:the_nether": [(64, 64)],
          "minecraft:the_end": [(80, 80), (-400, 200)]}  # among the outer islands
OURS = re.compile(rb"geore:|minecraft:[a-z_]*amethyst[a-z_]*")
WAYS = ("east", "west", "south", "north")
SMALL = {1: ">b", 2: ">h", 3: ">i", 4: ">q", 5: ">f", 6: ">d"}


def nbt(data):
    """A saved chunk as dicts and lists."""
    at = 0

    def take(form):
        nonlocal at
        value = struct.unpack_from(form, data, at)
        at += struct.calcsize(form)
        return value[0] if len(value) == 1 else value

    def text():
        nonlocal at
        size = take(">H")
        at += size
        return data[at - size:at].decode("utf-8", "replace")

    def many(form, wide):
        nonlocal at
        size = take(">i")
        at += size * wide
        return struct.unpack_from(f">{size}{form}", data, at - size * wide)

    def value(kind):
        if kind in SMALL:
            return take(SMALL[kind])
        if kind == 8:
            return text()
        if kind == 9:
            inner, size = take(">b"), take(">i")
            return [value(inner) for _ in range(size)]
        if kind == 10:
            out = {}
            while inner := take(">b"):
                name = text()
                out[name] = value(inner)
            return out
        return many({7: "b", 11: "i", 12: "q"}[kind], {7: 1, 11: 4, 12: 8}[kind])

    take(">b")
    text()
    return value(10)


def chunks(region):
    """The saved chunks of a region file, each unpacked."""
    data = region.read_bytes()
    for i in range(min(1024, len(data) // 4)):
        place = struct.unpack_from(">I", data, 4 * i)[0]
        if place:
            start = (place >> 8) * 4096
            size, how = struct.unpack_from(">IB", data, start)
            packed = data[start + 5:start + 4 + size]
            if how not in (1, 2, 3):
                raise SystemExit(f"{region}: a chunk is packed in a way this can't read ({how})")
            yield gzip.decompress(packed) if how == 1 else zlib.decompress(packed) if how == 2 else packed


def found(region):
    """Every block of the mod, and of amethyst, in a region file: {(x, y, z): block with its state}, and which chunks."""
    blocks, full = {}, set()
    for data in chunks(region):
        # Reading a chunk whole is slow, and most have nothing for us.
        status = b"minecraft:full" in data
        if not status:
            continue
        if not OURS.search(data):
            x, z = (struct.unpack_from(">i", data, data.index(b"\x03\x00\x04" + name) + 7)[0] for name in (b"xPos", b"zPos"))
            full.add((x, z))
            continue
        chunk = nbt(data)
        full.add((chunk["xPos"], chunk["zPos"]))
        for section in chunk["sections"]:
            palette = section.get("block_states", {}).get("palette", [])
            wanted = {}
            for n, state in enumerate(palette):
                # 26.4 writes {id, properties}, or only the name, by itself or under an empty key.
                if isinstance(state, str):
                    state = {"Name": state}
                state = {"Name": state.get("Name") or state.get("id") or state.get(""),
                         "Properties": state.get("Properties") or state.get("properties") or {}}
                if OURS.match(state["Name"].encode()):
                    # 26.4 leaves out what is as usual, so this does for both.
                    more = ",".join(f"{k}={v}" for k, v in sorted(state["Properties"].items())
                                    if (k, v) not in {("facing", "up"), ("waterlogged", "false")})
                    wanted[n] = state["Name"] + (f"[{more}]" if more else "")
            if not wanted:
                continue
            bits = max(4, (len(palette) - 1).bit_length())
            each, mask = 64 // bits, (1 << bits) - 1
            for w, word in enumerate(section["block_states"].get("data", [])):
                word &= (1 << 64) - 1
                for n in range(each):
                    state = word >> bits * n & mask
                    if state in wanted and (i := w * each + n) < 4096:
                        blocks[(chunk["xPos"] * 16 + (i & 15), section["Y"] * 16 + (i >> 8),
                                chunk["zPos"] * 16 + (i >> 4 & 15))] = wanted[state]
    return blocks, full


def strips(way, cx, cz):
    """The land in strips of one chunk wide, from one side to the other: the first and last block of each."""
    x, z, far = cx * 16, cz * 16, SIDE * 16 - 1
    each = range(0, SIDE * 16, 16) if way in ("east", "south") else range(SIDE * 16 - 16, -1, -16)
    return [(x + n, z, x + n + 15, z + far) if way in ("east", "west") else (x, z + n, x + far, z + n + 15) for n in each]


def grow(make, way=None):
    """Makes the land in one game, unless an earlier run did, and reads it back: {dimension: (blocks, chunks)}. With `way` it is made strip
    after strip in that direction, so that it's the same chunk that comes first in both games."""
    if (folder := make().folder).exists():
        return read(folder)
    with make() as server:
        if hasattr(server.rcon, "socket"):
            server.rcon.socket.settimeout(600)  # Java makes all the land it is asked for before it answers
        for _ in range(60):  # loading a mod's world can still be going on
            if "Unknown" not in server.run("list"):
                break
            time.sleep(1)
        server.run("gamerule random_tick_speed 0")  # or buds go on growing while the rest is made
        for dimension, corners in PLACES.items():
            for corner in corners if way else ():
                for x, z, x2, z2 in strips(way, *corner):
                    server.run(f"execute in {dimension} run forceload add {x} {z} {x2} {z2}")
                    for spot in [(a, b) for a in range(x, x2, 16) for b in range(z, z2, 16)]:
                        while "Test passed" not in server.run(f"execute in {dimension} if loaded {spot[0]} 0 {spot[1]}"):
                            time.sleep(0.05)
            for cx, cz in corners if not way else ():
                for dx in range(0, SIDE, 16):
                    for dz in range(0, SIDE, 16):
                        x, z = (cx + dx) * 16, (cz + dz) * 16
                        print(server.engine, dimension, server.run(
                            f"execute in {dimension} run forceload add {x} {z} {x + 255} {z + 255}")[:90], flush=True)
        for dimension, corners in PLACES.items():
            for cx, cz in corners:
                last = f"{(cx + SIDE - 1) * 16} 0 {(cz + SIDE - 1) * 16}"
                spots = [f"{(cx + dx) * 16} 0 {(cz + dz) * 16}" for dx in range(0, SIDE, 5) for dz in range(0, SIDE, 5)]
                for spot in [*spots, last]:
                    while "Test passed" not in server.run(f"execute in {dimension} if loaded {spot}"):
                        time.sleep(0.5)
        server.run("save-all flush")
        time.sleep(3)
        server.run("tick freeze")
    return read(folder)


def read(folder):
    out = {}
    for dimension, corners in PLACES.items():
        name = dimension.split(":")[1]
        homes = [p for p in folder.glob("world/**/region") if (name in str(p) or name == "overworld" and p == folder / "world/region"
                                                               or name == "the_nether" and "DIM-1" in str(p))]
        blocks, full = {}, set()
        for region in sorted(f for home in homes for f in home.glob("*.mca")):
            more, there = found(region)
            blocks |= more
            full |= there
        wanted = {(cx + dx, cz + dz) for cx, cz in corners for dx in range(SIDE) for dz in range(SIDE)}
        out[dimension] = ({p: b for p, b in blocks.items() if (p[0] >> 4, p[2] >> 4) in wanted}, full & wanted)
    return out


def without_icicles(jar):
    """A data pack that takes the large icicles out of 26.4's ice caves. Minecraft draws a feature's luck by its place in
    the list of all features, and the icicles come right before a mod's geodes: with them every geode is somewhere else
    than in 26.1.2, whoever adds it."""
    with zipfile.ZipFile(jar) as outer:
        inner = next(n for n in outer.namelist() if re.match(r"META-INF/versions/.*\.jar$", n))
        with zipfile.ZipFile(io.BytesIO(outer.read(inner))) as game:
            biome = json.loads(game.read("data/minecraft/worldgen/biome/ice_caves.json"))
    before = json.dumps(biome)
    biome["features"] = [[f for f in step if f != "minecraft:large_icicle"] for step in biome["features"]]
    assert json.dumps(biome) != before, "the ice caves have no large icicles any more: is this still needed?"
    return {"old_order": {"pack.mcmeta": '{"pack":{"description":"twin","min_format":1,"max_format":9999}}',
                          "data/minecraft/worldgen/biome/ice_caves.json": json.dumps(biome)}}


def by_a_pack():
    """A world's own data pack that says something else about geodes: a file in the place of the mod's, one of the mod's own type, one
    whose condition doesn't hold, and a filter that hides one of the mod's."""
    place = "neoforge/biome_modifier"

    def grows(ore, biomes, kind="neoforge:add_features", **more):
        return json.dumps({"type": kind, "biomes": biomes, "features": f"geore:{ore}_geode", "step": "local_modifications", **more})
    return {"geodes": {
        "pack.mcmeta": json.dumps({"pack": {"description": "twin", "min_format": 1, "max_format": 9999},
                                   "filter": {"block": [{"namespace": "geore", "path": f"{place}/lapis_geode.json"}]}}),
        f"data/geore/{place}/coal_geode.json": grows("coal", []),
        f"data/geore/{place}/iron_geode.json": grows("iron", "#minecraft:is_nether"),
        f"data/geore/{place}/emerald_geode.json": grows("emerald", "#minecraft:is_overworld",
                                                       **{"neoforge:conditions": [{"type": "neoforge:mod_loaded", "modid": "nobody_has_this"}]}),
        f"data/twin/{place}/gold_too.json": grows("gold", "#minecraft:is_nether", "geore:add_config_features", enabledConfig="gold"),
        f"data/twin/{place}/no_such_switch.json": grows("diamond", "#minecraft:is_nether", "geore:add_config_features", enabledConfig="nothing"),
    }}


def ore(block):
    """Which ore a block belongs to."""
    name = block.split("[")[0].split(":")[1]
    return re.sub(r"^(budding|small|medium|large)_|_(cluster|bud|block)$", "", re.sub(r"_bud$", "", name))


def geodes(there, here, both):
    """The places where a geode of one game isn't a geode of the other: (ore, place, blocks in Java, blocks here, the same). It looks at
    cubes of 16 blocks. In one with only the rim of a geode a few blocks say nothing."""
    cubes = collections.defaultdict(lambda: ({}, {}))
    for side, blocks in enumerate((there, here)):
        for place, block in blocks.items():
            if (place[0] >> 4, place[2] >> 4) in both and (name := ore(block)) != "amethyst":
                cubes[name, tuple(16 * (n >> 4) for n in place)][side][place] = block
    for (name, where), (a, b) in sorted(cubes.items()):
        same = sum(b.get(place) == block for place, block in a.items())
        if max(len(a), len(b)) >= 40 and same < 0.6 * max(len(a), len(b)):
            yield name, where, len(a), len(b), same


def closest(theirs, ours):
    """One land for each game out of several plays: of every chunk the play of Java and the play of ours that are most alike. A geode that
    is missing, somewhere else or of other blocks differs in all of them, so it stays."""
    there, here = {}, {}
    for dimension in PLACES:
        sides = []
        for plays in (theirs, ours):
            side = []
            for blocks, _ in (play[dimension] for play in plays):
                side.append(collections.defaultdict(dict))
                for place, block in blocks.items():
                    side[-1][place[0] >> 4, place[2] >> 4][place] = block
            sides.append(side)
        both = set.intersection(*(play[dimension][1] for play in theirs + ours))
        there[dimension], here[dimension] = ({}, both), ({}, both)
        for chunk in both:
            a, b = min(((a.get(chunk, {}), b.get(chunk, {})) for a in sides[0] for b in sides[1]), key=lambda pair: len(pair[0].items() ^ pair[1].items()))
            there[dimension][0].update(a)
            here[dimension][0].update(b)
    return there, here


def judge(theirs, again, ours):
    """Prints what one play of ours has that neither play of Java has, and says whether that is too much."""
    wrong, every, lost = 0, 0, []
    for dimension in PLACES:
        (there, made_there), (here, made_here) = theirs[dimension], ours[dimension]
        twice, made_twice = again[dimension]
        both = made_there & made_twice & made_here
        print(f"\n{dimension}: {len(both)} chunks made in both ({len(made_there)} in Java, {len(made_here)} here)")
        count = collections.defaultdict(lambda: [0, 0, 0, 0])
        examples = collections.defaultdict(list)
        for place in there.keys() | here.keys():
            if (place[0] >> 4, place[2] >> 4) not in both:
                continue
            a, b = there.get(place), here.get(place)
            name = ore(a or b)
            count[name][0] += a is not None
            count[name][1] += b is not None
            count[name][3] += a != twice.get(place)
            if b not in (a, twice.get(place)):
                count[name][2] += 1
                examples[name].append((place, a, b))
        lost += [f"{dimension} {ore} near {where}: {a} blocks in Java, {b} here, {same} the same" for ore, where, a, b, same in geodes(there, here, both)]
        for name, (a, b, differ, chance) in sorted(count.items()):
            every += a if name != "amethyst" else 0
            print(f"  {name:16} Java {a:6}  here {b:6}  different {differ:6}  between two Javas {chance:6}", *sorted(examples[name])[:2] if differ else "")
            wrong += differ if name != "amethyst" else 0
    print(f"\n{wrong} of {every} blocks of the mod differ.", *lost, sep="\n")
    if not every:
        print("No geode of the mod at all, so nothing was compared.")
    return bool(lost) or not every or wrong > max(100, every / 200)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--setup", type=Path, required=True)
    parser.add_argument("--engine", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--seed", default="424242")
    parser.add_argument("--defaults", action="store_true", help="the mod's own settings, as players have them")
    parser.add_argument("--dimension", action="append", choices=PLACES, help="only this one; may be given more than once")
    parser.add_argument("--place", type=int, help="only the first or second stretch of land of each dimension")
    parser.add_argument("--small", action="store_true", help="a quarter of the land, and Java makes it once: for a full run, which plays this in several pieces")
    parser.add_argument("--pack", action="store_true", help="with a data pack in the world that changes where some geodes grow")
    args = parser.parse_args()
    if args.small:
        global SIDE
        SIDE = 16
    if args.place:
        PLACES.update({dimension: corners[args.place - 1:args.place] for dimension, corners in PLACES.items()})
    for dimension in PLACES.keys() - set(args.dimension or PLACES):
        del PLACES[dimension]
    setup = tomllib.loads(args.setup.read_text())
    text = DEFAULTS
    if not args.defaults:
        text = re.sub(r"(?m)^(\t+generate\w+) = false", r"\1 = true", text)
        head, balance = text.split("[Balancing.GeOreSpawnRate]")
        text = head + "[Balancing.GeOreSpawnRate]" + re.sub(r"(?m)^(\t+\w+) = 1\.0", r"\1 = 5.0", balance)
    same = {"properties": {"level-type": "minecraft:normal", "level-seed": args.seed}, "files": {"config/geore-common.toml": text}}
    java = {**setup["java"], **same}
    horizon = {**setup["horizon"], **same, "engine_path": args.engine, "mods": [],
               "packs": without_icicles(Path(setup["horizon"]["reports"]).parents[1] / "server.jar")}
    if args.pack:
        java["packs"], horizon["packs"] = by_a_pack(), horizon["packs"] | by_a_pack()
    args.out.mkdir(parents=True, exist_ok=True)
    # Java makes it twice. What differs between those two is up to which chunk is made first, not to the mod.
    with ThreadPoolExecutor(3) as pool:
        ours = pool.submit(grow, lambda: servers.HorizonServer(args.out / "horizon", horizon))
        theirs = pool.submit(grow, lambda: servers.JavaServer(args.out / "java", java))
        again = theirs if args.small else pool.submit(grow, lambda: servers.JavaServer(args.out / "java-again", java))
        theirs, again, ours = theirs.result(), again.result(), ours.result()
    bad = judge(theirs, again, ours)
    if bad and args.small:
        # Where two geodes want the same place, the chunk that is made first wins, and that is up to chance in both games: on one computer Java
        # gives such a place to the one geode every time, and on another to the other. So both make the land from its four sides, strip after
        # strip. What is different then in every play of ours from every play of Java's isn't chance.
        print("\nDifferent, so both games make the same land again, from each side.")
        with ThreadPoolExecutor(2) as pool:
            here = [pool.submit(grow, lambda way=way: servers.HorizonServer(args.out / f"horizon-{way}", horizon), way) for way in WAYS]
            there = [pool.submit(grow, lambda way=way: servers.JavaServer(args.out / f"java-{way}", java), way) for way in WAYS]
            one, other = closest([theirs, *(play.result() for play in there)], [ours, *(play.result() for play in here)])
        bad = judge(one, one, other)
        print("\nIt stayed different." if bad else "\nThe same from another side: which chunk is made first is up to chance.")
    return bad


if __name__ == "__main__":
    try:
        sys.exit(main())
    finally:
        servers.kill_all()
