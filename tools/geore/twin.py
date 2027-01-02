#!/usr/bin/env python3
"""Writes the twin run's script for GeOre: twin.py > tools/twin/scripts/geore/twin.toml

A script and not a hand-written file, because most situations are played with every ore.
"""
import json
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from twin_cases import Script, at, digging, placing, shows, spots, turning  # noqa: E402

MOD = Path(__file__).resolve().parents[2] / "mods/geore"
ID = "geore"
ORES = re.findall(r'^    \("(\w+)", 0x', (MOD / "src/ores.rs").read_text(), re.M)
KINDS = ["{}_block", "budding_{}", "{}_cluster", "large_{}_bud", "medium_{}_bud", "small_{}_bud", "{}_tinted_glass"]
BUDS = KINDS[5], KINDS[4], KINDS[3], KINDS[2]
SIDES = {"down": (0, -1, 0), "up": (0, 1, 0), "north": (0, 0, -1), "south": (0, 0, 1), "west": (-1, 0, 0), "east": (1, 0, 0)}
OPPOSITE = {"down": "up", "up": "down", "north": "south", "south": "north", "west": "east", "east": "west"}
EITHER = ["Test passed", "Test failed"]
GAMES = "java", "horizon"
recipes = {p.stem: json.loads(p.read_text()) for p in sorted((MOD / f"data/{ID}/recipe").glob("*.json"))}
tags = sorted({r["geore:result_tag"] for r in recipes.values() if "geore:result_tag" in r})

unlocks = sorted(p.stem for p in (MOD / f"data/{ID}/advancement/recipes/misc").glob("*_from_*.json"))

script = Script({"flat": 4, "grow": 3, "tags": 1, "late_tags": 1, "settings": 1, "changed": 1})
case = script.case


# What a command can't ask both games in the same words is asked by a small data pack, written for each. Horizon's own
# `execute if block #tag` also doesn't see what a data pack changes in a mod's block tag, though the game does.
CARRY = {"relocation": "#c:relocation_not_supported", "budding": f"#{ID}:budding_geore", "all_budding": "#c:budding_blocks",
         "create": "#create:non_movable"}
ASKED = {**{f"light_{n}": {"light": {"light": n}} for n in (0, 1, 3, 4)},
         **{name: {"block": {"blocks": tag}} for name, tag in CARRY.items()}}


def asking_block(x, y, z, names, over):
    """Asks each question about a place again and again, from command blocks `over` it: with regions on, Horizon's console
    can't ask them about ground that belongs to a region. The commands that make them, and what shows the answers."""
    blocks = [(dx, name) for dx, name in zip((-1, 0, 1, 2), names, strict=False)]
    return [f"setblock {at(x + dx, y + over, z)} minecraft:repeating_command_block{{auto:1b,Command:"
            f"\"execute positioned {at(-dx, -over, 0)} if predicate twin:{name}\"}}" for dx, name in blocks], [
            f"command data get block {at(x + dx, y + over, z)} SuccessCount" for dx, name in blocks]


ANSWERED = {True: "block data: 1\"", False: "block data: 0\""}


def asking(game):
    """The data pack's files. Minecraft 26.4 calls the kind of a condition its type."""
    key = "condition" if game == "java" else "type"
    return {"pack.mcmeta": '{"pack":{"description":"twin","min_format":1,"max_format":9999}}',
            **{f"data/twin/predicate/{name}.json": json.dumps({key: "minecraft:location_check", "predicate": what})
               for name, what in ASKED.items()}}


def of(kind, ore):
    return f"{ID}:{kind.replace('{}', ore)}"


def named(tag):
    """Something of the game's own for the tag to name, a different one for each tag."""
    items = ["apple", "bone", "brick", "bucket", "clay_ball", "coal", "diamond", "emerald", "feather", "flint", "gold_ingot",
             "honeycomb", "iron_ingot", "lapis_lazuli", "leather", "paper", "slime_ball", "string", "wheat"]
    return "minecraft:" + items[tags.index(tag)]


