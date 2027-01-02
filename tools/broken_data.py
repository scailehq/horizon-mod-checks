#!/usr/bin/env python3
"""Writes the situations in which a mod's data files break while they're in use: broken_data.py MOD > tools/twin/scripts/MOD/data.toml

For every kind of data file the mod brings, one file of it is spoiled while its things stand in the world, are held and lie in a
chest: it can't be read, it names something that doesn't exist, or it's gone. Each time the game reads its files again, and then
once more without the spoiled one. The same questions are asked before, meanwhile and after, in both games. With `--reopen` the
servers stop and start while it's spoiled, except for the kinds that the newer game itself can't start with.
Which kinds there are comes from the mod's folder, so nobody has to think of them. A mod without data files gets no script.
"""
import json
import sys
import tomllib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from twin_cases import Script  # noqa: E402

MODS = Path(__file__).resolve().parents[1] / 'mods'
OURS = 'horizon'  # what only Horizon reads: the original has none of these files
# Files we had to add ourselves, next to what the original has: the original can't be asked about them
ADDED = {('curios', 'tags/item/curio.json')}  # Horizon lets no mod put a file in Curios' folder, so this one points to `c:curios/curio`
UNKNOWN = 'minecraft:twin_not_there'
# The newer game reads these all together, and when one of them is spoiled it keeps every old one, tags too. Tried with its own server
TOGETHER = 'recipe', 'loot_table', 'advancement', 'context_int_provider'
NO_REOPEN = (*TOGETHER, 'lithostitched')  # its lists of buildings: the game doesn't start any more with a spoiled one either
EMPTY = {'lithostitched:supports_ruined_portal_leaves': 'the original leaves this tag empty, so no block is ever in it'}
OLD_STAY = 'Minecraft 26.4.1 itself refuses to read its files again when one of these is spoiled, and 26.1.2 leaves out just that one'
WAYS = {'can not be read': lambda text: '{ "broken": ', 'names something unknown': lambda text: unknown(json.loads(text)), 'is gone': None}

# Tags of blocks that Minecraft 26.1.2 doesn't have yet, so the original can't be asked about them
NEWER = {'minecraft:' + name for name in (
    'blocks_dolphin_jump', 'blocks_fluid_flow', 'blocks_lava_fire_spread', 'blocks_motion', 'blocks_motion_in_heightmap', 'blocks_motion_in_heightmap_no_leaves',
    'blocks_motion_no_leaves', 'causes_suffocation', 'entities_can_teleport_to', 'ice_melts_when_destroyed_above', 'washed_away_by_fluids')}
# Minecraft 26.4.1's own tags of kinds of blocks that lie in its `blocks_motion_no_leaves`. When one of them can't be read, the game leaves
# out that one too, and nearly all the others above, which hold it
MOTION = {'minecraft:' + name for name in ('doors', 'fence_gates', 'fences', 'logs', 'planks', 'pressure_plates', 'slabs', 'stairs', 'trapdoors', 'walls')}

NO_START = 'Minecraft 26.4.1 itself refuses to start with such a file, and the mod has no say in that'


def kinds(mod):
    """{kind of data: [(namespace, path below the kind, its file)]}, the tags of each registry apart."""
    out = {}
    for file in sorted((MODS / mod / 'data').glob('*/**/*.json')):
        namespace, *path = file.relative_to(MODS / mod / 'data').parts
        if path[0] == OURS or path[:3] == ['advancement', 'recipes', 'forgotten'] or (namespace, '/'.join(path)) in ADDED:  # ours: recipes that the original forgot to show
            continue
        depth = 2 if path[0] == 'tags' else 1
        if path[1:2] == ['worldgen'] or path[0] == 'worldgen':
            depth += 1  # registries that are read only when the world is made
        out.setdefault('/'.join(path[:depth]), []).append((namespace, '/'.join(path[depth:]).removesuffix('.json'), file))
    return out


def unknown(said):
    """The same file with one name in it that nothing has."""
    def swap(node):
        if isinstance(node, dict):
            for key in ('result', 'item', 'name', 'id', 'values', 'rewards', *node):
                if key in node:
                    if key == 'values' and isinstance(node[key], list):
                        node[key] = [*node[key], UNKNOWN]
                        return True
                    if key in ('item', 'name', 'id') and isinstance(node[key], str):
                        node[key] = UNKNOWN
                        return True
                    if key == 'recipes' and isinstance(node[key], list) and node[key]:
                        node[key] = [UNKNOWN]
                        return True
                    if swap(node[key]):
                        return True
        return isinstance(node, list) and any(map(swap, node))
    swap(said)
    return json.dumps(said)


