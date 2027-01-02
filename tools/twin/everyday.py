#!/usr/bin/env python3
"""Writes the situations that every mod gets, from what the mod has: ordinary things with every block and every item of it.

    everyday.py MOD            # writes tools/twin/scripts/MOD/ordinary.toml, and says what it asks and what it leaves out

Nobody has to think of these, so nobody can forget one: a building that is turned or mirrored, water, lava, a piston, redstone, a comparator,
hoppers, what stands on it, the ground going away, an oven, and clicks in every way of playing. They play like any other script, so Java
says what is right. What a mod hasn't got is never asked, and the program says so.
The mod's blocks and items come from its own files. One that ours lacks is found by facts.py.

Blocks that are the same but for their looks are one kind. What costs next to nothing is asked about every block, and what needs a player
about two of each kind. `tools/twin/ordinary/MOD.toml` adds to a situation what a mod's script may say too, such as `on_purpose`:

    [[case]]
    name = "water on top 1"
    may_fail = "why"

    [[without]]
    blocks = ["mymod:ore"]
    questions = ["what falls out"]
    why = "chance decides how much"
"""
import argparse
import collections
import itertools
import json
import os
import re
import sys
import tomllib
from pathlib import Path

import messages
import odd_settings

sys.path.append(str(Path(__file__).resolve().parents[1]))
import broken_data  # noqa: E402

REPO = Path(__file__).resolve().parents[2]
SCRIPTS = REPO / 'tools/twin/scripts'
NOTES = REPO / 'tools/twin/ordinary'  # what is said there about one mod, see touches.NOTES
WRITTEN = {}  # {mod: (what its script was made of, whether there is one)}, for as long as this program runs
STATES = 32  # ways that one block may stand, at most. A block with more gets every word at least once
LOOKS = {'hardness', 'explosion_resistance', 'map_color', 'sounds', 'instrument', 'friction', 'speed_factor', 'jump_factor', 'requires_tool', 'state_light', 'light_emission'}
CHANCE = re.compile(r'"(min|max|n|p|chance|unenchanted_chance)"|table_bonus|random_chance|explosion_decay')
CONTROLS = ['minecraft:oak_fence', 'minecraft:chest', 'minecraft:torch']  # Minecraft's own, which show that the question works
MODES = {'in survival': ('survival', (), ()), 'with Shift': ('survival', ('!Anna sneak on',), ()), 'with a full bag': ('survival', (), ('full',)),
         'in creative': ('creative', (), ()), 'who only watches': ('spectator', (), ()), 'in adventure': ('adventure', (), ())}
RIGHT = 12  # blocks from the middle to each side
WORDS_OF_BLOCKS = set('''age attached attachment axis berries bites bottom candles charges conditional cracked crafting delay disarmed distance down drag east
    eggs enabled extended eye face facing half hanging hatch hinge honey_level in_wall instrument inverted layers leaves level lit locked mode moisture north note occupied
    open orientation part persistent pickles power powered rotation shape short signal_fire snowy south stage thickness tilt tip triggered type unstable up waterlogged west'''.split())  # not what a block keeps
TOLD = 'mod', 'channels', 'hotbar_first', 'messages', 'own_data', 'ignore', 'mask', 'tolerance'  # what a script says about the whole mod