# Every block exists, stays where it is put, and drops the same for every kind of tool.
places = spots(ORES, 6)
tools = ["stick", "wooden_pickaxe", "iron_pickaxe", "diamond_axe",
         'iron_pickaxe[enchantments={"minecraft:silk_touch":1}]', 'stick[enchantments={"minecraft:silk_touch":1}]']
for kind in KINDS:
    case(f"every {kind.replace('{}', 'ore')} and what it drops",
         [f"setblock {at(x, 0, z)} {of(kind, ore)}" for ore, (x, z) in places],
         [shows(x, 0, z, of(kind, ore)) for ore, (x, z) in places]
         + [f"command loot replace block {at(0, 0, 25)} container.0 mine {at(x, 0, z)} minecraft:{tool}"
            for tool in tools for _, (x, z) in places],
         ["Test passed", "Dropped"], before=[f"setblock {at(0, 0, 25)} minecraft:barrel"])

# What the tags both versions have say about each kind.
some = ["coal", "ancient_debris", "quartz", "ruby", "allthemodium"]
things = spots([of(kind, ore) for kind in KINDS for ore in some], 6)
new = {"blocks_dolphin_jump", "blocks_fluid_flow", "blocks_lava_fire_spread", "blocks_motion", "blocks_motion_in_heightmap",
       "blocks_motion_in_heightmap_no_leaves", "blocks_motion_no_leaves", "entities_can_teleport_to",
       "ice_melts_when_destroyed_above"}
folder = MOD / "data"
block_tags = [f"{p.relative_to(folder).parts[0]}:{Path(*p.relative_to(folder).parts[3:]).with_suffix('').as_posix()}"
              for name in ("c", ID, "minecraft") for p in sorted((folder / name / "tags/block").rglob("*.json"))]
block_tags = [t for t in block_tags if t.split(":")[1] not in new
              and (t.count("/") == 0 or t.split("/")[-1] in some + ["pickaxe", "tinted", *(f"geore_{o}" for o in some)])]
case("what each block counts as", [f"setblock {at(x, 0, z)} {b}" for b, (x, z) in things],
     [shows(x, 0, z, "#" + t) for t in block_tags for _, (x, z) in things], EITHER)

# Each side grows on its own until it is a cluster, whatever the order.
FAST = "gamerule minecraft:random_tick_speed 20000"
grown = lambda ore, x, y, z, wet="false": [
    shows(x + a, y + b, z + c, f"{of(KINDS[2], ore)}[facing={side},waterlogged={wet}]") for side, (a, b, c) in SIDES.items()]
apart = spots(ORES, 6)
case("grown on every side", [FAST] + [f"setblock {at(x, 4, z)} {of(KINDS[1], ore)}" for ore, (x, z) in apart],
     [w for ore, (x, z) in apart for w in grown(ore, x, 4, z)], ["Test passed"], ticks=200, read=[200], kind="grow")

still = spots(ORES[:12] + ["amethyst"], 6)
def budding(ore):
    return "minecraft:budding_amethyst" if ore == "amethyst" else of(KINDS[1], ore)
def bud(kind, ore, state):
    name = kind.replace("{}", ore)
    return f"{'minecraft' if ore == 'amethyst' else ID}:{name}[{state}]"
case("grown under water", [FAST] + [c for ore, (x, z) in still for c in (
         f"fill {at(x - 2, 0, z - 2)} {at(x + 2, 4, z + 2)} minecraft:glass", f"fill {at(x - 1, 1, z - 1)} {at(x + 1, 3, z + 1)} minecraft:water",
         f"setblock {at(x, 2, z)} {budding(ore)}")],
     [shows(x + a, 2 + b, z + c, bud(KINDS[2], ore, f"facing={side},waterlogged=true"))
      for ore, (x, z) in still for side, (a, b, c) in SIDES.items()], ["Test passed"], ticks=200, read=[200], kind="grow")

