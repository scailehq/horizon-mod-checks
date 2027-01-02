#!/usr/bin/env python3
"""Does a world from the old Horizon, with our mods in it, lose nothing on the newer one? For before a move to a newer Horizon.

    old_world.py --old OLD.toml --old-engine GAME --new NEW.toml --new-engine GAME --out FOLDER MOD.hmod...

OLD.toml and NEW.toml are setup files of the twin run, GAME is horizon-engine with the mods in it, once built for the old and once for the
new build. The mods are only read for the names of their blocks and items.

The old game makes a normal world with villages. Into it goes every block (one of each), every item (in barrels), every kind of
creature and thing, a player with full pockets, chests in the Nether and the End, scores, teams, a bossbar, storage, a map and more.
It saves. Then that world is opened twice, each time on a copy: by the old game again, and by the new one. In both, one block is changed in
every loaded chunk, so everything really is written anew, the player comes back, and it saves.
Everything saved is compared value by value. What the old game changes by itself by opening it (the time, say) doesn't count when
the new one changes only the same places. All else is shown, and is for a person to judge: a newer game may add a value.

What it can't see: whether a mod still works in that world. The check `update` plays that. Nor what a world of many weeks holds.
Ends with 0, with 1 when something is different, and with 2 when it couldn't be played.
"""
import argparse
import collections
import gzip
import json
import re
import shutil
import struct
import sys
import time
import tomllib
import zipfile
import zlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import players
import serverlog
from servers import HorizonServer, ServerError, end_together

FLOOR, ROW = 200, 40  # the field of all blocks: how high, and how many in a row, with one free between them
FIELDS = {'blocks': (0, 0), 'items': (0, 200), 'beings': (200, 0)}
RULES = 'spawn_mobs false', 'random_tick_speed 0', 'advance_time false', 'advance_weather false', 'fire_spread_radius_around_player 0'
NUMBERS = {1: '>b', 2: '>h', 3: '>i', 4: '>q', 5: '>f', 6: '>d'}
OPENS = {1: gzip.decompress, 2: zlib.decompress, 3: bytes}  # how a chunk is packed
CELLS = {'block_states': (4096, 4), 'biomes': (64, 1)}  # how many a section has, and the fewest bits each takes
LISTS = {7: (1, 'b'), 11: (4, 'i'), 12: (8, 'q')}


def nbt(raw):
    """What a saved value holds, as Python's own values."""
    at = 0

    def take(form):
        nonlocal at
        size = struct.calcsize(form)
        at += size
        return struct.unpack_from(form, raw, at - size)[0]

    def word():
        nonlocal at
        size = take('>H')
        at += size
        return raw[at - size:at].decode('utf-8', 'replace')

    def value(kind):
        nonlocal at
        if kind in NUMBERS:
            return take(NUMBERS[kind])
        if kind == 8:
            return word()
        if kind in LISTS:
            size, letter = LISTS[kind]
            count = take('>i')
            at += count * size
            return struct.unpack(f'>{count}{letter}', raw[at - count * size:at])
        if kind == 9:
            inner, count = take('>b'), take('>i')
            return [value(inner) for _ in range(count)]
        if kind != 10:
            raise ValueError(f'no such kind of value: {kind}')
        out = {}
        while inner := take('>b'):
            name = word()
            out[name] = value(inner)
        return out
    kind = take('>b')
    word()
    return value(kind)


def cells(section, many, least):
    """Every cell of a section as its own name, because each game may number its list in its own order."""
    names = [sys.intern(json.dumps(one, sort_keys=True)) for one in section['palette']]
    if len(names) == 1 or 'data' not in section:
        return [names[0]] * many
    bits = max(least, (len(names) - 1).bit_length())
    each, mask, out = 64 // bits, (1 << bits) - 1, []
    for long in section['data']:
        long &= (1 << 64) - 1
        out += [names[long >> n * bits & mask] for n in range(each)]
    return out[:many]