class Mod:
    def __init__(self, folder):
        self.folder, self.id = folder, folder.name
        names = lambda what: sorted({f'{p.parents[1].name}:{p.stem}' for p in folder.glob(f'assets/*/{what}/*.json')})  # noqa: E731
        given = {f'{p.parents[2].name}:{p.stem}' for p in folder.glob('data/*/horizon/block/*.json')}
        self.looks = {f'{p.parents[1].name}:{p.stem}': p for p in folder.glob('assets/*/blockstates/*.json')}
        self.blocks = sorted(given | set(self.looks))
        self.items = names('items')

    def says(self, words):
        """Whether its code, or its settings, name any of these."""
        return any(re.search(words, file.read_text()) for file in sorted(self.folder.glob('src/**/*.rs')))

    def told(self, block):
        """What the mod's own file says about a block, or {} for one that its code makes."""
        space, _, name = block.partition(':')
        file = self.folder / 'data' / space / 'horizon/block' / f'{name}.json'
        return json.loads(file.read_text()) if file.exists() else {}

    def kind(self, block):
        """The same for two blocks that only look and feel different."""
        told = self.told(block)
        if not told:  # the mod's code makes it: those that can stand in the same ways are one kind
            return json.dumps(self.words(block))
        own = {k: v for k, v in told.get('properties', {}).items() if k not in LOOKS}
        rest = {k: v for k, v in told.items() if k not in ('properties', *LOOKS)}
        return json.dumps([own, rest], sort_keys=True)

    def some(self, things, kind):
        """Two of each kind."""
        groups = collections.defaultdict(list)
        for one in things:
            groups[kind(one)].append(one)
        return sorted({one for group in groups.values() for one in (group[0], group[-1])})

    def words(self, block):
        """{word: the values it can have}, as far as the block looks different with them, and the ones the mod adds."""
        found = collections.defaultdict(set)
        if block in self.looks:
            looks = json.loads(self.looks[block].read_text())
            for key in looks.get('variants', {}):
                for pair in filter(None, key.split(',')):
                    word, _, value = pair.partition('=')
                    found[word].add(value)

            def when(said):
                for word, value in said.items():
                    if word in ('AND', 'OR'):
                        for one in value:
                            when(one)
                    else:
                        found[word] |= set(str(value).lower().removeprefix('!').split('|'))
            for part in looks.get('multipart', []):
                when(part.get('when', {}))
        for word, said in self.told(block).get('state_properties', {}).items():
            if said.get('type') == 'boolean':
                found[word] |= {'true', 'false'}
            found[word] |= set(map(str, said.get('values', [])))
        out = {}
        for word, values in sorted(found.items()):
            if values & {'true', 'false'}:
                values = {'true', 'false'}
            out[word] = sorted(values)
        return out

    def states(self, block):
        """The block in every way it can stand, or in STATES of them in which every word is there."""
        words = self.words(block)
        if not words:
            return [block]
        every = itertools.product(*([(word, value) for value in values] for word, values in words.items()))
        count = 1
        for values in words.values():
            count *= len(values)
        if count <= STATES:
            chosen = list(every)
        else:  # each value in turn, with the others moving on at their own pace, so that they meet in many ways
            chosen = list(dict.fromkeys(tuple((word, values[(n // (1 + i % 3) + n * i) % len(values)]) for i, (word, values) in enumerate(words.items())) for n in range(STATES)))
        return [f'{block}[{",".join(f"{w}={v}" for w, v in one)}]' for one in chosen]

    def keys(self):
        """Every name under which our code keeps or reads something. What isn't one in the original does nothing there."""
        text = '\n'.join(file.read_text().partition('#[cfg(test)]')[0] for file in sorted(self.folder.glob('src/**/*.rs')) if 'test' not in file.stem)
        asked = set(re.findall(r'(?:get|remove|read|take|find|contains_key)\w*\(\s*"([A-Za-z]\w{0,30})"', text))
        own = {word for block in self.blocks for word in self.told(block).get('state_properties', {})}
        return sorted(asked - own - WORDS_OF_BLOCKS - {'id', 'x', 'y', 'z', 'components'})

    def by_chance(self, block):
        """Whether chance decides what falls out of it."""
        space, _, name = block.partition(':')
        file = self.folder / 'data' / space / 'loot_table/blocks' / f'{name}.json'
        return file.exists() and bool(CHANCE.search(file.read_text()))


def places(step, far=RIGHT, layers=(0,)):
    """Spots in a square around the middle, with so many blocks from one to the next."""
    far -= far % step
    line = range(-far, far + 1, step)
    return [(x, y, z) for y in layers for z in line for x in line]


def at(x, y, z):
    return f'~{x} ~{y} ~{z}'


def on(x, z):
    return f'on_{x + 50}_{z + 50}'


def put(block, x, y, z, how=''):
    return f'setblock {at(x, y, z)} {block}{how}'


def pieces(things, count):
    return [things[i:i + count] for i in range(0, len(things), count)]


class Script:
    """Collects the situations."""
    def __init__(self, mod, notes):
        self.mod, self.notes, self.cases, self.without = mod, notes, [], {}

    def able(self, question, things):
        out = []
        for one in things:
            why = next((w['why'] for w in self.notes.get('without', []) if one in w.get('blocks', w.get('items', ())) and question in w['questions']), None)
            if why:
                self.without[f'{question}: {one}'] = why
            else:
                out.append(one)
        return out

    def add(self, name, world, **rest):
        if rest.get('mode', 'survival') != 'survival':
            rest['not_survival'] = 'the same is played in survival too, and in every other way'
        self.cases.append({'name': name, 'world': world, **rest})

    def grid(self, question, things, spots, cell, ticks, watch, later=(), first=(), controls=CONTROLS, size=(RIGHT + 1, 5), each=lambda *_: [], **rest):
        """One situation for as many things as have room. `cell(thing, x, y, z)` gives the commands for one, `later` the same at some
        tick, and `each` what is watched of it."""
        things = self.able(question, things)
        if not things:
            return
        room = len(spots) - len(controls)
        for number, some in enumerate(pieces(things, room), 1):
            own = list(zip([*controls, *some], spots))
            steps = [{'at': tick, 'do': [c for thing, spot in own for c in make(thing, *spot)]} for tick, make in later]
            self.add(f'{question} {number}', 'blocks', ticks=ticks, read=[ticks], watch=[*(w.format(*size) for w in watch), *(w for thing, spot in own for w in each(thing, *spot))],
                     do=[*first, *(c for thing, spot in own for c in cell(thing, *spot))], step=[s for s in steps if s['do']], **rest)


WALLS = [f'fill ~-13 ~ ~-13 ~13 ~2 ~13 minecraft:glass']
LAND = 'land {0} {1}'


def about_blocks(script):
    mod, blocks = script.mod, script.mod.blocks
    sheltered = places(3)
    wide = places(4)
    in_walls = lambda drop: lambda b, x, y, z: [f'fill {at(x, 0, z)} {at(x, 2, z)} minecraft:air', put(b, x, 0, z), put(drop, x, 1, z)]  # noqa: E731
    script.grid('water on top', blocks, sheltered, in_walls('minecraft:water'), 30, [LAND, 'items all'], first=WALLS)
    script.grid('lava on top', blocks, sheltered, in_walls('minecraft:lava'), 60, [LAND, 'items all'], first=WALLS)
    script.grid('the ground goes', blocks, sheltered, lambda b, x, y, z: [put('minecraft:stone', x, 0, z), put(b, x, 1, z)], 12, [LAND, 'items all'],
                later=[(2, lambda b, x, y, z: [put('minecraft:air', x, 0, z)])])
    script.grid('a neighbour comes and goes', blocks, sheltered, lambda b, x, y, z: [put(b, x, 0, z)], 12, [LAND, 'items all'],
                later=[(2, lambda b, x, y, z: [put('minecraft:stone', x + 1, 0, z), put('minecraft:stone', x, 1, z)]), (5, lambda b, x, y, z: [put('minecraft:air', x + 1, 0, z)])])
    script.grid('redstone beside it', blocks, wide, lambda b, x, y, z: [put(b, x, 0, z), put('minecraft:redstone_wire', x - 1, 0, z)], 12, [LAND, 'items all'],
                later=[(2, lambda b, x, y, z: [put('minecraft:redstone_block', x, 0, z + 1)])])
    script.grid('redstone comes and goes', blocks, wide, lambda b, x, y, z: [put(b, x, 0, z), put('minecraft:redstone_wire', x - 1, 0, z)], 30, [LAND, 'items all'],
                later=[(2, lambda b, x, y, z: [put('minecraft:redstone_block', x, 0, z + 1)]), (6, lambda b, x, y, z: [put('minecraft:air', x, 0, z + 1)])])
    script.grid('a comparator behind it', blocks, wide, lambda b, x, y, z: [
        put(b, x, 0, z), put('minecraft:comparator[facing=west]', x + 1, 0, z), put('minecraft:redstone_wire', x + 2, 0, z), f'item replace block {at(x, 0, z)} container.0 with minecraft:stone 64'],
        12, [LAND], later=[(2, lambda b, x, y, z: [put('minecraft:stone', x + 1, 1, z)])], may_fail='not every block holds something')
    script.grid('a hopper above and below', blocks, wide, lambda b, x, y, z: [
        put('minecraft:hopper[enabled=false]', x, 0, z), put(b, x, 1, z), put('minecraft:hopper[enabled=false]', x, 2, z),
        f'item replace block {at(x, 2, z)} container.0 with minecraft:cobblestone 3'], 50, [LAND, 'items all'],
        later=[(2, lambda b, x, y, z: [put('minecraft:stone', x, 3, z), put('minecraft:air', x, 3, z)])])
    script.grid('a piston pushes it', blocks, places(5), lambda b, x, y, z: [put('minecraft:piston[facing=east]', x - 1, 0, z), put(b, x, 0, z)], 14, [LAND, 'items all'],
                later=[(3, lambda b, x, y, z: [put('minecraft:redstone_block', x - 1, 1, z)])])
    script.grid('a sticky piston pulls it', blocks, places(5), lambda b, x, y, z: [
        put('minecraft:sticky_piston[facing=east,extended=true]', x - 2, 0, z), put('minecraft:piston_head[facing=east,type=sticky]', x - 1, 0, z), put(b, x, 0, z),
        put('minecraft:redstone_block', x - 2, 1, z)], 14, [LAND, 'items all'], later=[(4, lambda b, x, y, z: [put('minecraft:air', x - 2, 1, z)])])
    script.grid('something stands on it', blocks, sheltered, lambda b, x, y, z: [
        put(b, x, 0, z), f'summon minecraft:armor_stand {at(x, 2, z)} {{Tags:["{on(x, z)}"]}}'], 30, [LAND],
        each=lambda b, x, y, z: [f'command data get entity @e[tag={on(x, z)},distance=..40,limit=1] Pos'])
    script.grid('how it stands when nobody says how', blocks, sheltered, lambda b, x, y, z: [put(b, x, 0, z, ' strict')], 2, [LAND],
                each=lambda b, x, y, z: [f'command execute if block {at(x, 0, z)} {b}[{word}={value}]' for word, values in mod.words(b).items() for value in values],
                never=[{'says': 'execute if block', 'why': 'a block stands in one way, and is asked for all of them'}])
    script.grid('what falls out', [b for b in blocks if not mod.by_chance(b)], sheltered, lambda b, x, y, z: [put(b, x, 0, z)], 4, ['items all', LAND],
                later=[(2, lambda b, x, y, z: [f'setblock {at(x, 0, z)} minecraft:air destroy'])])


ODD = {'words': '"odd"', 'less than nothing': '-1', 'too much': '2147483647', 'a part of one': '0.5d', 'an empty list': '[]', 'an empty box': '{}', 'a list of words': '["a","b"]'}


def odd_data(script):
    """Everything our code reads from a block, filled with something odd by a command. Each game may take it or not, but both the same."""
    keys, blocks = script.mod.keys(), script.mod.some(script.mod.blocks, script.mod.kind)
    if not keys:
        return
    for kind, odd in ODD.items():
        data = '{' + ','.join(f'{key}:{odd}' for key in keys) + '}'
        script.grid(f'odd data in it, {kind},', blocks, places(3), lambda b, x, y, z, data=data: [put(b, x, 0, z), f'data merge block {at(x, 0, z)} {data}'], 8, [LAND, 'items all'],
                    later=[(4, lambda b, x, y, z: [f'data get block {at(x, 0, z)}'])], controls=CONTROLS, may_fail='not every block keeps something')


def fire(script):
    """Whether a block can burn. Chance decides when, so four of each stand in fire for so long that one that burns is surely gone by then."""
    blocks = script.able('fire all around', script.mod.some(script.mod.blocks, lambda b: json.dumps(script.mod.told(b)) if script.mod.told(b) else script.mod.kind(b)))
    spots = [(x, z) for z in (-12, -4, 4) for x in range(-12, 13, 4)]
    controls = ['minecraft:oak_log', 'minecraft:stone', 'minecraft:oak_planks']

    def burn(x, z):
        return [f'execute if block {at(x + dx, dy, z + dz + n)} minecraft:air run setblock {at(x + dx, dy, z + dz + n)} minecraft:fire'
                for n in (0, 4) for dx, dy, dz in ((-1, 0, 0), (1, 0, 0), (0, 0, -1), (0, 0, 1), (0, 1, 0))]
    for number, some in enumerate(pieces(blocks, len(spots) - len(controls)), 1):
        own = list(zip([*controls, *some], spots))
        script.add(f'fire all around {number}', 'fire', before=['gamerule fire_spread_radius_around_player -1'], ticks=901, read=[901],
                   do=['fill ~-14 ~-1 ~-14 ~14 ~-1 ~14 minecraft:netherrack', *(put(b, x, 0, z + n) for b, (x, z) in own for n in (0, 4)), *(c for _, (x, z) in own for c in burn(x, z))],
                   step=[{'at': tick, 'do': [c for _, (x, z) in own for c in burn(x, z)]} for tick in range(30, 900, 30)],
                   watch=['command ' + f'execute if block {at(x, 0, z)} {b} if block {at(x, 0, z + 4)} {b}' for b, (x, z) in own], may_fail='where the fire still burns nothing is lit', by_chance='how long a fire burns')


def broken_messages(script, told):
    """What a player's game sends the server, cut off, far too long, or nonsense. Nobody may break the server with it."""
    only_told = {name for _, name, _, *way in told.get('channels', ()) if way == [1]}  # from the server to the player's game
    for channel in told.get('messages', {}):
        if channel in only_told:
            continue
        layout = told['messages'][channel] if isinstance(told['messages'][channel], str) else told['messages'][channel]['java']
        sends = [('empty', 'raw '), ('nonsense', 'raw ' + 'ff' * 12), ('far too long', 'raw ' + '7f' * 2000)] if layout else [('with something in it', 'raw ' + 'ff' * 12)]
        if layout and not isinstance(told['messages'][channel], dict):
            sends.append(('cut off', 'cut ' + messages.some(layout)))
            if 'string' in layout:  # most words are the name of something, and Minecraft throws a player out for one that can't be a name
                sends.append(('a name that can\'t be one', messages.some(layout, string='Not A Name')))
        for what, data in sends:
            script.add(f'a broken message, {what}: {channel}', 'people 1', players=['Anna', 'Bert'], where={'Anna': ['~', '~', '~'], 'Bert': ['~2', '~', '~']}, ticks=12, read=[12],  # Java throws the player out at once, ours in one of the next ticks: that's the game, not the mod
                       do=['give @@Anna@@ minecraft:diamond'], step=[{'at': 2, 'do': [f'!Anna message {channel} {data}']}], watch=['player Anna', 'player Bert', 'heard Bert'])


def usual_game(script):
    """Minecraft's own things with the mod in the game: a mod that looks at every click can spoil them."""
    def play(name, blocks, give, steps, ticks=None):
        do = [*(put(b, x, 0, z) for b, x, z in blocks), *(f'item replace entity @@Anna@@ {slot} with {item}' for slot, item in give)]
        script.add(f'the usual game: {name}', 'people 2', players=['Anna'], where={'Anna': ['~', '~', '~']}, ticks=ticks or len(steps) + 2, do=do,
                   step=[{'at': n, 'do': [one]} for n, one in enumerate(steps, 1)], watch=['items all', 'menu Anna', 'player Anna', 'heard Anna'])
    table, chest, oven = ('minecraft:crafting_table', 2, 0), ('minecraft:chest', 2, 0), ('minecraft:furnace', 2, 0)
    opens = '!Anna use_on 2 0 0'
    play('crafting with Shift', [table], [('hotbar.0', 'minecraft:oak_log 5')], [opens, '!Anna click 37', '!Anna click 1', '!Anna click 0 0 shift', '!Anna close'])
    play('crafting one by one', [table], [('hotbar.0', 'minecraft:oak_planks 9'), ('hotbar.1', 'minecraft:stick 3')],
         [opens, '!Anna click 37', *(f'!Anna click {n} 1' for n in (1, 2, 3)), '!Anna click 37', '!Anna click 38', '!Anna click 5 1', '!Anna click 8 1', '!Anna click 38', '!Anna click 0', '!Anna click 39', '!Anna close'])
    play('crafting in the own bag', [], [('hotbar.0', 'minecraft:oak_log 3')], ['!Anna click 36', '!Anna click 1', '!Anna click 0 0 shift', '!Anna close'])
    play('a chest, in and out', [chest], [('hotbar.0', 'minecraft:stone 64'), ('hotbar.1', 'minecraft:stone 30'), ('hotbar.2', 'minecraft:diamond 7')],
         [opens, '!Anna click 54 0 shift', '!Anna click 55 0 shift', '!Anna click 56 1', '!Anna click 10', '!Anna click 0 0 shift', '!Anna click 1 2 swap', '!Anna click 10 1 throw', '!Anna close'])
    play('an oven', [oven], [('hotbar.0', 'minecraft:raw_gold 2'), ('hotbar.1', 'minecraft:coal 2')],
         [opens, '!Anna click 30 0 shift', '!Anna click 31 0 shift', *(['!Anna hold 3'] * 205), '!Anna click 2 0 shift', '!Anna close'])
    play('putting on armor', [], [('hotbar.0', 'minecraft:iron_helmet'), ('hotbar.1', 'minecraft:shield'), ('hotbar.2', 'minecraft:iron_boots')],
         ['!Anna click 36 0 shift', '!Anna click 37 40 swap', '!Anna hold 2', '!Anna use', '!Anna click 5 0 shift', '!Anna close'])
    play('a hopper and a barrel', [('minecraft:barrel', 2, 0), ('minecraft:hopper', -2, 0)], [('hotbar.0', 'minecraft:stone 20')],
         [opens, '!Anna click 54 0 shift', '!Anna close', '!Anna use_on -2 0 0', '!Anna click 5 0 shift', '!Anna close'])


def turned(script):
    """All ways that a block can stand, in a building that is turned and mirrored in each way a structure block can."""
    question, mod = 'turned and mirrored', script.mod
    blocks = script.able(question, mod.blocks)
    every = mod.some(blocks, mod.kind) if len(blocks) > 300 else blocks
    states = [state for block in every for state in mod.states(block)]
    if not states:
        return
    controls = ['minecraft:oak_stairs[facing=north,half=top,shape=inner_left]', 'minecraft:lever[face=wall,facing=east]']
    spots = places(2, layers=(0, 2, 4))
    ways = {'': (-12, -12), 'clockwise_90 none': (12, -12), '180 none': (12, 12), 'counterclockwise_90 none': (-12, 12), 'none left_right': (-12, 12), 'none front_back': (12, -12),
            'clockwise_90 left_right': (12, 12), 'clockwise_90 front_back': (-12, -12)}
    for number, some in enumerate(pieces(states, len(spots) - len(controls)), 1):
        name, own = f'twin:turned_{number}', list(zip([*controls, *some], spots))
        high = max(y for _, (_, y, _) in own) + 1
        script.add(f'{question} {number}', 'blocks', ticks=46, read=[46], watch=[f'land {RIGHT + 1} {(high + 2) * len(ways)}'],
                   do=[*(put(state, x, y, z, ' strict') for state, (x, y, z) in own),
                       put(f'minecraft:structure_block[mode=save]{{name:"{name}",posX:-25,posY:0,posZ:-25,sizeX:25,sizeY:{high},sizeZ:25,mode:"SAVE",ignoreEntities:1b}}', 13, 0, 13)],
                   step=[{'at': 2, 'do': [put('minecraft:redstone_block', 13, 1, 13)]},
                         # With many regions the building was once saved only after the fourth tick, and then there was nothing to place
                         *({'at': when, 'do': [f'place template {name} {at(x, (high + 2) * n, z)} {way} 1.0 0 strict' for n, (way, (x, z)) in enumerate(ways.items()) if way]}
                           for when in (24, 44))])


def about_items(script):
    items = script.mod.items
    script.grid('in an oven as fuel', items, places(2), lambda i, x, y, z: [
        put('minecraft:furnace', x, 0, z), f'item replace block {at(x, 0, z)} container.0 with minecraft:raw_gold 2', f'item replace block {at(x, 0, z)} container.1 with {i}'], 4,
        ['land {0} 0'], controls=['minecraft:stick', 'minecraft:coal', 'minecraft:stone'])
    # The first thing in an empty composter always makes a layer, if the game takes it at all
    script.grid('in a composter', items, places(2), lambda i, x, y, z: [
        put('minecraft:composter', x, 0, z), put('minecraft:hopper', x, 1, z), f'item replace block {at(x, 1, z)} container.0 with {i}'], 12,
        ['land {0} 1'], controls=['minecraft:stick', 'minecraft:apple', 'minecraft:stone'])
    script.grid('thrown in lava', items, places(3), lambda i, x, y, z: [
        f'fill {at(x, 0, z)} {at(x, 2, z)} minecraft:air', put('minecraft:lava', x, 0, z),
        f'summon minecraft:item ~{x} ~0.3 ~{z} {{Item:{{id:"{i}",count:1}},PickupDelay:32767,Motion:[0.0d,0.0d,0.0d]}}'], 25, ['items all'],
        first=WALLS, controls=['minecraft:stick', 'minecraft:netherite_ingot'])


def clicks(script):
    """A player clicks with the right button: on two blocks of each kind, and with every kind of item, in each way of playing."""
    mod = script.mod
    around = [(x, z) for x, z in ((2, 0), (2, 2), (0, 2), (-2, 2), (-2, 0), (-2, -2), (0, -2), (2, -2), (4, 0), (0, 4), (-4, 0), (0, -4))]
    blocks = script.able('a click on it', mod.some(mod.blocks, mod.kind))
    items = script.able('a click with it', mod.some(mod.items, lambda i: mod.kind(i) if i in mod.blocks else i))
    full = ['item replace entity @@Anna@@ hotbar.0 with minecraft:air', *(f'item replace entity @@Anna@@ container.{n} with minecraft:dirt 64' for n in range(36))]
    watch = ['player Anna', 'items all', 'menu Anna', 'heard Anna', LAND.format(6, 4)]
    for turn, (how, (mode, keys, extra)) in enumerate(MODES.items()):
        place = f'people {turn % 3 + 1}'  # three servers beside each other
        for number, some in enumerate(pieces(blocks, len(around) - 1), 1):
            own, steps = list(zip(['minecraft:lever', *some], around)), []
            for n, (_, (x, z)) in enumerate(own):
                steps += [{'at': 2 * n + 1, 'do': [f'!Anna use_on {x} 0 {z}']}, {'at': 2 * n + 2, 'do': ['!Anna close']}]
            script.add(f'a click on it {how} {number}', place, mode=mode, players=['Anna'], where={'Anna': ['~', '~', '~']}, ticks=2 * len(own) + 2, watch=watch,
                       do=[*(full if extra else ()), *(put(b, x, 0, z) for b, (x, z) in own), *keys], step=steps)
        for number, some in enumerate(pieces(items, len(around) - 1), 1):
            own, steps = list(zip(['minecraft:flint_and_steel', *some], around)), []
            for n, (item, (x, z)) in enumerate(own):
                steps.append({'at': 3 * n + 1, 'do': [f'item replace entity @@Anna@@ hotbar.0 with {item}' + (' 2' if item in mod.blocks else ''), f'!Anna use_on {x} -1 {z}']})
                steps += [{'at': 3 * n + 2, 'do': ['!Anna use']}, {'at': 3 * n + 3, 'do': ['!Anna close', f'setblock {at(x, 0, z)} minecraft:air']}]
            script.add(f'a click with it {how} {number}', place, mode=mode, players=['Anna'], where={'Anna': ['~', '~', '~']}, ticks=3 * len(own) + 2, watch=watch,
                       do=[*(full if extra else ()), *keys], step=steps, may_fail='the spot is cleared whether or not something was put there')


def torn_away(script):
    """Something lies in a window of the mod, and then its player goes to another world, leaves, opens something else, or dies."""
    mod = script.mod
    blocks, items = script.able('torn away from it', mod.some(mod.blocks, mod.kind)), script.able('torn away from it', [i for i in mod.items if i not in mod.blocks])
    items = items[::max(1, len(items) // 12)]
    for thing in [*blocks, *items]:
        opens = '!Anna use_on 2 0 0' if thing in blocks else '!Anna use'
        again = [f'item replace entity @@Anna@@ hotbar.0 with {"minecraft:air" if thing in blocks else thing}', 'item replace entity @@Anna@@ hotbar.1 with minecraft:diamond 3']
        ends = [['execute in minecraft:the_nether run tp @@Anna@@ @@x+0@@ 200 @@z+0@@'], ['!Anna leave'], ['!Anna use_on -2 0 0'], ['kill @@Anna@@']]
        after = [['tp @@Anna@@ @@x+0@@ @@y+0@@ @@z+0@@'], ['!Anna join'], ['!Anna close'], ['!Anna respawn']]
        steps = [{'at': 8 * n + at, 'do': do} for n, (end, then) in enumerate(zip(ends, after)) for at, do in ((1, again), (2, [opens]), (3, ['!Anna click hotbar.1 0 shift']), (4, end), (7, then))]
        script.add(f'torn away from {thing}', 'keeps false', players=['Anna'], where={'Anna': ['~', '~', '~']}, ticks=34, read=[6, 8, 14, 16, 22, 24, 34], watch=['items all', 'player Anna', 'heard Anna'],
                   before=['gamerule keep_inventory false'], do=['spawnpoint @@Anna@@ ~ ~ ~', put(thing if thing in blocks else 'minecraft:stone', 2, 0, 0), put('minecraft:chest', -2, 0, 0)],
                   step=steps, may_fail='not every thing has a window')


def two_at_once(script):
    """Two players have the same window open, and click in it in the same tick. Who is first is chance, but nothing is lost or there twice."""
    mod, both = script.mod, lambda what: [f'!{who} {what}' for who in ('Anna', 'Bert')]  # noqa: E731
    for block in script.able('two players click at once', mod.some(mod.blocks, mod.kind)):
        rounds = [both('use_on 2 0 0'), both('click hotbar.0 0 shift'), *(both(f'click {n} 0 shift') for n in range(3)), both('click hotbar.1 1'), both('click 0 0'), both('click 0 0'), both('close'),
                  both('use_on 2 0 0'), both('click hotbar.0 0 shift'), ['setblock ~2 ~ ~ minecraft:air destroy', *both('click 0 0 shift')], both('close')]
        script.add(f'two players click at once in {block}', 'people 3', players=['Anna', 'Bert'], where={'Anna': ['~', '~', '~'], 'Bert': ['~', '~', '~2']}, ticks=len(rounds) + 3, watch=['items all'],
                   read=[10, len(rounds) + 3], do=[put(block, 2, 0, 0), *(f'item replace entity @@{who}@@ hotbar.{n} with minecraft:{what} 10' for who in ('Anna', 'Bert') for n, what in enumerate(('diamond', 'iron_ingot')))],
                   step=[{'at': n, 'do': do} for n, do in enumerate(rounds, 1)], may_fail='not every block has a window')


def used_long(script):
    """An item is held in use for two seconds, and once its player leaves in the middle of it and comes back."""
    mod = script.mod
    for number, some in enumerate(pieces(script.able('used for a while', [i for i in mod.items if i not in mod.blocks]), 6), 1):
        steps = []
        for n, item in enumerate(some):
            steps += [{'at': 70 * n + at, 'do': do} for at, do in ((1, [f'item replace entity @@Anna@@ hotbar.0 with {item} 3']), (2, ['!Anna use']), (43, ['!Anna close', '!Anna hold 1']), (44, ['!Anna hold 0']), (45, ['!Anna use']),
                                                                   (52, ['!Anna leave']), (54, ['!Anna join']), (68, ['!Anna close', 'clear @@Anna@@', 'effect clear @@Anna@@', 'item replace entity @@Anna@@ hotbar.2 with minecraft:diamond']))]
        script.add(f'used for a while {number}', 'people 2', players=['Anna'], where={'Anna': ['~', '~', '~']}, ticks=70 * len(some) + 1, read=[70 * n + at for n in range(len(some)) for at in (30, 42, 50, 66)] + [70 * len(some) + 1],
                   watch=['items all', 'player Anna', 'heard Anna'], do=['item replace entity @@Anna@@ hotbar.2 with minecraft:diamond'], step=steps, may_fail='nothing may be left to clear')


def carried(script):
    """The mod's things on a player who changes worlds, dies, and comes back."""
    items = script.mod.some(script.able('on a player', script.mod.items), lambda i: script.mod.kind(i) if i in script.mod.blocks else i)
    for number, some in enumerate(pieces(items, 30), 1):
        give = [f'item replace entity @@Anna@@ container.{n} with {i}' for n, i in enumerate(['minecraft:diamond', *some])]
        for how, keep in (('dies', 'false'), ('dies and keeps it', 'true')):
            script.add(f'who has it {how} {number}', f'keeps {keep}', players=['Anna'], where={'Anna': ['~', '~', '~']}, ticks=12, watch=['items all', 'player Anna', 'heard Anna'],
                       before=[f'gamerule keep_inventory {keep}'], do=['spawnpoint @@Anna@@ ~ ~ ~', *give], step=[{'at': 2, 'do': ['kill @@Anna@@']}, {'at': 6, 'do': ['!Anna respawn']}])
        script.add(f'who has it goes to the Nether and back {number}', 'people 1', players=['Anna'], where={'Anna': ['~', '~', '~']}, ticks=16, watch=['items all', 'player Anna', 'heard Anna'],
                   do=give, step=[{'at': 2, 'do': ['execute in minecraft:the_nether run tp @@Anna@@ @@x+0@@ 200 @@z+0@@']}, {'at': 9, 'do': ['tp @@Anna@@ @@x+0@@ @@y+0@@ @@z+0@@']}])
        script.add(f'who has it leaves and comes back {number}', 'people 1', players=['Anna'], where={'Anna': ['~', '~', '~']}, ticks=10, watch=['items all', 'player Anna'],
                   do=give, step=[{'at': 2, 'do': ['!Anna leave']}, {'at': 4, 'do': ['!Anna join']}])


# What may stand in a data file without making it wrong, and what NeoForge lets a file say about when it counts
ODD_FILES = {'says more than anybody reads': {'twin_note': 'nobody reads this', 'twin_nothing': None}, 'counts with a condition that holds': {'neoforge:conditions': [{'type': 'neoforge:mod_loaded', 'modid': '{}'}]},
             'counts with a condition that does not hold': {'neoforge:conditions': [{'type': 'neoforge:mod_loaded', 'modid': 'twin_not_there'}]}}


def odd_files(script, told):
    """One data file of each kind that the mod has, written in an odd but allowed way by a pack over the mod's own."""
    examples = {kind: broken_data.example(script.mod.id, kind, there) for kind, there in broken_data.kinds(script.mod.id).items()
                if 'worldgen' not in kind and kind != 'advancement'}  # the newer game writes an advancement otherwise, so the older one can't read ours
    whole = {kind: (space, path, said) for kind, (space, path, file) in examples.items() if isinstance(said := json.loads(file.read_text()), dict)}
    if not whole:
        return
    held, stands = ([found for kind, (space, path, _) in whole.items() if kind == f'tags/{what}' and (found := broken_data.members(script.mod.id, f'{space}:{path}', what))]
                    for what in ('item', 'block'))  # something that is in the tag
    held, stands = (held or script.mod.items or ['minecraft:stone'])[0], (stands or script.mod.blocks or ['minecraft:stone'])[-1]
    asked = [ask for kind, (space, path, said) in whole.items() for ask in broken_data.asks(kind, space, path, json.dumps(said))]
    for number, (how, more) in enumerate(ODD_FILES.items()):
        files = {}
        for kind, (space, path, said) in whole.items():
            files |= broken_data.pack(kind, space, path, json.dumps(said | more).replace('"{}"', f'"{script.mod.id}"'))
        told.setdefault('files', {})[f'odd_{number}'] = dict.fromkeys(('java', 'horizon'), {f'world/datapacks/odd_{number}/{path}': text for path, text in files.items()})
        script.add(f'a data file that {how}', 'files', alone=True, players=['Anna'], where={'Anna': ['~', '~', '~']}, ticks=9, read=[1, 5, 9], watch=[*asked, 'items all', 'player Anna'],
                   do=[f'setblock ~2 ~ ~ {stands}', 'setblock ~-3 ~ ~3 minecraft:barrel', f'item replace entity @@Anna@@ weapon.mainhand with {held} 1'],
                   step=[{'at': 3, 'do': [f'!files odd_{number}', '!reload']}, {'at': 7, 'do': [f'!gone odd_{number}', '!reload']}], may_fail='a file that does not count can\'t be asked for',
                   never=[{'says': 'command ', 'why': 'the mod\'s own script asks what is in these files. Here only their way of writing is new'}])
    told['spoils'] = [*told.get('spoils', []), *(f'{space}:{path}' for space, path, _ in whole.values())]


def odd_settings_(script):
    """The mod's settings files, changed while the game runs in the ways in which people get them wrong."""
    if not script.mod.says(r'"(?:config|serverconfig)/|-(?:common|server)\.toml'):
        return
    ways = [*odd_settings.WAYS, 'as they were']
    script.add('the settings files, as people get them wrong', 'settings', alone=True, players=['Anna'], where={'Anna': ['~', '~', '~']}, ticks=3 * len(ways) + 1, read=[1, *(3 * n + 4 for n in range(len(ways)))],
               watch=[f'settings {script.mod.id}', 'player Anna', 'heard Anna'], do=['item replace entity @@Anna@@ weapon.mainhand with minecraft:diamond'],
               step=[{'at': 3 * n + 2, 'do': [f'!settings {script.mod.id} {way}']} for n, way in enumerate(ways)])


def made(mod_id, folder=REPO / 'mods'):
    """(the script as a dict, what it leaves out and why)."""
    mod = Mod(folder / mod_id)
    file = NOTES / f'{mod_id}.toml'
    script = Script(mod, tomllib.loads(file.read_text()) if file.exists() else {})
    # What the mod and a player's game tell each other stands in its own script
    own = SCRIPTS / mod_id / 'twin.toml'
    told = {k: v for k, v in tomllib.loads(own.read_text()).items() if k in TOLD} if own.exists() else {}
    told |= {k: [*told.get(k, []), *v] if isinstance(v, list) else v for k, v in script.notes.items() if k in TOLD}
    usual_game(script)
    broken_messages(script, told)
    odd_files(script, told)
    odd_settings_(script)
    if mod.blocks:
        turned(script)
        about_blocks(script)
        odd_data(script)
        fire(script)
    if mod.items:
        about_items(script)
    if mod.blocks or mod.items:
        clicks(script)
        if mod.says(r'(?i)menu|station_|container|open_screen'):  # a mod without windows has none to be torn away from
            torn_away(script)
            two_at_once(script)
    if mod.items:
        carried(script)
        used_long(script)
    for case in script.cases:
        text = json.dumps(case)
        seen = next(c for c in ('minecraft:oak_fence', 'minecraft:oak_stairs', 'minecraft:furnace', 'minecraft:netherite_ingot', 'minecraft:lever', 'minecraft:diamond', 'Anna', 'minecraft:composter', 'Test passed') if c in text or c == 'Test passed')
        case.setdefault('expect_text', [seen if 'flint' not in text else 'minecraft:dirt' if 'minecraft:dirt' in text else 'Anna'])
        case['plain'] = False
        case['not_with'] = {how: 'the mod\'s own situations play with that' for how in ('parallel', 'reopen', *([] if far(case) else ['regions']))}
    known = {case['name']: case for case in script.cases}
    for one in script.notes.get('case', []):
        if one['name'] not in known:
            raise SystemExit(f'{file}: there is no situation called {one["name"]!r}')
        known[one['name']] |= {k: v for k, v in one.items() if k != 'name'}
    used = {case['world'] for case in script.cases}
    worlds = [{'name': 'blocks'}, {'name': 'fire'}, {'name': 'files'}, {'name': 'settings'}, *({'name': f'people {n}'} for n in (1, 2, 3)), {'name': 'keeps false'}, {'name': 'keeps true'}]
    # Each game has its own words for a message it can't read, and throws the player out. Nobody reads them: no real game sends such a message
    masks = [{'pattern': r"(?<=thrown out: )disconnect\.genericReason\((Internal Exception: io\.netty\.handler\.codec\.DecoderException|a mod's payload handler failed).*", 'why': 'a broken message, in the words of each game'}]
    told['mask'] = [*told.get('mask', []), *masks]
    # And ours writes down why it refused each of them
    told['complains'] = [{'says': r'payload \S+ failed: typed payload \S+ refused its body', 'why': 'the broken messages of this script'}]
    # With many regions once as it is and once with pauses. What the mod itself does there, its own script asks more often
    return {**told, 'port_runs': 1, 'world': [w for w in worlds if w['name'] in used], 'case': script.cases}, script.without


def far(case):
    """Whether it is also asked far from everybody else, where our game gives the ground a thread of its own. Fire goes another way each time
    the clock runs, an oven burns on while it is read, a player who dies comes back at a place by chance, and a broken message has nothing to do with the ground."""
    return case['world'] not in ('fire', 'files', 'settings', 'keeps false', 'keeps true') and not case['name'].startswith(('a broken message', 'in an oven'))


def written(value):
    """A value as TOML takes it."""
    if isinstance(value, dict):
        return '{ ' + ', '.join(f'{json.dumps(k)} = {written(v)}' for k, v in value.items()) + ' }'
    if isinstance(value, list):
        return '[' + ', '.join(map(written, value)) + ']'
    return json.dumps(value, ensure_ascii=False)


def text(mod_id, script):
    lines = [f'# Written by tools/twin/everyday.py {mod_id}. Change what it says in tools/twin/ordinary/{mod_id}.toml, never here.']
    lines += [f'{key} = {written(value)}' for key, value in script.items() if key not in ('world', 'case')]
    for kind in ('world', 'case'):
        for one in script[kind]:
            lines += ['', f'[[{kind}]]']
            for key, value in one.items():
                if isinstance(value, list) and value and len(written(value)) > 150:
                    lines += [f'{key} = [', *(f'  {written(v)},' for v in value), ']']
                else:
                    lines.append(f'{key} = {written(value)}')
    return '\n'.join(lines) + '\n'


def write(mod_id):
    """Writes the script when it isn't what the mod gives now. Several programs may do that at once. Says whether there is one."""
    if WRITTEN.get(mod_id, (None,))[0] != stamp(mod_id):
        there = write_now(mod_id, SCRIPTS / mod_id / 'ordinary.toml')
        WRITTEN[mod_id] = stamp(mod_id), there
    return WRITTEN[mod_id][1]


def stamp(mod_id):
    """What the script is made of, and the script itself, as sizes and times. The planner asks for the same script fifty times."""
    folder = REPO / 'mods' / mod_id
    files = [*folder.glob('*.*'), *folder.glob('src/**/*'), *folder.glob('assets/**/*'), *folder.glob('data/**/*'), *(SCRIPTS / mod_id).glob('*.toml'), NOTES / f'{mod_id}.toml']
    return sorted((str(path), (about := path.stat()).st_size, about.st_mtime_ns) for path in files if path.is_file())


def write_now(mod_id, file):
    script, _ = made(mod_id)
    if not script['case']:
        file.unlink(missing_ok=True)
        return False
    new = text(mod_id, script)
    if not file.exists() or file.read_text() != new:
        file.parent.mkdir(parents=True, exist_ok=True)
        part = file.with_name(f'{file.name}.{os.getpid()}')
        part.write_text(new)
        part.replace(file)
    return True


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('mod')
    args = parser.parse_args()
    script, without = made(args.mod)
    if not write(args.mod):
        print(f'{args.mod} has no blocks and no items, so there is nothing to ask')
        return 0
    print(f'{len(script["case"])} situations in tools/twin/scripts/{args.mod}/ordinary.toml, which is never saved in git: each test writes it again')
    for what, why in without.items():
        print(f'NOT ASKED  {what}: {why}')
    return 0


if __name__ == '__main__':
    sys.exit(main())
