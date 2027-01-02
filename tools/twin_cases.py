"""What the scripts share that write a mod's twin run: places on the ground, and sharing the situations out over servers."""
import json


def spots(things, step, low=-20, high=22):
    """A place for each thing, `step` apart, on ground where things move: further out they stand still."""
    row = range(low, high + 1, step)
    places = [(x, z) for z in row for x in row]
    assert len(places) >= len(things), (len(places), len(things))
    return list(zip(things, places))


def table(values):
    """A table in one line. One inside it can have any names, such as those of items."""
    return "{ " + ", ".join(f"{key} = " + (table({json.dumps(name): one for name, one in value.items()}) if isinstance(value, dict) else json.dumps(value))
                            for key, value in values.items()) + " }"


def at(x, y, z):
    return " ".join("~" + (str(v) if v else "") for v in (x, y, z))


def shows(x, y, z, block):
    return f"command execute if block {at(x, y, z)} {block}"


def digging(tool, blocks):
    """Anna, in survival, digs a few blocks one after another, each with the ticks it takes the tool in her hand: 30 times how
    hard it is over how fast the tool is, or 100 times without the right one. Bert sees the cracks, which show how fast it goes."""
    around = [(x, z) for x in (-2, 0, 2) for z in (-2, 0, 2) if x or z]
    assert len(blocks) <= len(around)
    placed = list(zip(blocks, around))
    return {"do": [f"setblock {at(x, 0, z)} {block}" for (block, _), (x, z) in placed]
            + ([f"item replace entity @@Anna@@ weapon.mainhand with {tool}"] if tool else []),
            "watch": ["heard Anna", "heard Bert", "items all"], "ticks": 40, "read": [40], "plain": False, "mode": "survival",
            "players": ["Anna", "Bert"], "where": {"Bert": ["~", "~", "~-5"]},
            "step": [{"at": 2 * n + 1, "do": [f"!Anna dig {x} 0 {z} 1 {ticks}"]} for n, ((_, ticks), (x, z)) in enumerate(placed)]}


AXES = {"x": (1, 0, 0), "y": (0, 1, 0), "z": (0, 0, 1)}
FACES = {"down": (0, -1, 0), "up": (0, 1, 0), "north": (0, 0, -1), "south": (0, 0, 1), "west": (-1, 0, 0), "east": (1, 0, 0)}
SIDES = list(FACES)
# How a structure can be put down: what its command says, and where a place in it goes to, counted from its corner
TURNS = {"clockwise_90 none": lambda x, z: (-z, x), "180 none": lambda x, z: (-x, -z), "counterclockwise_90 none": lambda x, z: (z, -x),
         "none left_right": lambda x, z: (x, -z), "none front_back": lambda x, z: (-x, z)}


def placing(blocks, state, water=False):
    """Anna, in survival, puts each block down three times by hand, on the top and on two sides of a stone, or there into water.
    `state` gives what a block looks like on a side: ("oak_log", "east") -> "oak_log[axis=x]". Eight blocks at most."""
    around = [(x, z) for x in (-3, 0, 3) for z in (-3, 0, 3) if x or z]
    assert len(blocks) <= len(around)
    do, step, watch = [], [], []
    for block, (x, z) in zip(blocks, around):
        do.append(f"setblock {at(x, 0, z)} minecraft:stone")
        for side in ("up", "west" if x < 0 else "east", "north" if z < 0 else "south"):
            there = tuple(a + b for a, b in zip((x, 0, z), FACES[side]))
            if water:
                do.append(f"setblock {at(*there)} minecraft:water")
            step.append({"at": len(step) + 2, "do": [f"item replace entity @@Anna@@ weapon.mainhand with {block} 2",
                                                     f"!Anna use_on {x} 0 {z} {SIDES.index(side)}"]})
            watch.append(shows(*there, state(block, side)))
    end = len(step) + 5
    return {"do": do, "watch": watch + ["heard Anna", "items all"], "ticks": end, "read": [end], "plain": False, "mode": "survival",
            "players": ["Anna"], "step": step}