# Each side has water of its own with nothing beside it. In a pool a dry bud gets wet again from the water around it, and nobody would see that it grew dry
case("grown in water that stands alone", [FAST] + [c for ore, (x, z) in still[:4] for c in (
         f"fill {at(x - 2, 0, z - 2)} {at(x + 2, 4, z + 2)} minecraft:glass", *(f"setblock {at(x + a, 2 + b, z + c)} minecraft:water" for a, b, c in SIDES.values()),
         f"setblock {at(x, 2, z)} {budding(ore)}")],
     [shows(x + a, 2 + b, z + c, bud(KINDS[2], ore, f"facing={side},waterlogged=true"))
      for ore, (x, z) in still[:4] for side, (a, b, c) in SIDES.items()], ["Test passed"], ticks=200, read=[200], kind="grow")

# Falling water is as high as still water, but nothing it touches holds it. Low water isn't grown into at all.
case("beside running water", [FAST] + [c for ore, (x, z) in still for c in (
         f"fill {at(x - 1, 0, z - 1)} {at(x + 2, 6, z + 1)} minecraft:glass",
         f"fill {at(x + 1, 1, z)} {at(x + 1, 4, z)} minecraft:water[level=8]",
         f"setblock {at(x + 1, 5, z)} minecraft:water", f"setblock {at(x, 2, z)} {budding(ore)}")],
     [shows(x + 1, 2, z, b) for ore, (x, z) in still for b in
      (bud(KINDS[2], ore, "facing=east,waterlogged=false"), bud(KINDS[2], ore, "facing=east,waterlogged=true"), "minecraft:water")],
     EITHER, ticks=200, read=[200], kind="grow",
     never={"waterlogged=true": "falling water isn't held by what grows into it, and 'grown under water' shows the ones that are"})

# What stands beside it: stone, lava, another ore's bud, its own bud facing elsewhere, its own of each size, a cluster.
beside = {"stone": lambda o: "minecraft:stone", "lava": lambda o: "minecraft:lava", "torch": lambda o: "minecraft:torch",
          "low water": lambda o: "minecraft:water[level=7]", "light": lambda o: "minecraft:light",
          "turned small": lambda o: bud(KINDS[5], o, "facing=up"), "turned medium": lambda o: bud(KINDS[4], o, "facing=up"),
          "turned large": lambda o: bud(KINDS[3], o, "facing=up"),
          "small": lambda o: bud(KINDS[5], o, "facing=east,waterlogged=true"), "medium": lambda o: bud(KINDS[4], o, "facing=east"),
          "large": lambda o: bud(KINDS[3], o, "facing=east,waterlogged=true"), "cluster": lambda o: bud(KINDS[2], o, "facing=east"),
          "amethyst": lambda o: "minecraft:small_amethyst_bud[facing=east]",
          "another ore": lambda o: f"{ID}:small_{'gold' if o != 'gold' else 'iron'}_bud[facing=east]"}
for ore in ["coal", "ancient_debris", "unobtainium"]:
    row = spots(list(beside), 6)
    after = [of(k, ore) for k in BUDS] + ["minecraft:stone", "minecraft:lava", "minecraft:torch", "minecraft:water", "minecraft:light",
                                          "minecraft:small_amethyst_bud", f"{ID}:small_gold_bud"]
    case(f"what stands beside budding {ore}", [FAST] + [c for name, (x, z) in row for c in (
             f"fill {at(x - 1, 0, z - 1)} {at(x + 2, 3, z + 1)} minecraft:glass", f"setblock {at(x + 1, 1, z)} minecraft:stone",
             f"setblock {at(x + 1, 2, z)} {beside[name](ore)}", f"setblock {at(x, 2, z)} {of(KINDS[1], ore)}")],
         [shows(x + 1, 2, z, b) for _, (x, z) in row for b in after]
         + [f"block {at(x + 1, 2, z)}" for _, (x, z) in row], EITHER, ticks=200, read=[200], kind="grow")