def readable(chunk):
    """A chunk with a name for everything in its lists that have no order."""
    if 'sections' in chunk:
        chunk['sections'] = {s.get('Y'): s for s in chunk['sections']}
    if 'block_entities' in chunk:
        chunk['block_entities'] = {f'{b.get("id")} at {b.get("x")} {b.get("y")} {b.get("z")}': b for b in chunk['block_entities']}
    for what in ('block_ticks', 'fluid_ticks'):
        if what in chunk:
            chunk[what] = {f'{t.get("i")} at {t.get("x")} {t.get("y")} {t.get("z")}': t for t in chunk[what]}
    if 'Entities' in chunk:
        chunk['Entities'] = {f'{e.get("id")} {e.get("UUID")}': e for e in chunk['Entities']}
    return chunk


def region(path):
    """{chunk: its bytes} of one .mca file."""
    raw, out = path.read_bytes(), {}
    for n in range(1024 if len(raw) >= 8192 else 0):
        place = int.from_bytes(raw[n * 4:n * 4 + 3], 'big') * 4096
        if place:
            size, how = struct.unpack_from('>IB', raw, place)
            if how & 128 or how not in OPENS:
                raise ValueError(f'{path.name}, chunk {n}: saved in a way this program can\'t read ({how})')
            out[f'chunk {n % 32} {n // 32}'] = OPENS[how](raw[place + 5:place + 4 + size])
    return out


def saved(world):
    """{file: {its part: a function that reads it}} of all a world has. Files of the game's own work aren't in it."""
    out = {}
    for path in sorted(world.rglob('*')):
        name = str(path.relative_to(world))
        if path.suffix == '.mca':
            out[name] = {spot: lambda raw=raw: readable(nbt(raw)) for spot, raw in region(path).items()}
        elif path.suffix == '.dat':
            raw = path.read_bytes()
            out[name] = {'': lambda raw=raw: nbt(gzip.decompress(raw) if raw[:2] == b'\x1f\x8b' else raw)}
        elif path.suffix == '.json':
            out[name] = {'': lambda path=path: json.loads(path.read_text())}
    return out


def compare(worlds):
    """What the old game changes by itself by opening the world, as a number, and [(place, before, after)] of what only the newer one
    does. One chunk at a time: whole worlds don't fit in this computer's memory."""
    made, again, newer = worlds['made'], worlds['again'], worlds['newer']
    own, left = 0, []
    for name in sorted({*made, *newer}):
        for part in sorted({*made.get(name, ()), *newer.get(name, ())}):
            one, two, three = ({name: {part: world[name][part]()}} if part in world.get(name, ()) else {} for world in (made, again, newer))
            itself = {where: after for where, _, after in differ(one, two)}
            own += len(itself)
            left += [(where, before, after) for where, before, after in differ(one, three)
                     if where not in itself or after == 'nothing' != itself[where]]  # what the old one changes too still may not vanish
    return own, left


def differ(a, b, where=()):
    """Every place where two saved things are not the same: (place, before, after)."""
    if a == b:
        return
    if where and where[-1] in CELLS and isinstance(a, dict) and isinstance(b, dict):
        yield from differ(cells(a, *CELLS[where[-1]]), cells(b, *CELLS[where[-1]]), where)
    elif isinstance(a, dict) and isinstance(b, dict):
        for key in [*a, *(k for k in b if k not in a)]:
            if key not in a or key not in b:
                yield (*where, key), a.get(key, 'nothing'), b.get(key, 'nothing')
            else:
                yield from differ(a[key], b[key], (*where, key))
    elif isinstance(a, list) and isinstance(b, list) and len(a) == len(b):
        for n, (x, y) in enumerate(zip(a, b)):
            yield from differ(x, y, (*where, n))
    elif a != b and not (a != a and b != b):
        yield where, a, b


def of_mods(packages):
    """The names of the blocks and items in the finished mods, from the pictures that each needs."""
    blocks, items = [], []
    for package in packages:
        with zipfile.ZipFile(package) as inside:
            for name in inside.namelist():
                if found := re.search(r'assets/([^/]+)/(blockstates|items)/([^/]+)\.json$', name):
                    (blocks if found[2] == 'blockstates' else items).append(f'{found[1]}:{found[3]}')
    return sorted(set(blocks)), sorted(set(items))


