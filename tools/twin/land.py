"""Every block around a situation with all its words, as the game saves it: `land 12 30` is 12 blocks to each side and 30 up. No command
says what a block's words are, so this reads the saved world. It is read once, at the situation's end."""
import functools
import json
import re
from pathlib import Path

import old_world
from until import NotDone, until

MARK = 318  # so high that no situation reaches it
SKIPPED = 'minecraft:air', 'minecraft:cave_air', 'minecraft:void_air', 'minecraft:barrier'  # a barrier is the test's own
OWN_PLACE = 'x', 'y', 'z', 'keepPacked'
NEWER = {'speed_multiplier': 1.0}  # what the newer game writes for its own ovens, and the older one doesn't know
USUAL = {}


def bare(value):
    """Saved data without the wrapping that the newer game puts around a part of a list whose parts are of several kinds."""
    if isinstance(value, dict):
        return bare(value['']) if set(value) == {''} else {k: bare(v) for k, v in value.items()}
    return [bare(v) for v in value] if isinstance(value, (list, tuple)) else value


@functools.cache
def word(cell):
    """`mymod:lamp[lit=true]` from a saved block. The two versions write it in other words."""
    one = bare(json.loads(cell))
    if isinstance(one, str):
        return one
    words = one.get('Properties') or one.get('properties') or {}
    return (one.get('Name') or one.get('id')) + (f'[{",".join(f"{k}={v}" for k, v in sorted(words.items()))}]' if words else '')


def thin(value):
    """What a block keeps, without all that is empty or nought: one game writes that down and the other leaves it away. In a list the places stay."""
    if isinstance(value, dict):
        return {k: left for k, v in value.items() if (left := thin(v)) not in (None, {}, [])}
    if isinstance(value, list):
        left = [thin(one) for one in value]
        return left if any(one not in (None, {}, []) for one in left) else []
    return None if not value else value