# What holds them is taken away.
hung = spots([(kind, side) for kind in BUDS for side in SIDES], 7)
case("their block is taken away", [c for (kind, side), (x, z) in hung for c in (
         f"setblock {at(x, 4, z)} {of(KINDS[0], 'gold')}",
         f"setblock {at(*(p + q for p, q in zip((x, 4, z), SIDES[side])))} {of(kind, 'gold')}[facing={side}]")],
     [shows(*(p + q for p, q in zip((x, 4, z), SIDES[side])), of(kind, "gold")) for (kind, side), (x, z) in hung] + ["items all"],
     ["Test failed"], ticks=8, read=[1, 8],
     step=[{"at": 2, "do": [f"setblock {at(x, 4, z)} minecraft:air" for _, (x, z) in hung]}])

# Light: each bud shines in the dark, and the tinted glass lets nothing through.
# Buds and clusters of every ore, because each has a file of its own that says it. The rest gives no light.
for kind in KINDS:
    dark = spots(ORES if kind in BUDS else ["coal", "ruby", "vibranium"], 6)
    lights = [asking_block(x, 2, z, [f"light_{n}" for n in (0, 1, 3, 4)], 3) for _, (x, z) in dark]
    case(f"how brightly every {kind.replace('{}', 'ore')} shines", [c for ore, (x, z) in dark for c in (
             f"fill {at(x - 1, 0, z - 1)} {at(x + 1, 3, z + 1)} minecraft:stone", f"setblock {at(x, 2, z)} minecraft:air",
             f"setblock {at(x, 1, z)} {of(kind, ore)}")] + [c for do, _ in lights for c in do],
         [w for _, watch in lights for w in watch], [*ANSWERED.values()] if kind in BUDS else [ANSWERED[True]], ticks=20, read=[20])
lights = [asking_block(x, 3, z, ["light_0"], 3) for _, (x, z) in spots(ORES, 6)]
case("tinted glass keeps light out", [c for ore, (x, z) in spots(ORES, 6) for c in (
         f"fill {at(x - 1, 0, z - 1)} {at(x + 1, 4, z + 1)} minecraft:stone", f"setblock {at(x, 3, z)} minecraft:air",
         f"setblock {at(x, 2, z)} {of(KINDS[6], ore)}", f"setblock {at(x, 1, z)} minecraft:glowstone")]
     + [c for do, _ in lights for c in do], [w for _, watch in lights for w in watch], [ANSWERED[True]], ticks=20, read=[20])

# Pistons break budding blocks, unless the setting makes them stay.
for kind, name in [("flat", "pushed by a piston"), ("settings", "pushed by a piston, budding blocks set to stay")]:
    pushed = spots([of(k, o) for k in KINDS for o in some], 6)
    case(name, [c for b, (x, z) in pushed for c in (
             f"setblock {at(x, 0, z)} minecraft:sticky_piston[facing=east]", f"setblock {at(x + 1, 0, z)} {b}",
             f"setblock {at(x, 1, z)} minecraft:redstone_block")],
         [shows(x + a, 0, z, b) for b, (x, z) in pushed for a in (1, 2)] + ["items all"], EITHER, ticks=20, read=[8, 20], kind=kind,
         step=[{"at": 9, "do": [f"setblock {at(x, 1, z)} minecraft:air" for _, (x, z) in pushed]}])
# The settings file changed while the server runs. In the middle of a tick list, so the clock of the game says nothing about how long it takes.
lines = [(ore, 6 * n) for n, ore in enumerate(["coal", "unobtainium"])]
def pushing(z):
    return [c for ore, x in lines for c in (f"setblock {at(x, 0, z)} minecraft:sticky_piston[facing=east]", f"setblock {at(x + 1, 0, z)} {of(KINDS[1], ore)}",
                                            f"setblock {at(x, 1, z)} minecraft:redstone_block")]