def turning(name, states, turned):
    """A structure block saves some blocks, and a command puts them down again turned and mirrored, as a village does with its houses.
    `states` are (block, direction), where direction is an axis or a face. `turned` says what a block looks like in a direction.
    A block with a face hangs on a stone behind it."""
    places = [(2 + 3 * (n % 6), 2 + 3 * (n // 6)) for n in range(len(states))]
    wide, long = max(x for x, _ in places) + 2, max(z for _, z in places) + 2
    do, watch, ways = [], [], AXES | FACES
    for (block, way), (x, z) in zip(states, places):
        if way in FACES:
            do.append(f"setblock {at(*(a - b for a, b in zip((x, 1, z), FACES[way])))} minecraft:stone")
        do.append(f"setblock {at(x, 1, z)} {turned(block, way)}")
    do += [f'setblock ~-1 ~3 ~-1 minecraft:structure_block[mode=save]{{mode:"SAVE",name:"twin:{name}",posX:1,posY:-3,posZ:1,'
           f'sizeX:{wide},sizeY:3,sizeZ:{long}}}', "setblock ~-1 ~4 ~-1 minecraft:redstone_block"]
    step = []
    for n, (turn, moved) in enumerate(TURNS.items(), 1):
        # Each a floor higher, so they never touch each other
        step.append({"at": 2 + n, "do": [f"place template twin:{name} ~ ~{5 * n} ~ {turn}"]})
        for (block, way), (x, z) in zip(states, places):
            dx, dy, dz = ways[way]
            dx, dz = moved(dx, dz)
            new = (next(axis for axis, (a, b, c) in AXES.items() if (abs(dx), dy, abs(dz)) == (a, b, c)) if way in AXES
                   else next(face for face, where in FACES.items() if where == (dx, dy, dz)))
            to = moved(x, z)
            watch.append(shows(to[0], 5 * n + 1, to[1], turned(block, new)))
    return {"do": do, "watch": watch, "ticks": 9, "read": [9], "plain": False, "step": step,
            "not_with": {"regions": "with regions on Horizon itself puts no structure down far from the world's start, also without a mod"}}


class Script:
    def __init__(self, worlds):
        """`worlds` maps a kind of server to its name in the script and how many of them there are."""
        self.load = {kind: dict.fromkeys([kind if count == 1 else f"{kind}_{n}" for n in range(1, count + 1)], 0)
                     for kind, count in worlds.items()}
        self.cases = []

    def case(self, name, do, watch, text, ticks=1, read=None, kind="flat", **more):
        """One situation. `text` is what the answers of the original have to be one of. With `alone=False` it's played beside the others, which
        is much faster: for one that asks little, and that neither slows the others down nor changes the clock."""
        # Each command waits for a tick, so the situations are shared out over servers that run side by side.
        load = self.load[kind]
        world = min(load, key=load.get)
        steps = more.pop("step", [])
        load[world] += len(do) + sum(len(s["do"]) for s in steps) + len(watch) * (1 + len(read or range(ticks)))
        lines = ["[[case]]", f'world = "{world}"', f"name = {json.dumps(name)}", f"ticks = {ticks}", *(["alone = true"] if more.pop("alone", True) else [])]
        if read:
            lines.append(f"read = {read}")
        for key, values in [("do", do), ("watch", watch), ("expect_text", text)]:
            lines += [f"{key} = [", *(f"  {json.dumps(v)}," for v in values), "]"]
        never = more.pop("never", {})  # a part of the question: why its answer is never yes
        if never:
            lines.append("never = [" + ", ".join(table({"says": says, "why": why}) for says, why in never.items()) + "]")
        for key, value in more.items():
            tables = isinstance(value, list) and value and all(isinstance(one, dict) for one in value)
            said = f"[{', '.join(map(table, value))}]" if tables else table(value) if isinstance(value, dict) else json.dumps(value)
            lines.append(f"{key} = {said}")
        for step in steps:
            lines += ["[[case.step]]", f"at = {step['at']}", f"do = {json.dumps(step['do'])}"]
        self.cases.append("\n".join(lines))

    def write(self, writer, head, settings=None):
        """The whole script. `settings` gives what a kind of server has besides its name."""
        worlds = [f'[[world]]\nname = "{world}"\n{(settings or {}).get(kind, "")}'.rstrip()
                  for kind, names in self.load.items() for world in names]
        print(f"# Written by {writer}. Don't edit.\n{head}\n\n" + "\n\n".join(worlds + self.cases))