def pack(kind, namespace, path, text):
    """The files of a pack that lies over the mod's own. A file goes away with a filter, as the game itself offers it."""
    about = {'pack': {'description': 'twin', 'min_format': 1, 'max_format': 9999}}
    if text is None:
        about['filter'] = {'block': [{'namespace': f'^{namespace}$', 'path': f'^{kind}/{path}\\.json$'}]}
        return {'pack.mcmeta': json.dumps(about)}
    return {'pack.mcmeta': json.dumps(about), f'data/{namespace}/{kind}/{path}.json': text}


def asks(kind, namespace, path, text):
    """What can be asked about one file of this kind. The game does it again each time, and its answer counts, also that it doesn't know the file."""
    name = f'{namespace}:{path}'
    if kind == 'recipe':
        return [f'command recipe take @@Anna@@ {name}', f'command recipe give @@Anna@@ {name}']
    if kind == 'advancement':
        return [f'command advancement grant @@Anna@@ only {name}', f'command execute if entity @a[name=@@Anna@@,advancements={{{name}=true}}]',
                f'command advancement revoke @@Anna@@ only {name}']
    if kind == 'loot_table' and path.startswith('blocks/') and '"block_entity"' in text:  # the newer game only gives it for the block itself
        return ['command loot replace block ~-3 ~ ~3 container.0 9 mine ~2 ~ ~ minecraft:stone']
    if kind == 'loot_table':
        return [f'command loot replace block ~-3 ~ ~3 container.0 9 loot {name}']  # by chance, so only its answer counts, not what it gives
    if kind == 'tags/block':
        return [f'command execute if block ~2 ~ ~ #{name}']
    if kind == 'tags/item':
        return [f'command execute if items entity @@Anna@@ weapon.mainhand #{name}', f'command execute if items block ~3 ~ ~3 container.* #{name}']
    if kind == 'tags/entity_type':
        return [f'command execute if entity @e[type=#{name},distance=..20]']
    return []


# Mods whose block shows its saved data here, and where the owner said yes to another place in it. What is in it is still compared, as `items all`
SAVED = {'rangedpumps': {'names': ()}, 'framedblocks': {'names': ()}, 'transmog': {'names': ()}, 'charginggadgets': {'why': 'PORT.md B30: the slots are saved as Items, as for every mod\'s block, and not as inv', 'names': ('inv', 'Items')}}
# In Java any item shows every recipe of Macaw's Fences (B12 there), so the player holds one that shows this file's in both games
GIVEN = {'mcwfences'}
# Its item doesn't stack, so the game refuses to give 3 or 5 of it
SINGLE = {'modonomicon'}
# Kinds of a mod's own files that the original checks while it reads them all: one that is broken, and the whole reload fails, as with TOGETHER.
# Tried in Java: `Failed to load datapacks, can't proceed with server load` at a start
CHECKED = {'modonomicon': 'the original refuses to start with such a file, and ours too: both say which name is unknown',
           'framedblocks': 'what can lie on a frame is read when the world opens: both games refuse to start with such a file. Without the file only the original refuses, tried by hand'}
EMPTY_PARTS = {'path': 'block *.components', 'why': 'Minecraft 26.1.2 shows an empty list of parts for every block with data, also a barrel\'s. 26.4.1 leaves an empty one out'}


def left_out(mod):
    """What a script of this mod may not compare in a block's saved data."""
    if not (there := SAVED.get(mod)):
        return []
    return [EMPTY_PARTS, *({'path': f'block ~2 ~ ~.{name}', 'why': there['why']} for name in there['names'])]


def of_the_mod(mod, folder):
    """The names of a few of its own blocks or items."""
    return sorted(f'{mod}:{p.stem}' for p in (MODS / mod / f'data/{mod}/{OURS}/{folder}').glob('*.json'))


def members(mod, tag, folder, seen=()):
    """The first of the mod's own things in a tag, also through its other tags."""
    file = MODS / mod / f'data/{tag.replace(":", f"/tags/{folder}/", 1)}.json'
    if tag in seen or not file.exists():
        return None
    for one in json.loads(file.read_text()).get('values', []):
        name = one if isinstance(one, str) else one['id']
        if found := members(mod, name[1:], folder, (*seen, tag)) if name.startswith('#') else name:
            return found
    return None


def around(mod, tags):
    """The mod's tags that have one of these in them, also through others: the game leaves those out too."""
    for folder in {tag.partition(' ')[0] for tag in tags}:
        size = -1
        while size < len(tags):
            size = len(tags)
            for namespace, path, file in kinds(mod).get(f'tags/{folder}', ()):
                values = json.loads(file.read_text()).get('values', [])
                if {f'{folder} {name[1:]}' for name in (one if isinstance(one, str) else one['id'] for one in values) if name[0] == '#'} & tags:
                    tags = tags | {f'{folder} {namespace}:{path}'}
    return {tag.partition(' ')[2] for tag in tags}