case("the settings file changed while playing", pushing(0),
     [shows(x + a, 0, z, of(KINDS[1], ore)) for z in (0, 6, 12) for ore, x in lines for a in (1, 2)], EITHER, ticks=30, read=[8, 18, 30], kind="changed",
     step=[{"at": 9, "do": ["!files stays", "!wait 4", *pushing(6)]}, {"at": 19, "do": ["!files breaks", "!wait 4", *pushing(12)]}])
for kind, name, text in [("flat", "who may carry budding blocks off", [ANSWERED[True]]),
                         ("settings", "who may carry budding blocks off, set to anyone", [*ANSWERED.values()])]:
    carried = [asking_block(x, 0, z, CARRY, 2) for _, (x, z) in places]
    case(name, [f"setblock {at(x, 0, z)} {of(KINDS[1], ore)}" for ore, (x, z) in places] + [c for do, _ in carried for c in do],
         [w for _, watch in carried for w in watch], text, ticks=4, read=[4], kind=kind)

# Everything a crafting table makes, in a crafter.
crafts = {name: r for name, r in recipes.items() if "crafting" in r["type"]}
names = list(crafts)
OF_TAG = {"#c:rods/wooden": "minecraft:stick"}
for part, start in enumerate(range(0, len(names), 60), 1):
    do = []
    row = spots(names[start:start + 60], 5)
    for name, (x, z) in row:
        r = crafts[name]
        do.append(f"setblock {at(x, 0, z)} minecraft:crafter[orientation=up_north]")
        do.append(f"setblock {at(x, 1, z)} minecraft:barrel")  # catches what is made, which would fly anywhere
        if "pattern" in r:
            cells = {3 * i + j: r["key"][c] for i, line in enumerate(r["pattern"]) for j, c in enumerate(line) if c != " "}
        else:
            cells = dict(enumerate(r["ingredients"]))
        do += [f"item replace block {at(x, 0, z)} container.{slot} with {OF_TAG.get(item, item)}" for slot, item in cells.items()]
    case(f"crafted, part {part}", do,
         [f"block {at(x, 1, z)}" for _, (x, z) in row] + [f"block {at(x, 0, z)}" for _, (x, z) in row], [f"{ID}:", "minecraft:"], ticks=12, read=[12],
         step=[{"at": 2, "do": [f"setblock {at(x + 1, 0, z)} minecraft:redstone_block" for _, (x, z) in row]}])

LATE = "a furnace that cooks is no change for the game, so both forget what it cooked since the land was last saved"
MELTS = {"furnace": "smelting", "blast_furnace": "blasting"}
# Every shard in every oven: with nothing in the tags, with other mods' items in them, and with those added later.
for kind, name in [("flat", "in a {} without other mods"), ("tags", "in a {} with other mods' metals"),
                   ("late_tags", "in a {} with other mods' metals added while playing")]:
    for oven in ["furnace", "blast_furnace", "smoker"]:
        # One shard, and planks that burn out right after it: with the clock running nobody can read both games at the same
        # moment, so by then everything has to stand still. The shard goes in a tick after the oven is there: since 26.4 a
        # blast furnace says 200 ticks until it burns, for the game's own iron ore too, so there is no reading before that.
        full = [c for ore, (x, z) in spots(ORES, 6) for c in (
            f"item replace block {at(x, 0, z)} container.0 with {ID}:{ore}_shard",
            f"item replace block {at(x, 0, z)} container.1 with minecraft:oak_planks")]
        case(name.format(oven.replace("_", " ")), [f"setblock {at(x, 0, z)} minecraft:{oven}" for _, (x, z) in spots(ORES, 6)],
             [shows(x, 0, z, f"minecraft:{oven}[lit=true]") for _, (x, z) in spots(ORES, 6)]
             + [f"block {at(x, 0, z)}" for _, (x, z) in spots(ORES, 6)],
             ["Test failed", *([f"{ID}:copper_ingot_from_{MELTS[oven]}_copper_shard"] if oven in MELTS else [])], ticks=320, read=[4, 99, 101, 103, 199, 201, 203, 320], kind=kind, saves_late=LATE,
             step=[{"at": 1, "do": full}], never={"smoker[lit=true]": "a smoker only cooks food"} if oven == "smoker" else {},
             before=['!files metals', 'datapack enable "file/metals"', "reload", "!wait 4"] if kind == "late_tags" else [],
             **({"may_fail": "the first of these situations turned the pack on already"} if kind == "late_tags" else {}))

    # Whoever picks up a shard learns what it can be made into, when it can be.
    case(name.format("recipe book"), ["advancement revoke @@Anna@@ everything"], [
        f"command execute if entity @a[advancements={{geore:recipes/misc/{n}=true}}]" for n in unlocks],
         ["Test passed"] if kind != "flat" else EITHER, ticks=8, read=[1, 8], kind=kind, players=["Anna"], mode="survival",
         step=[{"at": 2, "do": [f"give @@Anna@@ {ID}:{ore}_shard" for ore in ORES]}])