def registry(setup, name):
    return sorted(json.loads((Path(setup['reports']) / 'registries.json').read_text())[f'minecraft:{name}']['entries'])


def fill(server, packages, setup):
    """Puts everything in the world, and gives what went in: {kind: how many}."""
    run, count, refused = server.run, collections.Counter(), []

    asked = []

    def tried(kind, line, good):
        asked.append((kind, line, good))

    def do():
        """All of it through the door that takes many lines in one tick: one by one took 6 minutes."""
        for at in range(0, len(asked), 200):
            said = server.ask([line for _, line, _ in asked[at:at + 200]])
            for kind, line, good in asked[at:at + 200]:
                if re.search(good, said[line]):
                    count[kind] += 1
                else:
                    refused.append(f'{line[:110]}: {said[line][:110]}')
        asked.clear()
    for rule in RULES:
        run(f'gamerule {rule}')
    run('tick freeze')
    ours, our_items = of_mods(packages)
    blocks = ours + [b for b in registry(setup, 'block') if b != 'minecraft:air']
    items = our_items + [i for i in registry(setup, 'item') if i != 'minecraft:air']
    beings = [b for b in registry(setup, 'entity_type') if b not in ('minecraft:player', 'minecraft:fishing_bobber', 'minecraft:lightning_bolt')]
    for x, z in ((0, 0), (0, 200), (200, 0)):
        run(f'forceload add {x} {z} {x + 95} {z + 95}')
    for dimension in ('the_nether', 'the_end'):
        run(f'execute in minecraft:{dimension} run forceload add 0 0 31 31')
    found = re.search(r'\[(-?\d+), ~, (-?\d+)\]', run('locate structure #minecraft:village'))
    if found:
        x, z = map(int, found.groups())
        run(f'forceload add {x - 48} {z - 48} {x + 48} {z + 48}')
        count['villages'] += 1
    # Loading goes on beside the ticks, and nothing can be put in a chunk that isn't there yet
    deadline = time.time() + 120
    spots = ['minecraft:overworld run execute if loaded 90 0 90', 'minecraft:overworld run execute if loaded 90 0 290', 'minecraft:overworld run execute if loaded 290 0 90',
             'minecraft:the_nether run execute if loaded 30 0 30', 'minecraft:the_end run execute if loaded 30 0 30', *([f'minecraft:overworld run execute if loaded {x + 40} 0 {z + 40}'] if found else [])]
    run('tick unfreeze')
    while not all('passed' in run(f'execute in {spot}') for spot in spots):
        if time.time() > deadline:
            raise ServerError('the land never came')
        time.sleep(0.5)
    time.sleep(10)  # sand falls and water flows until the land is at rest
    run('tick freeze')
    for name, (x0, z0) in FIELDS.items():
        for dz in range(0, 90, 30):
            run(f'fill {x0} {FLOOR - 1} {z0 + dz} {x0 + 89} {FLOOR - 1} {z0 + dz + 29} minecraft:glass')
    x0, z0 = FIELDS['blocks']
    for n, block in enumerate(blocks):  # `strict`: a block stays where it couldn't stand
        tried('mod blocks' if n < len(ours) else 'blocks', f'setblock {x0 + n % ROW * 2} {FLOOR + n // ROW // ROW * 3} {z0 + n // ROW % ROW * 2} {block} strict', 'Changed the block')
    x0, z0 = FIELDS['items']
    barrels = {n: f'{x0 + n // 27 % ROW * 2} {FLOOR} {z0 + n // 27 // ROW * 2}' for n in range(0, len(items), 27)}
    for spot in barrels.values():
        tried('barrels', f'setblock {spot} minecraft:barrel', 'Changed')
    for dimension in ('the_nether', 'the_end'):
        tried('chests', f'execute in minecraft:{dimension} run setblock 8 100 8 minecraft:chest', 'Changed')
    do()  # the lines of one tick don't go in order
    for n, spot in barrels.items():
        for slot, item in enumerate(items[n:n + 27]):
            tried('mod items' if n + slot < len(our_items) else 'items', f'item replace block {spot} container.{slot} with {item}', 'Replaced|replaced')
    x0, z0 = FIELDS['beings']
    for n, being in enumerate(beings):
        tried('creatures and things', f'summon {being} {x0 + n % 20 * 4 + 1.5} {FLOOR} {z0 + n // 20 * 4 + 1.5} '
              '{NoAI:1b,NoGravity:1b,Invulnerable:1b,PersistenceRequired:1b,Silent:1b,Tags:["kept"],CustomName:"Kept"}', 'Summoned')
    first = our_items[:1] or ['minecraft:diamond']
    for n, item in enumerate(our_items[:: max(1, len(our_items) // 20)]):
        tried('mod items on the ground', f'summon item {x0 + n * 2 + 0.5} {FLOOR} {z0 + 70.5} {{Item:{{id:"{item}",count:3}},NoGravity:1b,Age:-32768,PickupDelay:32767}}', 'Summoned')
    for dimension in ('the_nether', 'the_end'):
        for slot, item in enumerate((our_items + items)[:27]):
            tried('items in the Nether and the End', f'execute in minecraft:{dimension} run item replace block 8 100 8 container.{slot} with {item} 5', 'eplaced')
    for line, good in (
            ('scoreboard objectives add kept dummy "Kept"', 'Created'), ('scoreboard players set Somebody kept 77', 'Set'), ('team add kept "Kept"', 'Created'),
            ('team modify kept color red', '.'), ('bossbar add twin:kept "Kept"', 'Created'), ('bossbar set twin:kept value 42', '.'),
            ('data merge storage twin:kept {a:{b:[1,2,3],c:"word"},d:1.5d}', 'Modified'), ('worldborder set 5000', '.'), ('weather rain 100000', '.'), ('time set 7777', '.'),
            ('setworldspawn 5 201 5', '.'),
            (f'setblock 60 {FLOOR} 260 minecraft:shulker_box{{Items:[{{Slot:3b,id:"minecraft:bundle",components:{{"minecraft:bundle_contents":[{{id:"{first[0]}",count:7}}]}}}}]}}', 'Changed'),
            (f'setblock 62 {FLOOR} 260 minecraft:oak_sign{{front_text:{{messages:["one","two","three","four"]}}}}', 'Changed'),
            (f'setblock 64 {FLOOR} 260 minecraft:command_block{{Command:"say kept",auto:0b}}', 'Changed')):
        tried('other things', line, good)
    do()
    return count, refused, first, our_items


def visit(server, items=None):
    """A player comes, gets full pockets the first time, and leaves so that the game saves them."""
    run, people = server.run, players.Players(server)
    people.join(0, 'Keeper', (10.5, FLOOR + 8, 210.5) if items else None, 'creative')
    name = people.name(0, 'Keeper')
    if items:
        server.ask([*(f'item replace entity {name} container.{n} with {items[n % len(items)]} {1 + n % 9}' for n in range(36)),
                    *(f'item replace entity {name} enderchest.{n} with {items[-1 - n % len(items)]}' for n in range(27)),f'experience set {name} 33 levels', f'effect give {name} minecraft:luck infinite 2', f'recipe give {name} *', f'advancement grant {name} everything',
                     f'spawnpoint {name} 9 201 9', f'tag {name} add kept', f'scoreboard players set {name} kept 5', f'team join kept {name}', f'attribute {name} minecraft:max_health base set 30'])
    time.sleep(1)
    held = run(f'data get entity {name} Inventory')
    people.leave([0])
    time.sleep(1)
    return held


def save(server):
    server.run('save-all flush')
    time.sleep(2)


def opened(folder, world, setup, touch):
    """Opens a copy of a world with this setup's game, touches every chunk that is loaded, and saves."""
    shutil.copytree(world, folder)
    server = HorizonServer(folder, setup)
    try:
        ports = server.properties()
        server.horizon('config', 'set', f'server.port={ports["server-port"]}', f'engine.path={setup["engine_path"]}', f'engine.resources={setup["resources"]}')
        text = (folder / 'server.toml').read_text()
        for key in ('rcon.port', 'rcon.password'):
            text = re.sub(rf'(?m)^"?{re.escape(key)}"? = .*$', lambda _, key=key: f'{json.dumps(key)} = {json.dumps(ports[key])}', text)
        (folder / 'server.toml').write_text(text)
        for old in ('twin-server.log', 'ended.txt'):
            (folder / old).unlink(missing_ok=True)
        shutil.rmtree(folder / 'logs', ignore_errors=True)
        server.launch()
        server.run('tick freeze')
        time.sleep(3)
        server.ask([f'execute in {dimension} run setblock {x} 250 {z} minecraft:bedrock' for dimension, x, z in touch])
        held = visit(server)
        save(server)
        return held
    finally:
        server.stop()


def forced(server):
    """The middle of every chunk that is held loaded, so all of it is written again."""
    out = []
    for dimension in ('minecraft:overworld', 'minecraft:the_nether', 'minecraft:the_end'):
        said = server.run(f'execute in {dimension} run forceload query')
        out += [(dimension, int(x) * 16 + 15, int(z) * 16 + 15) for x, z in re.findall(r'\[(-?\d+), (-?\d+)\]', said)]
    return out


def main():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ('--old', '--old-engine', '--new', '--new-engine', '--out'):
        ask.add_argument(name, type=Path, required=True)
    ask.add_argument('--threads', default='off')
    ask.add_argument('mod', type=Path, nargs='+')
    args = ask.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True)
    normal = {'threads': args.threads, 'mods': [], 'properties': {'level-type': 'minecraft:normal', 'generate-structures': 'true', 'level-seed': '2612'}}
    old, new = (tomllib.loads(file.read_text())['horizon'] | normal | {'engine_path': str(engine.resolve())}
                for file, engine in ((args.old, args.old_engine), (args.new, args.new_engine)))
    try:
        with HorizonServer(out / 'made', old) as server:
            count, refused, _, ours = fill(server, args.mod, old)
            held = {'made': visit(server, ours or ['minecraft:diamond'])}
            touch = forced(server)
            # A game that starts goes on for a few ticks. Nobody walks in them, or chance would look like a difference
            server.run('execute as @e[type=!minecraft:player] run data merge entity @s {NoAI:1b,NoGravity:1b,Motion:[0d,0d,0d]}')
            save(server)
        print(f'In the world: {dict(count)}. {len(touch)} chunks. {len(refused)} things the game refused:', *refused[:12], sep='\n  ')
        with ThreadPoolExecutor(2) as pool:
            jobs = {name: pool.submit(opened, out / name, out / 'made', setup, touch) for name, setup in (('again', old), ('newer', new))}
            held |= {name: job.result() for name, job in jobs.items()}
    except ServerError as error:
        print(f'NOT TESTED: {error}')
        return 2
    worlds = {name: saved(out / name / 'world') for name in ('made', 'again', 'newer')}
    own, left = compare(worlds)
    lines = [f'{" / ".join(map(str, where))}: {str(before)[:160]} -> {str(after)[:160]}' for where, before, after in left]
    (out / 'different.txt').write_text('\n'.join(lines) + '\n')
    told = {name: collections.Counter(t for part in serverlog.said(out / name) for line in part if (t := serverlog.trouble(line))) for name in ('again', 'newer')}
    complaints = [line for line in told['newer'] if line not in told['again']]
    print(f'{len(worlds["made"])} files compared. The old game changes {own} places by opening the world. The newer one changes {len(left)} others.')
    kinds = collections.Counter(re.sub(r'-?\d+', '#', ' / '.join(map(str, where)))[-120:] for where, *_ in left)
    print(*(f'  {many} x {kind}' for kind, many in kinds.most_common(30)), sep='\n')
    print(f'The newer game says {len(complaints)} things that the old one doesn\'t:', *(f'  {line[:250]}' for line in complaints[:30]), sep='\n')
    same = held['made'] == held['newer']
    print(f'What the player has in their pockets in the running game: {"the same" if same else "DIFFERENT"}')
    return int(bool(left or complaints or not same))


if __name__ == '__main__':
    end_together()
    sys.exit(main())