def usual(server, names, near):
    """{block: how it stands when nobody says how}. The newer game leaves all words away then, the older one writes them, so here they go away too.
    The game's own are in its report. A mod's are put down high above `near`, a chunk, and read from there. facts.py compares which way is the usual."""
    known = USUAL.setdefault(id(server), {})
    if not known:
        for name, said in json.loads((Path(server.setup['reports']) / 'blocks.json').read_text()).items():
            words = next(state.get('properties', {}) for state in said['states'] if state.get('default'))
            known[name] = f'{name}[{",".join(f"{k}={v}" for k, v in sorted(words.items()))}]'
    left = sorted(set(names) - set(known))
    for some in (left[i:i + 256] for i in range(0, len(left), 256)):
        spots = {name: (near[0] * 16 + n % 16, MARK - 4, near[1] * 16 + n // 16) for n, name in enumerate(some)}
        for name, spot in spots.items():
            server.run(f'setblock {" ".join(map(str, spot))} {name} strict')
        chunk = saved(server, [near])[near]
        for name, spot in spots.items():
            known[name] = word(block(chunk, *spot))
            server.run(f'setblock {" ".join(map(str, spot))} minecraft:air strict')
    return known


def chunks(x, z, far):
    return [(cx, cz) for cx in range((x - far) >> 4, ((x + far) >> 4) + 1) for cz in range((z - far) >> 4, ((z + far) >> 4) + 1)]


def files(server):
    """Where the overworld's land is saved: the newer game moved it."""
    return next(folder for folder in (server.folder / 'world/dimensions/minecraft/overworld/region', server.folder / 'world/region') if folder.exists())


def saved(server, wanted):
    """{chunk: its saved blocks} as they are now. Each chunk gets a mark that wasn't there before, and it counts when the file shows that."""
    was = [server.run(f'execute if block {cx * 16} {MARK} {cz * 16} minecraft:barrier') for cx, cz in wanted]
    marks = {chunk: 'minecraft:structure_void' if 'passed' in one.lower() else 'minecraft:barrier' for chunk, one in zip(wanted, was)}
    for (cx, cz), mark in marks.items():
        server.run(f'setblock {cx * 16} {MARK} {cz * 16} {mark}')
    out, asked = {}, []

    def look():
        if not asked or len(asked) % 20 == 0:
            server.run('save-all flush')
        asked.append(1)
        left = [chunk for chunk in wanted if chunk not in out]
        for name in {f'r.{cx >> 5}.{cz >> 5}.mca' for cx, cz in left}:
            try:
                there = old_world.region(files(server) / name)
            except (OSError, ValueError, StopIteration):
                continue
            for cx, cz in left:
                key = f'chunk {cx & 31} {cz & 31}'
                if key in there and f'r.{cx >> 5}.{cz >> 5}.mca' == name:
                    chunk = old_world.nbt(there[key])
                    if word(block(chunk, 0, MARK, 0)).partition('[')[0] == marks[cx, cz]:
                        out[cx, cz] = chunk
        return len(out) == len(wanted)
    try:
        until(look, 'the land was saved', 15)
    except NotDone as error:
        raise NotDone(f'{error}: {sorted(set(wanted) - set(out))[:6]} of {len(wanted)} chunks') from error
    return out


def section(chunk, y):
    """The cells of 16 by 16 by 16 blocks, worked out once."""
    made = chunk.setdefault('cells', {})
    if y not in made:
        made[y] = next((old_world.cells(s['block_states'], *old_world.CELLS['block_states']) for s in chunk['sections'] if s.get('Y') == y and 'block_states' in s), None)
    return made[y]


def block(chunk, x, y, z):
    cells = section(chunk, y >> 4)
    return cells[(y & 15) * 256 + (z & 15) * 16 + (x & 15)] if cells else '"minecraft:air"'


def read(server, spots):
    """{spot: {place: block}} for spots as (x, y, z, how far to each side, how far up)."""
    chunks_of = {spot: chunks(spot[0], spot[2], spot[3]) for spot in spots}
    land, out = saved(server, sorted({c for some in chunks_of.values() for c in some})), {}
    for x, y, z, far, up in spots:
        found = out[x, y, z, far, up] = {}
        for bx in range(x - far, x + far + 1):
            for bz in range(z - far, z + far + 1):
                chunk = land[bx >> 4, bz >> 4]
                for by in range(y, y + up + 1):
                    cell = block(chunk, bx, by, bz)
                    if (name := word(cell)).partition('[')[0] not in SKIPPED:
                        found[f'~{bx - x} ~{by - y} ~{bz - z}'] = name
        for cx, cz in chunks_of[x, y, z, far, up]:
            for one in land[cx, cz].get('block_entities', []):
                dx, dy, dz = one['x'] - x, one['y'] - y, one['z'] - z
                if max(abs(dx), abs(dz)) <= far and 0 <= dy <= up:
                    said = thin({k: bare(v) for k, v in one.items() if k not in OWN_PLACE and NEWER.get(k) != v})
                    if said != {'id': 'minecraft:comparator'}:  # the newer game doesn't save one that says nothing
                        found[f'~{dx} ~{dy} ~{dz} keeps'] = said
    if server.engine == 'Java':
        names = {name.partition('[')[0] for found in out.values() for name in found.values() if isinstance(name, str) and '[' in name}
        known = usual(server, names, min(land)) if names else {}
        for found in out.values():
            found |= {place: name.partition('[')[0] for place, name in found.items() if isinstance(name, str) and known.get(name.partition('[')[0]) == name}
    return out


def size(rest):
    """(how far, how high) of `land 12 30`."""
    if not re.fullmatch(r'\d+ \d+', rest) or not 0 < int(rest.split()[0]) <= 15:
        raise ValueError(f'land takes how far to each side, 15 at most, and how far up: {rest!r}')
    return tuple(map(int, rest.split()))