# What burns.
fuel = spots([f"{ID}:{name}" for ore in ("coal", "ruby") for name in (f"{ore}_shard", f"{ore}_block", f"{ore}_spyglass")]
             + ["minecraft:coal"], 6)
for oven in ["furnace", "blast_furnace", "smoker"]:
    meat = "minecraft:raw_iron" if oven == "blast_furnace" else "minecraft:beef"
    name = oven.replace("_", " ")
    # How far each is on a running clock differs with the moment it is read, so there only what it gives is asked, below.
    case(f"burned in a {name}", [c for f, (x, z) in fuel for c in (
             f"setblock {at(x, 0, z)} minecraft:{oven}", f"item replace block {at(x, 0, z)} container.0 with {meat} 9",
             f"item replace block {at(x, 0, z)} container.1 with {f}")],
         [shows(x, 0, z, f"minecraft:{oven}[lit=true]") for _, (x, z) in fuel]
         + [f"command data get block {at(x, 0, z)} {what}" for _, (x, z) in fuel
            for what in ("lit_time_remaining", "lit_total_time", "cooking_time_spent", "Items")],
         EITHER, ticks=810, read=[2, 399, 401, 799, 801, 810],
         not_with={how: "'how long each burns' asks it there: a fire is read at another moment in each game" for how in ("parallel", "regions")}, saves_late=LATE)
    case(f"how long each burns in a {name}", [c for f, (x, z) in fuel for c in (
             f"setblock {at(x, 0, z)} minecraft:{oven}", f"item replace block {at(x, 0, z)} container.0 with {meat}",
             f"item replace block {at(x, 0, z)} container.1 with {f}")],
         [f"command data get block {at(x, 0, z)} {what}" for _, (x, z) in fuel for what in ("lit_total_time", "Items")],
         ["block data: 800\"" if oven == "furnace" else "block data: 400\""], ticks=220, read=[3, 220], saves_late=LATE)

# A player looks through a spyglass, and stops.
for ore in ["coal", "unobtainium"]:
    glass = f"{ID}:{ore}_spyglass"
    case(f"looking through a {ore} spyglass", [f"item replace entity @@Anna@@ hotbar.0 with {glass}", "!Anna hold 0", "!Anna use"],
         ["player Anna", f"command scoreboard players get @@Anna@@ used_{ore}", "command execute as @@Anna@@ if items entity @s weapon.mainhand *"],
         [f"has 1 [used_{ore}]"], ticks=12, read=[4, 12], plain=False, players=["Anna"], mode="survival",
         before=[f"scoreboard objectives add used_{ore} minecraft.used:{ID}.{ore}_spyglass"],
         step=[{"at": 6, "do": ["!Anna hold 1"]}])