def example(mod, kind, there):
    """The file of a kind to spoil: the middle one, and of the tags one that has something in it."""
    full = [one for one in there if not kind.startswith('tags/') or members(mod, f'{one[0]}:{one[1]}', kind.partition('/')[2])] or there
    picked = full[len(full) // 2]
    if kind == 'tags/block' and ':'.join(picked[:2]) in NEWER:
        older = [one for one in there if ':'.join(one[:2]) not in NEWER]
        return example(mod, kind, older) if older else picked
    return picked


def main(mod):
    found = {kind: example(mod, kind, there) for kind, there in kinds(mod).items() if 'worldgen' not in kind}
    if not found:
        return
    blocks, items = of_the_mod(mod, 'block'), of_the_mod(mod, 'item')
    script, files = Script({'broken': 1}), {}
    for kind, (namespace, path, file) in found.items():
        name = f'{namespace}:{path}'
        held = kind == 'tags/item' and members(mod, name, 'item') or (items or blocks or ['minecraft:stone'])[0]
        stand = kind == 'tags/block' and members(mod, name, 'block') or (blocks or ['minecraft:stone'])[-1]
        if kind == 'advancement' and mod in GIVEN:
            held = json.loads(file.read_text())['criteria'].popitem()[1]['conditions']['items'][0]['items'][0]
        five, three = (1, 1) if held.partition(':')[0] in SINGLE else (5, 3)
        for way, spoil in WAYS.items():
            label = f'spoiled_{len(files)}'
            files[label] = pack(kind, namespace, path, spoil(file.read_text()) if spoil else None)
            more = {'keeps_old': OLD_STAY} if kind in TOGETHER else {}
            if kind == 'tags/entity_type':
                more['never'] = {f'#{name}': 'nothing of it stands there'}
            if kind == 'tags/block' and name in EMPTY:
                more['never'] = {f'#{name}': EMPTY[name]}
            asked = asks(kind, namespace, path, file.read_text())
            if spoil is None and any(' mine ' in ask for ask in asked):
                more['ignore'] = [{'path': 'command loot replace*', 'why': 'without its file, Horizon says that the block has none, and Java that it gave nothing'}]
            script.case(f'{kind}: a file {way}', [
                f'setblock ~2 ~ ~ {stand}', 'setblock ~3 ~ ~3 minecraft:chest', 'setblock ~-3 ~ ~3 minecraft:barrel',
                f'item replace block ~3 ~ ~3 container.0 with {held} {five}', f'item replace entity @@Anna@@ weapon.mainhand with {held} {three}'],
                [*asked, f'command execute if block ~2 ~ ~ {stand}', 'block ~2 ~ ~', 'block ~3 ~ ~3', 'items all'],
                ['Test passed'], ticks=9, read=[1, 5, 9], kind='broken', players=['Anna'], mode='survival', plain=False,
                may_fail='a file that is spoiled or gone can\'t be asked for',
                not_with=dict.fromkeys(('parallel', 'regions'), 'the files are read again in one moment, for the whole server')
                | ({'reopen': CHECKED.get(kind, NO_START)} if kind in NO_REOPEN or kind in CHECKED else {}),
                step=[{'at': 3, 'do': [f'!files {label}', '!reload']}, {'at': 7, 'do': [f'!gone {label}', '!reload']}], **more)
    names = {f'{namespace}:{path}' for namespace, path, _ in found.values()} | {f'data/{namespace}/{kind}/{path}.json' for kind, (namespace, path, _) in found.items()}
    names |= around(mod, {f'{kind[5:]} {namespace}:{path}' for kind, (namespace, path, _) in found.items() if kind.startswith('tags/')})
    if any(kind == 'tags/block' and f'{namespace}:{path}' in MOTION for kind, (namespace, path, _) in found.items()):
        names |= NEWER - {'minecraft:washed_away_by_fluids'}
    names |= {f'{namespace}:{path.partition("/")[2]}' for kind, (namespace, path, _) in found.items() if kind in CHECKED}  # its folder says which kind of the kind
    names |= {'Failed to execute reload'} if set(found) & {*TOGETHER, *CHECKED} else set()
    head = ['# A data file of the mod breaks while its things are in use, and is mended again.', f'spoils = {json.dumps(sorted(names | {UNKNOWN}))}']
    if (first := MODS.parent / 'tools/twin/scripts' / mod / 'twin.toml').exists() and (channels := tomllib.loads(first.read_text()).get('channels')):
        head.append(f'channels = {json.dumps(channels)}')
    head += [f'[[ignore]]\npath = {json.dumps(one["path"])}\nwhy = {json.dumps(one["why"], ensure_ascii=False)}' for one in left_out(mod)]
    for label, made in files.items():
        for engine in ('java', 'horizon'):
            head += [f'[files.{label}.{engine}]', *(f'{json.dumps(f"world/datapacks/{label}/{path}")} = {json.dumps(text)}' for path, text in made.items())]
    script.write('tools/broken_data.py', '\n'.join(head))


if __name__ == '__main__':
    main(sys.argv[1])