# In survival, one block after another: how fast it goes, what drops and what it does to the tool. Every ore has the same numbers.
for how, tool, ticks in [("with a wooden pickaxe", "minecraft:wooden_pickaxe", 23), ("with an empty hand", "", 45),
                         ("with silk touch", "minecraft:iron_pickaxe[enchantments={\"minecraft:silk_touch\":1}]", 8)]:
    dug = [(of(kind, "iron"), 9 if "glass" in kind else 150 if not tool and kind in KINDS[:2] else ticks) for kind in KINDS]
    case(f"a player digs {how}", text=["the cracks take about"] if ticks > 20 else ['"dug"'], **digging(tool, dug))

# Put down by hand on three sides, dry and into water, and turned with a structure. Buds and clusters point away from what they sit on.
STANDING = [of(kind, "iron") for kind in KINDS if "bud" in kind.replace("budding", "") or "cluster" in kind]
assert len(STANDING) == 4, STANDING
for where, water in [("", False), (" into water", True)]:
    case(f"put down by a player on three sides{where}", text=["Test passed"], **placing(
        [*STANDING, of("{}_cluster", "ancient_debris")], lambda block, side, wet=str(water).lower(): f"{block}[facing={side},waterlogged={wet}]", water))
case("turned and mirrored with a structure", text=["Test passed"],
     **turning(ID, [(block, face) for block in STANDING for face in ("up", "down", "north", "south", "west", "east")], lambda block, face: f"{block}[facing={face}]"))

pack = {"pack.mcmeta": '{"pack":{"description":"twin","min_format":1,"max_format":9999}}',
        **{f"data/c/tags/item/{t.split(':')[1]}.json": json.dumps({"values": [named(t), "minecraft:stick"]}) for t in tags}}
def table(files, folder=""):
    return "\n".join(f"{json.dumps(folder + name)} = '{text}'" for name, text in files.items())
common = (MOD / "src/common.toml").read_text()
breaks, stays = common, common.replace("disablePistonPushForBuddingGeOre = false", "disablePistonPushForBuddingGeOre = true")
for key in ("disablePistonPushForBuddingGeOre", "disableImmovability"):
    common = common.replace(f"{key} = false", f"{key} = true")
script.write("tools/geore/twin.py", f'''mod = "{ID}"
# Without the mod its blocks can't be placed at all. The game's own amethyst plays along where it matters.
plain = false
tolerance = 0.00001

[[ignore]]
path = "block *.speed_multiplier"
why = "New in Minecraft 26.4: a furnace remembers how fast its fuel cooks"

[files.metals]
java = {{ {", ".join(f"{json.dumps('world/datapacks/metals/' + n)} = '{t}'" for n, t in pack.items())} }}
horizon = {{ {", ".join(f"{json.dumps('world/datapacks/metals/' + n)} = '{t}'" for n, t in pack.items())} }}

{"".join(f'''[files.{name}]
{chr(10).join(f"{game} = {{ {json.dumps('config/geore-common.toml')} = {json.dumps(text)} }}" for game in GAMES)}

''' for name, text in (("stays", stays), ("breaks", breaks)))}''', {
    # Dirt instead of grass: what makes the buds grow fast also ticks every grass block there is, which took Java minutes
    "grow": "[world.properties]\ngenerator-settings = " + json.dumps(json.dumps({"biome": "minecraft:plains", "layers": [
        {"block": "minecraft:bedrock", "height": 1}, {"block": "minecraft:dirt", "height": 3}]})),
    "changed": "",
    "tags": "[world.packs.metals]\n" + table(pack),
    "flat": "\n".join(f"[world.files.{game}]\n{table(asking(game), 'world/datapacks/asks/')}" for game in GAMES),
    "settings": "\n".join(f"[world.files.{game}]\n{table(asking(game), 'world/datapacks/asks/')}\n"
                          f"\"config/geore-common.toml\" = '''\n{common}'''" for game in GAMES)})
