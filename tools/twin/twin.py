#!/usr/bin/env python3
"""The twin run: the Java original and our port play one script, one tick at a time.

    twin.py run SCRIPT.toml --setup SETUP.toml --out FOLDER [--only NAME] [--java-runs 2]

    twin.py breaks SCRIPT.toml BREAKS.toml --setup SETUP.toml --reference FOLDER --out FOLDER

Every script is played by: Java with the mod (twice or more), Java without it, Horizon with the
port, and Horizon without it. README.md says what each run is for and how to read the answer.
"""
import argparse
import contextlib
import hashlib
import itertools
import json
import threading
import re
import shutil
import sys
import time
import tomllib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import breaks
import apart
import compare
import cut
import land
import messages
import odd_settings
import players
import recorded
import room
import servers
import snbt
from serverlog import crashes, new_complaints, ways_of_ending
from rcon import RconError
from servers import BLOCK, DONE, ENTITY, THREADS, HorizonServer, JavaServer, ServerError, end_together

FIRE = {'lit_time_remaining': 400, 'cooking_time_spent': 200}  # what goes on in an oven while nobody counts the ticks, and by how many it may be off
SPACING = 64  # blocks between two cases, so they never touch
FAR = 2048  # and with the clock running, so that Horizon gives each case's ground a thread of its own
JOIN, SPLIT = 320, 520  # how far apart two players' regions are sure to join, and to split
BESIDE = 112  # further than anything a case does, and most of its ground is loaded anyway
FLIGHT = 5  # blocks a move; the games send back a player who gets further than 10 in one tick
PORT_RUNS = 3  # how often a port plays everything with the clock running. `breaks` tells whether that is enough
PLAYS = PORT_RUNS  # how often every situation that can notice a mistake with several threads plays it: as often as the check plays the pauses
LASTS = 160  # ticks a script is stretched to at least, so that regions join and split twice under it
PATIENCE = 60  # seconds a world waits for that on a slow computer, where new land keeps the regions from it
REOPEN = 'reopen'  # the way of playing in which the world is saved and reopened halfway through every case
WAKING = 100  # ticks from saving a world to going on with the script, however long the reopened world ran by itself
AFTER = 45  # ticks a reopened world gets after its last case: things at rest only look around every 40
SETTLED = 1.5  # seconds a running world gets once nobody flies any more, before it is read
FLOOR = -61  # the top of a flat world's grass; things stand at y = -60
CANARY = 'twin_canary'
LONG = 100  # ticks: in such a wait one region can fall far behind the others
CLOCK = 'area_effect_cloud'  # says how many ticks it had
SCORES = 'twindone'  # the scoreboard that says which lists of commands got to their end, with regions on
DIMENSIONS = 'minecraft:overworld', 'minecraft:the_nether', 'minecraft:the_end'
# What the land of the other dimensions drops by itself now and then, such as vines without a hold
FROM_THE_LAND = {f'minecraft:{name}' for name in (
    'twisting_vines', 'weeping_vines', 'crimson_fungus', 'warped_fungus', 'crimson_roots', 'warped_roots', 'nether_sprouts',
    'red_mushroom', 'brown_mushroom', 'chorus_fruit', 'chorus_flower')}
# What animals leave that came with new land, and may die far from anybody. A situation that names the thing or the animal keeps it
FROM_ANIMALS = {f'minecraft:{thing}': animals for thing, animals in {
    'porkchop': ('pig', 'hoglin'), 'beef': ('cow', 'mooshroom'), 'mutton': ('sheep',), 'white_wool': ('sheep',), 'chicken': ('chicken',), 'feather': ('chicken',),
    'egg': ('chicken',), 'leather': ('cow', 'mooshroom', 'horse', 'donkey', 'llama', 'hoglin'), 'rabbit': ('rabbit',), 'rabbit_hide': ('rabbit',)}.items()}
LATE_STEP = 20  # ticks that a step of ours may come later than Java's before Java shows in the second look what it does then
LATER = 5000  # ticks at most that Java goes on after its reading, in a second look. Things on the ground are gone after 6000
JAVA_MORE = 4  # further plays of the original for a situation where chance decides, to know more of what chance can do
# How far apart two games may be with the clock running, where Java too is a bit different each time
CLOSE = {'x': 6, 'y': 2, 'z': 6, 'age': 1200, 'pickup delay': 1200}
FOREVER = {'Age': -32768, 'PickupDelay': 32767}
ALONE = 'reload', 'stop', 'tick ', '!', 'op ', 'deop ', 'kick ', 'ban', 'pardon', 'whitelist ', 'save-'  # these can't be in a list that the game does at once
ONLY_ASKS = 'data get ', 'execute if ', 'execute unless ', 'scoreboard players get ', 'time query '
REFUSED = 'Unknown or incomplete', 'Incorrect argument', 'Expected ', '<--[HERE]', 'not loaded'
WATCHES = ('entities', 'block', 'command', 'player', 'menu', 'numbers', 'heard', 'chat', 'above', 'items', 'land', 'settings')


class ScriptError(ValueError):
    pass


def load_script(path):
    script = tomllib.loads(Path(path).read_text())
    worlds = {w['name']: w for w in script.get('world', [])}
    for name, world in worlds.items():
        if 'stops_because' in world:
            why = world['stops_because']
            if set(why) not in ({'java', 'ours', 'why'}, {'java', 'row', 'why'}) or not all(str(text).strip() for text in why.values()):
                raise ScriptError(f'{name}: stops_because takes what the log of java says, why, and either what the log of ours says or the row of PORT.md that lets ours go on')
    own = script.get('own_data', ['x', 'x'])
    if not (isinstance(own, list) and len(own) == 2 and all(isinstance(one, str) and one for one in own)):
        raise ScriptError('own_data takes the name of the data that the mod adds to items, and what the item in it is called there')
    names = set()
    for case in script.get('case', []):
        if case['name'] in names:
            raise ScriptError(f'two cases are called {case["name"]!r}')
        names.add(case['name'])
        if case.get('world') not in worlds:
            raise ScriptError(f'{case["name"]}: no world called {case.get("world")!r}')
        for grid in case.get('grid', []):
            # one command at every point of a box, such as all of a village
            case.setdefault('watch', []).extend(
                'command ' + grid['command'].format(x=x, y=y, z=z)
                for x, y, z in itertools.product(grid['x'], grid['y'], grid['z']))
        if not case.get('watch'):
            raise ScriptError(f'{case["name"]}: nothing to watch')
        if 'expect' not in case and not case.get('expect_text'):
            raise ScriptError(f'{case["name"]}: say what the original should do (expect)')
        for watch in case['watch']:
            if watch.partition(' ')[0] not in WATCHES or ' ' not in watch:
                raise ScriptError(f'{case["name"]}: cannot watch {watch!r}')
            if watch.startswith('land '):
                try:
                    land.size(watch.removeprefix('land '))
                except ValueError as error:
                    raise ScriptError(f'{case["name"]}: {error}') from error
        if case['ticks'] not in case.get('read', [case['ticks']]):
            raise ScriptError(f'{case["name"]}: the last tick has to be read')
        if len({step['at'] for step in case.get('step', [])}) != len(case.get('step', [])):
            raise ScriptError(f'{case["name"]}: two steps at the same tick, so one would be lost')
        for step in case.get('step', []):
            if not 0 < step['at'] < case['ticks']:
                raise ScriptError(f'{case["name"]}: a step is outside the case\'s ticks')
        if case.get('ticks', 0) < 1:
            raise ScriptError(f'{case["name"]}: ticks must be 1 or more')
        if set(case.get('not_with', {})) - {'parallel', 'regions', REOPEN}:
            raise ScriptError(f'{case["name"]}: not_with takes parallel, regions or reopen')
        if not isinstance(case.get('cannot_tell', 'x'), str) or not case.get('cannot_tell', 'x'):
            raise ScriptError(f'{case["name"]}: cannot_tell takes a reason')
        for key in ('may_fail', 'by_chance', 'nothing_left', 'can_not_read', 'saves_late', 'keeps_old'):
            if not isinstance(case.get(key, 'x'), str) or not case.get(key, 'x').strip():
                raise ScriptError(f'{case["name"]}: {key} takes a reason')
        if 'stop_loses' in case and (set(case['stop_loses']) != {'items', 'why'} or not case['stop_loses']['items'] or not case['stop_loses']['why'].strip()):
            raise ScriptError(f'{case["name"]}: stop_loses takes the items that there are in all, and why')
        if any(set(one) != {'says', 'why'} or not one['says'].strip() or not one['why'].strip() for one in case.get('never', [])):
            raise ScriptError(f'{case["name"]}: never takes a part of the question and why the answer is never yes')
        if 'order_may_differ' in case and set(case['order_may_differ']) != {'row', 'why'}:
            raise ScriptError(f'{case["name"]}: order_may_differ takes the row of PORT.md it is in, and why')
        for one in case.get('on_purpose', []):
            if set(one) != {'watch', 'port', 'row', 'why'} or one['watch'] not in case['watch']:
                raise ScriptError(f'{case["name"]}: on_purpose takes one of its own watches, what the port gives, the row of PORT.md it is in, and why')
        case.setdefault('plain', script.get('plain', True))
        case['spoils'] = script.get('spoils', [])
        if why := worlds[case['world']].get('stops_because'):
            case['stops_because'] = why
            case['not_with'] = {REOPEN: cut.NEVER_OPENS, **case.get('not_with', {})}
        try:
            messages.check(script.get('messages', {}))
            players.check(case, script.get('messages'))
        except ValueError as error:
            raise ScriptError(f'{case["name"]}: {error}') from error
    if not names:
        raise ScriptError('no cases')
    # Every case keeps its own ground, also when only some are played: what a command finds can depend on it, such as
    # whether another region holds the world's middle. The first case of a world stands in the middle.
    taken = {}
    for case in sorted(script['case'], key=lambda c: bool(c.get('alone'))):
        case['slot'] = taken[case['world']] = taken.get(case['world'], -1) + 1
    script['worlds'] = worlds
    return script


def label_uuid(slot, number):
    return f'[I;{0x7717},{slot},0,{number}]'


def masked(value, patterns):
    """Text without what `patterns` match, such as the time of day, however deep it is. One can also be (pattern, what stands there then)."""
    if isinstance(value, dict):
        return {k: masked(v, patterns) for k, v in value.items()}
    if isinstance(value, list):
        return [masked(v, patterns) for v in value]
    if isinstance(value, str):
        for pattern in patterns:
            value = re.sub(*(pattern if isinstance(pattern, tuple) else (pattern, '')), value)
    return value


def fill(command, slot, labels, people=(), spacing=SPACING):
    """Puts each thing's fixed UUID where the script says `@@name@@`, a player's name for a player,
    and a plain number where it says `@@x+4@@`: that far from the case's own spot, for data that
    can't hold a `~`."""
    parts = command.split('@@')
    for i in range(1, len(parts), 2):
        place = re.fullmatch(r'([xyz])([+-]\d+)', parts[i])
        if place:
            parts[i] = str({'x': slot * spacing + 8, 'y': FLOOR + 1, 'z': 8}[place[1]] + int(place[2]))
            continue
        if parts[i] in people:
            parts[i] = players.Players.name(slot, parts[i])
            continue
        labels.setdefault(parts[i], len(labels) + 1)
        parts[i] = label_uuid(slot, labels[parts[i]])
    return ''.join(parts)


def label_all(case):
    """A number for every name in a script's situation. The lists are written before the game starts, so it can't be the order
    in which they are met."""
    labels, people = {}, case.get('players', ())
    for command in [*case.get('before', []), *case.get('do', []), *(c for s in case.get('step', []) for c in s['do']), *case['watch']]:
        for name in command.split('@@')[1::2]:
            if name not in people and not re.fullmatch(r'[xyz][+-]\d+', name):
                labels.setdefault(name, len(labels) + 1)
    return labels


def lists(case):
    """Everything a situation does: {name of the list: its commands}."""
    return {'before': case.get('before', []), 'do': case.get('do', []), **{f'tick{step["at"]}': step['do'] for step in case.get('step', [])}}


def sends(command):
    """Sends things to another dimension. Horizon only does that when the console itself asks for exactly this."""
    return re.match(r'execute in \S+ run tp @e', command) is not None


def alone(command):
    return command.startswith(ALONE) or sends(command)


def parts(commands):
    """A list in pieces: [(number of the first command, [commands])]. Neighbours that the game can do at once stay together."""
    out = []
    for n, command in enumerate(commands):
        if out and not alone(command) and not alone(out[-1][1][-1]):
            out[-1][1].append(command)
        else:
            out.append((n, [command]))
    return out


def noting(slot, name, number, command):
    """The command, so that the game itself writes down whether it worked."""
    return f'execute store success storage {DONE} s{slot}.{name}_{number} byte 1 run {command}'


def command_lists(cases, spacing, regions=False):
    """A data pack with a function for every piece of a list. One command takes Horizon a tick, and so does a whole function."""
    files = {'pack.mcmeta': json.dumps({'pack': {'description': 'the lists of the twin run', 'min_format': [88, 0], 'max_format': [9999, 0]}})}
    for case in cases:
        slot, labels = case['slot'], label_all(case)
        for name, commands in lists(case).items():
            for first, some in parts(commands):
                if regions and not alone(some[0]):  # what a region stores is lost, but not a score that it sets
                    lines = [fill(c, slot, labels, case.get('players', ()), spacing) for c in some]
                    files[f'data/twinlist/function/s{slot}/{name}_{first}_regions.mcfunction'] = '\n'.join(
                        [*lines, f'scoreboard players set s{slot}_{name}_{first} {SCORES} 1', ''])
                if len(some) > 1:
                    lines = [noting(slot, name, first + i, fill(c, slot, labels, case.get('players', ()), spacing)) for i, c in enumerate(some)]
                    files[f'data/twinlist/function/s{slot}/{name}_{first}.mcfunction'] = '\n'.join([*lines, noting(slot, name, f'{first}_end', 'time query gametime'), ''])
    return files


def in_words(value):
    """An item's own data as part of a name in a reading, where dots and brackets mean something else."""
    return json.dumps(value, sort_keys=True).translate(str.maketrans('[].*?', '()_+!'))


def count_items(stacks, total):
    """Adds up stacks as {item: how many}, with what is inside boxes, bundles and the like. Those with a name, enchantments
    or other data of their own also count under all of that."""
    if isinstance(stacks, list):
        for one in stacks:
            count_items(one, total)
    elif isinstance(stacks, dict):
        if isinstance(stacks.get('id'), str) and 'count' in stacks:
            total[stacks['id']] = total.get(stacks['id'], 0) + stacks['count']
            if stacks.get('components'):
                whole = f'{stacks["id"]} with {in_words(stacks["components"])}'
                total[whole] = total.get(whole, 0) + stacks['count']
        for key, value in stacks.items():
            if isinstance(value, (dict, list)) and key != 'minecraft:custom_data':
                count_items(value, total)
    return total


def about(value, how):
    return {'about': round(value, 2), 'within': CLOSE[how]}


def at_rest(entities, middle):
    """What is left of some things when the clock ran: all that isn't chance in Java too. `around` can be, see judge()."""
    items = [e for e in entities if isinstance(e.get('Item'), dict)]

    def many(chosen, by=None):
        out = {}
        for e in chosen:
            out[key] = out.get(key := by(e) if by else 'all', 0) + e.get('Item', {}).get('count', 1)
        return out
    out = {'all': count_items(entities, {}) or len(entities),
           'stacks': sorted((e.get('Item', {}).get('count', 1) for e in entities), reverse=True),
           'in': many(entities, lambda e: e['in'].removeprefix('minecraft:'))}
    if items:
        out |= {'never despawn': many(e for e in items if e.get('Age') == FOREVER['Age']), 'nobody can pick up': many(e for e in items if e.get('PickupDelay') == FOREVER['PickupDelay']),
                'only for': many((e for e in items if 'Owner' in e), lambda e: in_words(e['Owner']))}
    if entities:
        out['around'] = {f'{end} {axis}': about(pick(e['Pos'][i] for e in entities) - middle[i], axis)
                         for i, axis in enumerate('xyz') for end, pick in (('least', min), ('most', max))}
        for name, key in (('age', 'Age'), ('pickup delay', 'PickupDelay')):
            if numbers := [e[key] for e in items if e.get(key, FOREVER[key]) != FOREVER[key]]:
                out['around'] |= {f'least {name}': about(min(numbers), name), f'most {name}': about(max(numbers), name)}
    return out


class Player:
    """Plays the cases of one world on one running server."""

    read_last = frozenset()  # which of those that play now were read for the last time

    def __init__(self, server, world, with_mod, running=False):
        self.server, self.world, self.with_mod = server, world, with_mod
        self.running, self.reopens = running is True, running == REOPEN
        self.settings = {}  # what a mod's settings files said at first
        self.spacing = FAR if self.running else SPACING
        self.never_ended = set()

    def at(self, slot, command):
        x = slot * self.spacing + 8
        return f'execute positioned {x} {FLOOR + 1} 8 run {command}'

    def ready(self, script, cases):
        """Loads every case's ground and does what the cases want done before the clock stops."""
        self.script, self.strays, self.now, self.over = script, set(), set(), set()  # and which situations play now, and which are over
        self.players = players.Players(self.server, script.get('channels', []), script.get('hotbar_first'), script.get('messages'), script.get('own_data'))
        run = self.server.run
        if self.server.regions:
            run(f'scoreboard objectives add {SCORES} dummy')
        rules = ('doMobSpawning false', 'spawn_mobs false', 'doWeatherCycle false',
                 'advance_weather false', 'randomTickSpeed 0', 'random_tick_speed 0',
                 'show_advancement_messages false')
        # The clock still runs as in a real game, so one after another each of these would take a tick. Here it doesn't matter which is first
        self.server.ask(['gamerule ' + rule for rule in rules])  # the names changed between versions; the unknown ones do nothing
        corners = [case['slot'] * self.spacing for case in cases]
        self.server.ask([f'forceload add {x - 16} -16 {x + 31} 31' for x in corners])
        deadline, left = time.time() + 120, [case['slot'] for case in cases]
        while left:
            self.server.ask([self.at(slot, f'summon marker ~ ~ ~ {{Tags:["{CANARY}"]}}') for slot in left])
            there = {slot: self.at(slot, f'execute if entity @e[tag={CANARY},distance=..2]') for slot in left}
            said = self.server.ask(there.values())
            run(f'kill @e[tag={CANARY}]')
            left = [slot for slot in left if 'passed' not in said[there[slot]].lower()]
            if left:
                if time.time() > deadline:
                    raise ServerError(f'the ground of case {left[0]} never loaded')
                time.sleep(0.1)
        for case in cases:
            self.do(case, 'before')
        time.sleep(1)
        if self.running:
            return
        # A frozen server still tells every player something each tick, and throws out one who can't
        # keep up with it.
        self.rate = 100 if any(case.get('players') for case in cases) else 1000
        self.server.freeze(self.rate)
        time.sleep(0.5)

    def check_ticking(self, slots):
        """An item in every case must age by one each tick, or nothing the cases show means anything."""
        for slot in slots:
            self.server.run(self.at(
                slot, 'summon item ~ ~20 ~12 {Item:{id:"minecraft:barrier",count:1},NoGravity:1b,'
                      f'Tags:["{CANARY}"],Motion:[0.0d,0.0d,0.0d]}}'))
        for _ in range(60):
            before = self._canary_ages(len(slots))
            self.server.step()
            self.server.step()
            if self._canary_ages(len(slots)) == [age + 2 for age in before]:
                break
        else:
            raise ServerError('things in some case do not tick')
        self.server.run(f'kill @e[tag={CANARY}]')
        self.server.step()

    def align_ids(self, slot):
        """Makes the next thing's number the same, counted in fours, in every game.

        An item at rest only moves on one tick in four, and the game picks which from the number it
        gives each thing. Startup uses up a different count of numbers in each game, so without
        this, two games that do the same would look different."""
        for _ in range(12):
            self.server.run(self.at(slot, 'summon item ~ ~ ~12 {Item:{id:"minecraft:barrier",count:1},'
                                          f'Tags:["{CANARY}"],Motion:[0.0d,0.0d,0.0d]}}'))
            moved = []
            for age in range(1, 9):
                self.server.step()
                item = self.server.data(self.server.run(
                    f'execute as @e[tag={CANARY}] run data get entity @s'), ENTITY)[0]
                if age > 4 and item['Motion'][1] == 0:
                    moved.append(age % 4)
            self.server.run(f'kill @e[tag={CANARY}]')
            self.server.step()
            if len(moved) != 1:
                raise ServerError(f'a resting test item moved on ticks {moved} of four')
            if moved[0] == 1:
                return
            for _ in range((moved[0] - 2) % 4):  # the next test item then gets 1
                self.server.run(self.at(slot, f'summon marker ~ ~ ~ {{Tags:["{CANARY}"]}}'))
            self.server.run(f'kill @e[tag={CANARY}]')
        raise ServerError('the numbers of new things could not be lined up')

    def _canary_ages(self, count):
        found = self.server.data(self.server.run(
            f'execute as @e[tag={CANARY}] run data get entity @s'), ENTITY)
        if len(found) != count:
            raise ServerError(f'{len(found)} test items where {count} should be')
        return [e['Age'] for e in sorted(found, key=lambda e: e['Pos'])]

    def do(self, case, name):
        """One of a situation's lists. The game does all of it in one tick, but for what players do."""
        slot, people, labels = case['slot'], case.get('players', ()), label_all(case)
        for first, commands in parts(lists(case).get(name, ())):
            if self.server.regions and not alone(commands[0]):
                if 'nknown function' not in self.server.run(self.at(slot, f'function twinlist:s{slot}/{name}_{first}_regions')):
                    if not self.reaches_end(f's{slot}_{name}_{first}'):
                        self.never_ended |= {(slot, name, first + i) for i in range(len(commands))}
                    continue
            elif len(commands) > 1:
                function = f'twinlist:s{slot}/{name}_{first}'
                if 'nknown function' not in self.server.run(self.at(slot, f'function {function}')):
                    continue
            # A command the game can't read spoils the whole function. One by one, it says which
            for number, command in enumerate(commands, first):
                self.do_one(slot, name, number, command, labels, people)

    def reaches_end(self, mark):
        """With regions on, the console goes on while the region still does the list. Its last line sets a score."""
        until = time.time() + 30
        while f'{mark} has 1 ' not in self.server.run(f'scoreboard players get {mark} {SCORES}'):
            if time.time() > until:
                return False
        return True

    def do_one(self, slot, name, number, command, labels, people):
        if command.startswith('!wait '):
            time.sleep(float(command.split()[1]))
        elif command.startswith('!files '):
            files = self.files(self.script['files'][command.split(None, 1)[1]])
            if self.with_mod:
                self.server.write_files(files)
        elif command.startswith('!gone '):
            if self.with_mod:
                for made in self.files(self.script['files'][command.split(None, 1)[1]]):
                    (self.server.folder / made).unlink(missing_ok=True)
        elif command.startswith('!settings '):
            _, mod, way = command.split(None, 2)
            if self.with_mod:
                odd_settings.change(self.server.folder, mod, way, self.settings)
        elif command == '!reload':
            self.reload()
        elif command.startswith('!'):
            self.players.act(slot, command, people, self.middle(slot))
        else:
            told = fill(command, slot, labels, people, self.spacing)
            if sends(command):
                answer = self.server.run(self.at(slot, told))
                if 'Teleported ' in answer:
                    self.server.run(f'data modify storage {DONE} s{slot}.{name}_{number} set value 1b')
                else:
                    self.never_ended.add((slot, name, number))
            else:
                answer = self.server.run(self.at(slot, noting(slot, name, number, told)))
            if command.startswith(('op ', 'deop ')):
                self.server.look_again()
            if any(bad in answer for bad in REFUSED):
                raise ScriptError(f'{self.server.engine} refused {command!r}: {answer}')

    def reload(self):
        """The game reads its files again, and this waits until it has, or said that it can't. A function that says another number
        each time shows when: how long it takes depends on the mod and on what else the computer does."""
        number, log, mark = int(time.time() * 10) % 10 ** 9, self.server.folder / 'twin-server.log', 'world/datapacks/twin_mark'
        said, until = log.stat().st_size, time.time() + 90
        self.server.write_files({f'{mark}/pack.mcmeta': '{"pack":{"description":"twin","min_format":1,"max_format":9999}}',
                                 f'{mark}/data/twin/function/mark.mcfunction': f'return {number}\n'})
        self.server.run('reload')
        while not re.search(rf'returned {number}\b', self.server.run('function twin:mark')):
            with log.open('rb') as file:
                file.seek(said)
                if b'Failed to execute reload' in file.read():
                    return
            if time.time() > until:
                raise ScriptError(f'{self.server.engine} never read its files again')
            time.sleep(0.2)

    def ended(self, case):
        """As `worked`, with regions on. There nobody can say whether a command worked, only whether its list got to its end."""
        return {f'{name} {number + 1}: {in_words(command)}': 'never ran' for name, commands in lists(case).items()
                for number, command in enumerate(commands) if (case['slot'], name, number) in self.never_ended}

    @staticmethod
    def worked(case, answer):
        """The commands of a situation that didn't work or never ran, as the game wrote it down: {command: which of the two}."""
        found, out = servers.STORAGE.search(answer), {}
        noted = snbt.parse(answer, found.end())[0] if found else {}
        for name, commands in lists(case).items():
            for number, command in enumerate(commands):
                state = noted.get(f'{name}_{number}')
                if state == 0 and command.startswith('gamerule '):  # Horizon says so when the rule was set to that already, Java doesn't
                    continue
                if state is None and 'by_chance' in case:
                    continue
                if not command.startswith('!') and state != 1:
                    out[f'{name} {number + 1}: {in_words(command)}'] = 'never ran' if state is None else 'did not work'
        return out

    def middle(self, slot):
        return slot * self.spacing + 8.5, float(FLOOR + 1), 8.5

    def place(self, play, label):
        """Where the script puts a player: `"~10"` counts from the case's own ground."""
        middle = self.middle(play['slot'])
        where = play['case'].get('where', {}).get(label, middle)
        return tuple(m + float(at[1:] or 0) if isinstance(at, str) else at for m, at in zip(middle, where))

    def files(self, by_engine):
        return by_engine.get(self.server.engine.lower(), {})

    def things(self, kinds, everywhere):
        """The questions for everything of these types: {(type, dimension): question}. Without a distance, Java looks in all
        dimensions each time, and nobody could tell where a thing is."""
        dimensions = DIMENSIONS if everywhere else self.world.get('dimensions', DIMENSIONS[:1])
        # And with regions on, Horizon looks in the overworld too, whatever it is asked
        return {(kind, dimension): f'execute in {dimension} as @e[type={kind},distance=0..] at @s if dimension {dimension} run data get entity @s'
                for kind in kinds for dimension in dimensions}

    def found(self, questions, said):
        """{type: [its things, each with the dimension it is `in`]}"""
        out = {}
        for (kind, dimension), question in questions.items():
            out.setdefault(kind, []).extend({**entity, 'in': dimension} for entity in self.server.data(said[question], ENTITY))
        return out

    @staticmethod
    def kinds(batch):
        """The types of things a batch watches. For all items, everything that can hold one counts."""
        out = {rest: rest for play in batch for kind, rest in play['watch'] if kind == 'entities'}
        return dict.fromkeys([*out, *('!player' for play in batch if ('items', 'all') in play['watch'])])

    def forget_the_others(self, batch):
        """Remembers what lies far from everything before a batch begins, such as what an earlier one left behind."""
        questions = self.things(self.kinds(batch), True)
        found = self.found(questions, self.server.ask(questions.values()))
        slots = {play['slot'] for play in batch}
        self.over, self.now, self.read_last = (self.over | self.now) - slots, slots, set()
        self.strays = {tuple(e['UUID']) for some in found.values() for e in some if self.slot_of(e) not in slots}

    def slot_of(self, entity):
        uuid = entity.get('UUID', [0])  # a named thing keeps its case wherever it travels
        return uuid[1] if uuid[0] == 0x7717 else round((entity['Pos'][0] - 8) / self.spacing)

    def share_out(self, batch, found):
        """Gives each thing to the situation whose ground it is on: {(slot, type): [things]}. One that is far from all of
        them went somewhere it shouldn't, or the script sent it: the nearest that looks for its type gets it."""
        near, own = {}, {play['slot'] for play in batch}
        for kind, some in found.items():
            looking = [play['slot'] for play in batch if kind in self.kinds([play])]
            for entity in some:
                slot = self.slot_of(entity)
                lies = entity['Item'].get('id') if isinstance(entity.get('Item'), dict) else None
                if lies in FROM_ANIMALS and not any(word in str(play['case']) for play in batch for word in (lies, *FROM_ANIMALS[lies])):
                    continue
                if slot in self.over and entity['UUID'][0] != 0x7717:
                    # Who leaves lets things fall, and a region that lags behind does that after all was cleared. And land that isn't loaded can't
                    # be looked at, so what an earlier situation left there turns up later
                    continue
                if entity['in'] != DIMENSIONS[0] and entity['UUID'][0] != 0x7717:
                    if lies in FROM_THE_LAND and not any(lies in str(play['case']) for play in batch):
                        continue
                if slot not in own:
                    # Its own situation isn't read at this tick: what lies there isn't lost, so it's nobody else's
                    if slot in self.now - self.read_last or entity['UUID'][0] == 0x7717 or tuple(entity['UUID']) in self.strays:
                        continue
                    slot = min(looking, key=lambda s: abs(s - slot))
                near.setdefault((slot, kind), []).append(entity)
        return near

    @staticmethod
    def put_down(case):
        """The places where a situation puts a block that could hold items."""
        commands = [c for some in lists(case).values() for c in some]
        return list(dict.fromkeys(found[1] for c in commands if (found := re.search(r'\bsetblock (~\S* ~\S* ~\S*) ', c))))

    def questions(self, play, last):
        """What the console is asked for one situation: {(kind, rest): question}"""
        slot, case, out = play['slot'], play['case'], {}
        for kind, rest in play['watch']:
            if kind == 'block':
                out[kind, rest] = self.at(slot, f'data get block {rest}')
            elif kind == 'command':
                rest_filled = fill(rest, slot, play['labels'], case.get('players', ()), self.spacing)
                out[kind, rest] = rest_filled[1:] if rest_filled.startswith('/') else self.at(slot, rest_filled)
            elif kind == 'player':
                out['person', rest] = f'data get entity {self.players.name(slot, rest)}'
            elif kind == 'items':
                out |= {('person', label): f'data get entity {self.players.name(slot, label)}' for label in case.get('players', [])}
                if last:
                    out |= {('holds', place): self.at(slot, f'data get block {place}') for place in self.put_down(case)}
        if last:
            out['worked', ''] = f'data get storage {DONE} s{slot}'
        return out

    def read_all(self, batch, last=()):
        """What every case of the batch watches, now. All is asked at once, because each question alone takes Horizon a tick.
        `last` are those that are read for the last time: for them we also look in the other dimensions."""
        if self.players.bots:
            self.players.settle(list(self.players.bots.values()))
        things = self.things(self.kinds(batch), False) | self.things(self.kinds(last), True)
        own = {play['slot']: self.questions(play, play in last) for play in batch}
        together = [play for play in batch if only_ask(play['watch'])]

        def asked():
            said = self.server.ask([*things.values(), *(q for play in together for q in own[play['slot']].values())])
            return said, {play['slot']: {what: said[question] if play in together else self.server.run(question)
                                         for what, question in own[play['slot']].items()} for play in batch}

        def lying(said, answers):
            """Every item there is, on the ground and on players."""
            return count_items([self.found(things, said), *(self.players.held(answer) for some in answers.values() for (what, _), answer in some.items() if what == 'person')], {})
        said, answers = asked()
        # While the clock runs, a player can pick something up between two of these questions: then it lies there and is in the bag too
        for _ in range(4 if self.running and last else 0):
            before, (said, answers) = lying(said, answers), asked()
            if lying(said, answers) == before:
                break
        ground = self.ground([play for play in last if any(kind == 'land' for kind, _ in play['watch'])])
        found = self.found(things, said)
        near = self.share_out(batch, found)
        # What a situation leaves on its own ground isn't its neighbour's once it's over
        ended = {play['slot'] for play in last}
        self.read_last = self.read_last | ended
        self.strays |= {tuple(e['UUID']) for some in found.values() for e in some if self.slot_of(e) in ended}
        for play in batch:
            slot, out, heard = play['slot'], {}, answers[play['slot']]
            for kind, rest in play['watch']:
                if kind == 'entities' and (self.running or self.reopens):
                    out[rest] = at_rest(near.get((slot, rest), []), self.middle(slot))
                elif kind == 'entities':
                    out[rest] = self.named(slot, near.get((slot, rest), []), play['labels'])
                elif kind == 'block':
                    found = self.server.data(heard[kind, rest], BLOCK)
                    out[f'block {rest}'] = found[0] if found else compare.MISSING
                elif kind == 'items':
                    held = [self.players.held(heard['person', label]) for label in play['case'].get('players', [])]
                    placed = [self.server.data(answer, BLOCK) for (what, _), answer in heard.items() if what == 'holds']
                    out['items all'] = count_items([near.get((slot, '!player'), []), *held, *placed], {})
                    # On its way there each game closes a menu at another moment, and `menu` shows that
                    if play in last and (opened := count_items(self.players.in_menus(slot), {})):
                        out['items in an open menu'] = opened
                elif kind == 'player':
                    out[f'{kind} {rest}'] = self.players.kept(slot, rest, heard['person', rest])
                elif kind == 'settings':
                    out |= {f'settings {file}': lines for file, lines in odd_settings.said(self.server.folder, rest).items()}
                elif kind == 'land':
                    if play in last:
                        out[f'land {rest}'] = ground[slot, rest]
                elif kind != 'command':
                    out[f'{kind} {rest}'] = self.players.read(slot, kind, rest)
                else:
                    rest_filled = fill(rest, slot, play['labels'], play['case'].get('players', ()), self.spacing)
                    out[f'command {rest_filled}'] = heard[kind, rest].rstrip('\n')  # Java ends some answers with one
                    # Fuel goes on burning while a server stops and starts, and as long as a running clock isn't read
                    if (self.running or self.reopens) and (timer := rest.rpartition(' ')[2]) in FIRE and (left := re.search(r': (\d+)$', out[f'command {rest_filled}'])):
                        out[f'command {rest_filled}'] = {'about': int(left[1]), 'within': FIRE[timer]}
            if play in last and (not_well := self.ended(play['case']) if self.server.regions else self.worked(play['case'], heard['worked', ''])):
                out['commands that did nothing'] = not_well
            play['readings'].append(masked(out, [(m['pattern'], m.get('to', '')) for m in self.script.get('mask', [])]))

    def ground(self, plays):
        """{(slot, size): every block there}, for the situations that watch `land`."""
        spots = {}
        for play in plays:
            x, y, z = (int(at // 1) for at in self.middle(play['slot']))
            spots |= {(play['slot'], rest): (x, y, z, *land.size(rest)) for kind, rest in play['watch'] if kind == 'land'}
        found = land.read(self.server, list(dict.fromkeys(spots.values()))) if spots else {}
        return {who: found[spot] for who, spot in spots.items()}

    @staticmethod
    def named(slot, entities, labels):
        """Entities by the name the script gave them, so the same one is compared in both games.
        Ones the game made itself are numbered in order of position."""
        names = {(0x7717, slot, 0, n): name for name, n in labels.items()}
        out, others = {}, []
        for entity in entities:
            name = names.get(tuple(entity.pop('UUID', ())))
            if name in out:  # there twice
                out[f'{name} again'] = entity
            elif name:
                out[name] = entity
            else:
                others.append(entity)
        others.sort(key=lambda e: json.dumps(e.get('Pos')))
        for i, entity in enumerate(others):
            out[f'unnamed{i + 1}'] = entity
        return out

    def play(self, script, cases):
        """Plays cases side by side, each on its own ground, and reads all of them every tick."""
        self.script = script
        batch = [{'case': case, 'slot': case['slot'], 'labels': label_all(case), 'readings': [],
                  'watch': [tuple(w.split(' ', 1)) for w in case['watch']],
                  'later': {step['at'] for step in case.get('step', [])}}
                 for case in cases]
        self.forget_the_others(batch)
        for play in batch:
            for label in play['case'].get('players', []):
                where = self.place(play, label)
                self.players.join(play['slot'], label, where, play['case'].get('mode', 'survival'))
        if self.running:
            return self.play_running(batch)
        if any(kind == 'entities' for play in batch for kind, _ in play['watch']):
            self.check_ticking([play['slot'] for play in batch])
            self.align_ids(batch[0]['slot'])
        self.players.everyone_quiet()
        if self.reopens:
            return self.play_reopening(batch)
        for play in batch:
            self.do(play['case'], 'do')
        self.read_all(batch)
        for tick in range(1, max(case['ticks'] for case in cases) + 1):
            self.server.step()
            for play in batch:
                if tick in play['later']:
                    self.do(play['case'], f'tick{tick}')
            self.read_all([play for play in batch if tick <= play['case']['ticks'] and tick in play['case'].get('read', [tick])],
                          [play for play in batch if tick == play['case']['ticks']])
            if 'after_reading' in script:  # someone may have seen enough, see Enough
                script['after_reading'](batch)
        self.clear(batch, 31)
        return {play['case']['name']: {'readings': play['readings']} for play in batch}

    def in_time(self, ticks, stretch, do):
        """Does what comes at each tick while the clock runs. Between two of them there is never less time than in the script, also when doing it
        took long: a saw that got its recipe late was broken off at the usual tick, before it had sawn anything."""
        before, done, when = 0, self.server.game_time(), {}
        begin = done
        for tick in ticks:
            wait = (tick - before) * stretch
            long = self.server.regions and (wait >= LONG or tick == ticks[-1])  # asking takes some ticks itself
            since = max(self.ages(), default=0) if long else 0
            while self.server.game_time() < done + wait:
                time.sleep(0.02)
            if long:
                self.caught_up(since + wait)
            when[str(tick)] = self.server.game_time() - begin
            do(tick)
            before, done = tick, self.server.game_time()
        return when

    def as_late(self, batch, last):
        """Java does each step of a situation as late as ours was with it. On a slow computer a hopper had filled a saw before its button was
        pressed, and then Java's saw does nothing either (FramedBlocks, January 2, 2027)."""
        begin, ends = self.server.game_time(), max(play['case'].get('when', {}).get(str(last), last) for play in batch)
        todo = sorted(((play['case'].get('when', {}).get(str(tick), tick), tick, n) for n, play in enumerate(batch) for tick in play['later']))
        for at, tick, n in [*todo, (ends, None, None)]:
            while self.server.game_time() < begin + at:
                time.sleep(0.02)
            if n is not None:
                self.do(batch[n]['case'], f'tick{tick}')

    def ages(self):
        """How many ticks the ground of each situation has had."""
        return [int(age) for age in re.findall(r'entity data: (-?\d+)', self.server.run(f'execute as @e[type={CLOCK},tag=twin_clock] run data get entity @s Age'))]

    def caught_up(self, ticks):
        """Waits until the ground of every situation has had so many ticks. On a busy computer one region lags behind the others, and then
        a machine there looks as if it did less than in Java. A cloud counts for its own region. One that is gone counts for nobody."""
        end = time.time() + PATIENCE
        while self.server.regions and time.time() < end:
            if all(age >= ticks for age in self.ages()):
                return
            time.sleep(0.05)

    def clear(self, batch, far):
        """Who played leaves, and then everything goes that lies there, so also what they let fall while they left."""
        slots = {play['slot'] for play in batch}
        if any(slot in slots for slot, _ in self.players.bots):
            self.players.leave(slots)
            self.server.turns(2)
            if self.server.regions:
                self.caught_up(max(self.ages(), default=0) + 2)
        for slot in sorted(slots):
            self.server.run(self.at(slot, f'kill @e[type=!player,distance=..{far}]'))

    def play_reopening(self, batch):
        """Plays the batch, but saves, stops and starts the server when every case is halfway, and reads it
        once, at the end. When each thing is saved and read back isn't the same in both games, so the end is
        judged as with a running clock."""
        half = max(play['case']['ticks'] // 2 for play in batch)
        for play in batch:
            play['begin'] = half - play['case']['ticks'] // 2
        for tick in range(max(play['begin'] + play['case']['ticks'] for play in batch) + AFTER):
            if tick:
                self.server.step()
            for play in batch:
                self.do(play['case'], 'do' if tick == play['begin'] else f'tick{tick - play["begin"]}')
            if tick == half:
                for play in batch:
                    if 'saves_late' in play['case']:
                        self.land_changed(play['slot'])
                self.reopen()
        self.read_all(batch, batch)
        self.all_there()
        self.players.leave({play['slot'] for play in batch})
        return {play['case']['name']: {'readings': play['readings']} for play in batch}

    def land_changed(self, slot):
        """Puts something nobody sees high above each piece of a case's land, so that both games save it at the stop. A furnace that cooks
        is no change for either of them: each forgets what it cooked since it last saved that land, and when that was is chance."""
        x, _, z = self.middle(slot)
        for dx, dz in itertools.product(range(-SPACING // 2, SPACING // 2, 16), repeat=2):
            self.server.run(f'setblock {int(x) + dx} 300 {int(z) + dz} minecraft:structure_void')

    def all_there(self):
        gone = [f'{bot.name} ({bot.error})' for bot in self.players.bots.values() if bot.error]
        if gone:
            raise ServerError(f'the server threw out {", ".join(gone)}')

    def reopen(self):
        """The server stops while everybody is still there, with whatever menu they have open, starts again, and they come back.

        The world runs for a moment before it can be frozen again, a little longer one time than another. It is
        then played on to a fixed moment, or a furnace would be a few ticks further in one game."""
        self.all_there()  # one who was thrown out before would quietly not come back
        before = self.server.game_time()
        here = [who for who, bot in self.players.bots.items() if bot.open]
        self.server.stop()
        self.players.leave({slot for slot, _ in here})
        self.server.launch()
        self.server.freeze(self.rate)
        self.server.now = None
        ran = self.server.game_time() - before
        if not 0 <= ran <= WAKING:
            raise ServerError(f'the world ran {ran} ticks before it could be stopped again, more than {WAKING}')
        for _ in range(WAKING - ran):
            self.server.step()
        for slot, label in here:
            self.players.join(slot, label, None)
        self.players.say_where()
        self.players.everyone_quiet()

    def play_running(self, batch):
        """Plays the batch with the clock running, and reads it once, at the end.

        A frozen Horizon does all its work on one thread, so only a running one shows what a port
        does on several. Horizon makes regions around players, so someone watches every case that has
        none, and someone else flies towards every case and away again the whole time: near enough
        and the two regions join, far enough and they split, under everything the script does."""
        def join_others(play):
            here = self.middle(play['slot'])
            if not play['case'].get('players'):
                self.players.join(play['slot'], 'Watcher', here, 'spectator')
            x, y, z = self.place(play, next(iter(play['case'].get('where', {})), None))
            # numbered so that what is said about a rover is never taken for its case's own
            # The original never flies, so its rover only stands beside the case's own ground: new land takes it long to make
            self.players.join(-1 - play['slot'], 'Rover', (x + (SPLIT if self.server.engine == 'Horizon' else BESIDE), y + 40, z), 'spectator')
            return [self.players.bots[-1 - play['slot'], 'Rover'], x, -FLIGHT]

        self.players.know_names()
        with ThreadPoolExecutor(4) as pool:
            rovers = list(pool.map(join_others, batch))
        over = threading.Event()
        failed = []

        def roam():
            try:
                while not over.wait(0.05):
                    for rover in rovers:
                        bot, x, way = rover
                        away = bot.position[0] - x
                        rover[2] = -FLIGHT if away >= SPLIT else FLIGHT if away <= JOIN else way
                        bot.stand(rover[2])
            except Exception as error:  # told by the main thread, or the run would look sound
                failed.append(error)

        def until_regions(enough):
            """Waits until regions of this world split and joined often enough, but not for ever: then the run says that
            it proves nothing. The commands are done in no time, so on a slow computer all could be over before the first."""
            end = time.time() + PATIENCE
            while self.server.regions and not failed and not enough(*moved(self.server.log_text())) and time.time() < end:
                time.sleep(0.2)

        roaming = threading.Thread(target=roam, daemon=True)
        if self.server.engine == 'Horizon':  # Java has nothing to join, and would only make land all the time
            roaming.start()
        try:
            time.sleep(1.5)  # the first regions form
            self.players.everyone_quiet()
            until_regions(lambda split, joined: split or joined)
            since = self.server.game_time()
            for play in batch:
                self.do(play['case'], 'do')
            if self.server.regions:
                self.server.run(f'kill @e[type={CLOCK},tag=twin_clock]')
                for play in batch:
                    self.server.run(self.at(play['slot'], f'summon {CLOCK} ~ ~60 ~ {{Tags:["twin_clock"],Radius:1f,Duration:999999,WaitTime:999998,Age:0}}'))
            last = max(play['case']['ticks'] for play in batch)
            when = {}
            if self.server.engine != 'Horizon' and any('when' in play['case'] for play in batch):
                self.as_late(batch, last)
            else:
                when = self.in_time(sorted({at for play in batch for at in play['later']} | {last}), max(1, LASTS / last),
                                    lambda tick: [self.do(play['case'], f'tick{tick}') for play in batch])
            until_regions(lambda split, joined: split and joined)
        finally:
            over.set()
            if roaming.ident:
                roaming.join()
        if failed:
            raise ServerError(f'the rovers stopped: {failed[0]}')
        time.sleep(SETTLED)
        # The console asks every region in turn, and something handed over meanwhile can be missed or
        # met twice, so only what two readings in a row agree on is taken.
        def calm(play):
            return not compare.differences(*map(without_age, play['readings'][-2:]))
        on_the_way = {play['slot']: [bot.menus + bot.heard + sorted(bot.seen) for (slot, _), bot in self.players.bots.items() if slot == play['slot']] for play in batch}
        self.read_all(batch, batch)
        for _ in range(10):
            time.sleep(0.5)
            self.read_all(batch, batch)
            if all(map(calm, batch)):
                break
        restless = {play['slot'] for play in batch if not calm(play)}
        for play in batch:
            play['readings'] = play['readings'][-1:]
        ticks = self.server.game_time() - since
        if late := max(play['case'].get('late', 0) for play in batch) if self.server.engine != 'Horizon' else 0:
            goal = self.server.game_time() + late
            self.server.run(f'tick sprint {late}')
            end = time.time() + PATIENCE
            while self.server.game_time() < goal and time.time() < end:
                time.sleep(0.1)
            self.read_all(batch, batch)
            for play in batch:
                play['long after'] = play['readings'].pop()
        self.all_there()
        self.clear(batch, 99)
        self.players.leave({slot for slot, _ in self.players.bots})
        self.players.bots.clear()
        return {play['case']['name']: {'readings': play['readings'], 'on the way': on_the_way[play['slot']], 'ticks': ticks,
                                       **({'as late as ours': True} if 'when' in play['case'] and not when else {'when': when}), **({'later': play['long after']} if 'long after' in play else {}), **({'restless': True} if play['slot'] in restless else {}),
                                       **({'regions': True} if self.server.regions else {})} for play in batch}


def without_age(reading):
    """A reading without the ages of things, which go on while everything is at rest."""
    return {what: {**found, 'around': {k: v for k, v in found['around'].items() if not k.endswith(('age', 'delay'))}}
            if isinstance(found, dict) and 'around' in found else found for what, found in reading.items()}


def summary(reading):
    """One reading as {thing: number of entities, and their stack sizes}, for `expect`."""
    out = {}
    for what, found in reading.items():
        if what == 'commands that did nothing':
            continue
        if isinstance(found, dict) and 'stacks' in found:
            out[what] = found['stacks']
        elif isinstance(found, dict) and all(isinstance(v, dict) for v in found.values()):
            out[what] = sorted((v.get('Item', {}).get('count', 1) for v in found.values()), reverse=True)
        else:
            out[what] = found
    return out


def moved(log):
    """How often regions split, and how often they joined."""
    return log.count(' split off region '), log.count(' merged into region ')


@contextlib.contextmanager
def started(server):
    """The server, started while not too many others start."""
    with room.place('starting'):
        server.began = time.time()
        server.__enter__()
    try:
        yield server
    finally:
        server.__exit__(None, None, None)


class Enough(Exception):
    """Ends a play before its time, because the answer is known already: raised by `after_reading` in a script. Everything until then was
    played as always, with the same neighbours on the same ground."""


def world_of(script, folder):
    """The world that was played in a folder with this name, which can hold only a part of it, see cut.lanes."""
    return folder if folder in script['worlds'] else cut.read(folder)[0]


def play_world(*args, **kwargs):
    """The cases of one world, see play_here, in a program of its own."""
    return apart.run(play_here, *args, **kwargs)


def play_here(script, cases, name, make_server, with_mod, folder, part=None):
    """The cases of one world, on a server of its own. `part` is the folder's name when others play the rest of that world beside it."""
    out, world, folder = {}, script['worlds'][name], folder / (part or name)
    chosen = [c for c in cases if c['world'] == name]
    world = {**world, 'packs': {**world.get('packs', {}), 'twinlist': command_lists(chosen, FAR if script.get('running') is True else SPACING, script.get('running') is True)}}
    with started(make_server(world, with_mod, folder)) as server:
        player = Player(server, world, with_mod, script.get('running', False))
        together = [c for c in chosen if not c.get('alone')]
        alone = [[c] for c in chosen if c.get('alone')]
        player.ready(script, together + [c for group in alone for c in group])
        for group in filter(None, cut.batches(chosen) if player.running else [together, *alone]):
            out |= player.play(script, group)
    if not part:
        (folder / 'took').write_text(f'{time.time() - server.began:.0f}')  # seconds, see tools/workshop/split.py
    for made in ('world', '.horizon-cache'):  # hundreds of played worlds would fill the disk; what was read is in `out`
        shutil.rmtree(folder / made, ignore_errors=True)
    return out


def play_sets(script, cases, sets, at_once=6, go_on=False, few=(), waiting=(), recorded=None):
    """Plays the cases once for each of `sets`: name -> (make_server, with_mod, folder). The worlds
    of all sets share one queue, because a server mostly waits for its next command. Other checks may play beside
    this one, and room.py says how many servers there are together. With `go_on`, a world
    that stops with an error only costs its own cases, which then have an `error`. Java's worlds get a
    second try, with nothing beside them: a busy computer makes Java throw its players out. The sets in `few` only play
    the situations where chance decides. Those in `waiting` pause most of the time, so they have a queue of their own beside the others.
    `recorded` knows what the games without our mod said in an earlier run, see recorded.py. With the clock running several servers share
    a big world, and with it stopped one that waits long, see cut.lanes: in its own folder there is then only how long all of them took."""
    began, adding = {}, threading.Lock()

    def play_part(able, world, how, where, one, part):
        """One of the parts that are played beside each other."""
        place = how[2] / world
        with where:
            with adding:
                since = began.setdefault(place, time.time())
            try:
                return play(able, world, how, contextlib.nullcontext(), one, part)
            finally:
                with adding:
                    place.mkdir(parents=True, exist_ok=True)
                    (place / 'took').write_text(f'{time.time() - since:.0f}')

    def play(able, world, how, where, one=None, part=None):
        try:
            if recorded and one and (said := recorded.find(one, able, world, how[2] / (part or world))) is not None:
                return said
            with where:
                said = play_world(script, able, world, *how, **({'part': part} if part else {}))
            if recorded and one:
                recorded.keep(one, able, world, how[2] / (part or world), said)
            return said
        except (RuntimeError, ValueError, OSError) as error:  # ours are all one of these
            if not go_on:
                raise
            place = how[2] / (part or world)
            died = [*crashes(place.parent), *ways_of_ending(place)] if place.exists() else []
            if (text := script['worlds'][world].get('stops_because', {}).get('java' if one and one.startswith('java') else 'ours')) and how[1]:
                logs = '\n'.join(log.read_text(errors='replace') for log in (place / 'twin-server.log', place / 'logs/latest.log') if log.exists())
                if text in logs:
                    return {c['name']: {'error': str(error)[-1500:], 'because': text} for c in able if c['world'] == world}
            return {c['name']: {'error': str(error)[-1500:], **({'died': died[0][:300]} if died else {})} for c in able if c['world'] == world}

    def empty(world, how):
        return play([], world, how, room.place('server'), 'port_plain')

    with ThreadPoolExecutor(at_once) as busy, ThreadPoolExecutor(room.PLACES['pausing']) as beside:
        jobs = []
        for one, how in sets.items():
            pool = beside if one in waiting else busy
            # a case that needs the mod's own items can't be played without it
            able = [c for c in cases if (how[1] or c['plain']) and (one not in few or 'cannot_tell' in c)]
            used = [world for world in script['worlds'] if any(c['world'] == world for c in able)]
            kind = 'pausing' if one in waiting else 'server'
            running = script.get('running') is True
            for world in used:
                here = [c for c in able if c['world'] == world]
                parts = () if not how[1] else cut.lanes(here, cut.JAVAS_LANE if one.startswith('java') else cut.LANE) if running else \
                    cut.waiting_lanes(here) if script.get('running', False) is False else ()
                if len(parts) < 2:
                    jobs.append((one, pool.submit(play, able, world, how, room.place(kind), one)))
                jobs += [(one, pool.submit(play_part, own, world, how, room.place(kind), one, cut.named(world, n, len(parts))))
                         for n, own in enumerate(parts, 1) if len(parts) > 1]
            if one == 'port_plain':  # its log still says what Horizon always complains about, which is something else on another ground
                grounds = {json.dumps(script['worlds'][c['world']].get('properties', {}), sort_keys=True): c['world'] for c in reversed(cases)}
                seen = {json.dumps(script['worlds'][world].get('properties', {}), sort_keys=True) for world in used}
                jobs += [(one, pool.submit(empty, world, how)) for ground, world in grounds.items() if ground not in seen]
        out = {one: {} for one in sets}
        for one, job in jobs:
            out[one] |= job.result()
    for one, (make, with_mod, folder) in sets.items():
        failed = [c for c in cases if 'error' in (said := out[one].get(c['name'], {})) and 'because' not in said] if one.startswith('java') else []
        for world in dict.fromkeys(c['world'] for c in failed):
            out[one] |= play(failed, world, (make, with_mod, folder / 'second try'), room.all_of_it(), one)
    return out


def broke_down(place):
    """What the servers of one set died of, by their logs and by the way they ended."""
    return [*crashes(place), *(way for world in sorted(place.glob('*')) if world.is_dir() for way in ways_of_ending(world))]


def play_all(script, cases, make_server, with_mod, folder, at_once=3):
    """Every case on one engine."""
    return play_sets(script, cases, {'only': (make_server, with_mod, folder)}, at_once)['only']


NOT_PLAYED = {'first': None, 'paths': [], 'at_first': [], 'at_end': []}  # without the mod
NOTHING_DONE = 'commands that did nothing'


def nothing_there(reading):
    """Whether a reading shows nothing at all, so that two of them are the same whatever a mod does."""
    def empty(what, found):
        if isinstance(found, dict) and 'stacks' in found:
            return not found['stacks']
        return what != NOTHING_DONE and (found in ({}, [], None, '', compare.MISSING) or isinstance(found, dict) and set(found) == {'gone'})
    return all(empty(what, found) for what, found in reading.items() if what != NOTHING_DONE)


def all_answered_no(readings):
    """Whether a situation asks yes or no questions, and the answer is always no. Then nothing of it ever happened."""
    said = [text for reading in readings for what, text in reading.items() if what.startswith('command ') and isinstance(text, str)
            and text.startswith(('Test passed', 'Test failed'))]
    return bool(said) and all(text.startswith('Test failed') for text in said)


def only_ask(watch):
    """Whether what a situation watches changes nothing, so that all of it can be asked at once and in any order. A mod's own command
    could do anything. What a block would drop goes in the same chest each time, so there only the answer counts."""
    looks = any(kind in ('items', 'block') for kind, _ in watch)
    last = [rest.removeprefix('/').rpartition(' run ')[2] for kind, rest in watch if kind == 'command']
    return all(one.startswith(ONLY_ASKS) or one.startswith('execute ') and re.search(r' (if|unless) \w', one) or one.startswith('loot replace ') and not looks for one in last)


def always_no(readings, mod):
    """Kinds of yes or no question that a situation asks and that are never answered with yes, at no place and no tick. With 98 lamps
    of which none ever is lit, the lamps test nothing, whatever the other questions say. The mod's own names count as one."""
    kinds = {}
    for reading in readings:
        for what, text in reading.items():
            if what.startswith('command ') and isinstance(text, str) and text.startswith(('Test passed', 'Test failed')):
                kind = re.sub(r'(?<=[ _])(~?-?\d+(\.\d+)?|~)(?=[ _\]]|$)', '#', what.partition(' ')[2])
                kind = re.sub(rf'\b{re.escape(mod)}:[\w/.]+', f'{mod}:*', kind) if mod else kind
                kinds[kind] = kinds.get(kind, False) or text.startswith('Test passed')
    return [kind for kind, yes in kinds.items() if not yes]


def kept_on_stop(items, java, port):
    """The verdict on what lay in an open menu when the server stopped. Java closes the menu only when it gets to it in time, so by
    chance everything in it is gone, with the game's own crafting table too. Horizon never loses it, so ours has to have all."""
    def counted(reading):
        return reading.get('items all', {})
    if any(n > items.get(what, 0) for one in java for what, n in counted(one).items()):
        return {'verdict': 'script wrong', 'why': 'the original has more left than stop_loses says there is'}
    if counted(port) != items:
        return {'verdict': 'different', 'why': f'when the server stopped, {items} should be left, and ours has {counted(port)}'}
    return {'verdict': 'same', 'why': 'nothing was lost when the server stopped'}


def refused(readings, spoils=()):
    """The first question of a situation that the game couldn't even read. Two games that both can't look the same.
    What the script itself `spoils` may be unknown for a while, but not yet in the first two readings: that before it starts, and
    one before the file is spoiled."""
    return next(((what, text) for number, reading in enumerate(readings) for what, text in reading.items() if what.startswith('command ') and isinstance(text, str)
                 and any(bad in text for bad in REFUSED) and not (number > 1 and any(name in what for name in spoils))), None)


# The two games say in words of their own that they don't know something
NOT_KNOWN = re.compile(r"Unknown |recipe\.notFound|Can't find element|Can't get value|Can't resolve|<--\[HERE\]")


def while_spoiled(port, java, spoils, keeps_old):
    """Our readings, without what is no difference while a file is spoiled: that both games don't know it, each in its own words. And with
    `keeps_old` for a newer game that refuses to read any file again when one is spoiled, where the old one leaves out just that file. So
    the answers about it may be the very same as before it was spoiled, in the readings up to the last. Nothing else may differ."""
    def fine(what, text, other, number):
        if not isinstance(text, str) or not isinstance(other, str) or not any(name in what for name in spoils):
            return False
        return bool(NOT_KNOWN.search(text) and NOT_KNOWN.search(other)) or keeps_old and 1 < number < len(port) - 1 and any(text == before.get(what) for before in port[:number])
    out = [now | {what: there[what] for what, text in now.items() if fine(what, text, there.get(what), number)} for number, (now, there) in enumerate(zip(port, java))] + port[len(java):]
    return out


def in_all(reading):
    """How many of each item there are at the end, and everything else about them that is no chance."""
    out = {}
    for what, found in reading.items():
        if isinstance(found, dict) and 'stacks' in found:
            out[what] = {k: v for k, v in found.items() if k not in ('stacks', 'around')}
        elif isinstance(found, dict) and found and all(isinstance(v, dict) and 'in' in v for v in found.values()):
            out[what] = {k: v for k, v in at_rest(list(found.values()), (0, 0, 0)).items() if k not in ('stacks', 'around')}
        elif what == 'items all' or found == {}:
            out[what] = found
    return out


def stopped_alike(why, runs, decided):
    """The verdict about a world that the original doesn't start in, such as one with a setting typed wrong. Both have to stop because of
    that and nothing else, so what each log has to say is written down. Or ours goes on, when a decision allows it."""
    every = lambda side: [run for run in (side if isinstance(side, list) else [side]) if run]
    java, port, plain = every(runs['java']), every(runs['port']), [*every(runs.get('java_plain')), *every(runs.get('port_plain'))]
    if not java or not all('because' in run for run in java):
        return {'verdict': 'script wrong', 'why': f'the original didn\'t stop with "{why["java"]}" in its log'}
    if not port or any('error' in run for run in plain):
        return {'verdict': 'not played', 'why': 'without the mod the games have to start there, and one of them didn\'t'}
    if 'ours' in why:
        ours = sum('because' in run for run in port)
        return {'verdict': 'same', 'why': 'both stop because of the same thing'} if ours == len(port) else {
            'verdict': 'different', 'why': f'the original stops, and ours didn\'t stop with "{why["ours"]}" in its log, in {len(port) - ours} of {len(port)} tries'}
    if any('error' in run for run in port):
        return {'verdict': 'different', 'why': f'ours was to go on (PORT.md {why["row"]}), and it stopped too'}
    if why['row'] not in decided:
        return {'verdict': 'different', 'why': f'the original stops and ours goes on. The script calls it wanted, but no decision allows it: PORT.md {why["row"]}'}
    return {'verdict': 'same', 'why': f'the original stops and ours goes on, as decided ({why["row"]})'}


def as_read(one, reading):
    """A wanted difference with the names as they are in the readings: `@@Anna@@` was filled in there before the game was asked."""
    names, seen = one['watch'].split('@@')[1::2], {}
    if not names:
        return one
    pattern = ''.join(re.escape(part) if i % 2 == 0 else f'(?P<n{names.index(part)}>.+?)' if names.index(part) == i // 2 else f'(?P=n{names.index(part)})'
                      for i, part in enumerate(one['watch'].split('@@')))
    for watch in reading:
        if found := re.fullmatch(pattern, watch):
            seen = {f'@@{name}@@': found[f'n{names.index(name)}'] for name in names}
            port = one['port']
            for name, filled in seen.items():
                port = port.replace(name, filled) if isinstance(port, str) else port
            return one | {'watch': watch, 'port': port}
    return one


def judge(case, runs, ignore, tolerance, running=False, decided=None, mod=None):
    """One case's verdict from all its runs. Anything uncertain is never called the same. A difference that the script calls
    wanted only passes when its row is in `decided`, {row of PORT.md: the owner's decision}.

    With the clock `running`, the stacks things end up in can be chance even in Java. Then only they
    are left out, and what there is in all still has to be the same."""
    if why := case.get('stops_because'):
        return {'name': case['name'], 'java_end': None, 'port_end': None, 'wanted': []} | stopped_alike(why, runs, decided or {})
    whole = [run for side in runs.values() for run in (side if isinstance(side, list) else [side]) if run and 'error' in run]
    if whole:
        fell = next((r for r in (runs['port'] if isinstance(runs['port'], list) else [runs['port']]) if r and 'died' in r), None)
        fine = not any('error' in r for r in [*runs['java'], runs.get('port_plain')] if r)
        if fell and fine:  # only ours, so it's no trouble of this computer
            return {'name': case['name'], 'verdict': 'different', 'why': f'our server broke down: {fell["died"]}', 'java_end': None, 'port_end': None}
        return {'name': case['name'], 'verdict': 'not played', 'why': f'its world stopped: {whole[0]["error"]}', 'java_end': None, 'port_end': None}
    if isinstance(runs['port'], list):  # many tries: the worst counts
        tries = [judge(case, runs | {'port': port}, ignore, tolerance, running, decided, mod) for port in runs['port']]
        worst = min(tries, key=lambda t: ('different', 'script wrong', 'cannot tell', 'same end', 'same').index(t['verdict']))
        bad = sum(t['verdict'] == worst['verdict'] for t in tries)
        return worst | {'why': f'{worst["why"]}, in {bad} of {len(tries)} tries'}
    java, port = [r['readings'] for r in runs['java'] if r], runs['port']['readings']
    if case.get('spoils'):
        port = while_spoiled(port, java[0], case['spoils'], 'keeps_old' in case)
    # A difference made on purpose has to be exactly the one that is written down
    case = case | {'on_purpose': [as_read(one, port[-1]) for one in case.get('on_purpose', [])]}
    wanted = [{**d, 'java': next((java[0][i][d['watch']] for i, now in enumerate(port[:len(java[0])])
                                  if now.get(d['watch']) == d['port'] != java[0][i].get(d['watch'])), None)} for d in case.get('on_purpose', [])]
    wanted, decided = [d for d in wanted if d['java'] is not None], decided or {}
    undecided = [d['row'] for d in wanted if d['row'] not in decided]
    port = [now | {d['watch']: java[0][i][d['watch']] for d in wanted if d['row'] in decided and now.get(d['watch']) == d['port']}
            if i < len(java[0]) else now for i, now in enumerate(port)]
    drop = [i['path'] for i in ignore] + [i['path'] for i in case.get('ignore', [])]
    if 'regions' in runs['port']:  # there nobody can say whether a command worked, only whether it ran
        port, *java = [[{what: found for what, found in now.items() if what != NOTHING_DONE or 'never ran' in found.values()} for now in one] for one in (port, *java)]

    def against(a, b):
        return compare.compare(a, b, drop, tolerance)

    out = {'name': case['name'], 'wanted': [d for d in wanted if d['row'] in decided], 'java_end': summary(java[0][-1]), 'port_end': summary(port[-1])}
    said = json.dumps(java[0])
    # A running clock goes on past the script's last tick, so what is there by then can be more than expected,
    # and what was said before the world was reopened is gone.
    if running is True:  # it is read once at the end, but the robots kept what they saw and heard on the way
        said += json.dumps(runs['java'][0].get('on the way', []))
    if (not running and out['java_end'] != case.get('expect', out['java_end'])) or running != REOPEN and not all(
            text in said for text in case.get('expect_text', [])):
        return out | {'verdict': 'script wrong', 'why': 'the original did not do what the script expects'}
    if (question := refused(java[0], case.get('spoils', ()))) and not any(text in question[1] for text in case.get('expect_text', [])):
        return out | {'verdict': 'script wrong', 'why': f'the original can\'t read "{question[0]}": {question[1][:120]}'}
    never = [] if running else [kind for kind in always_no(java[0], mod) if not any(one['says'] in kind for one in case.get('never', [])) and 'nothing_left' not in case]
    if never and all_answered_no(java[0]):  # with the clock running only the end is read, and the frozen play shows that it happens
        return out | {'verdict': 'script wrong', 'why': 'every question is answered with no in the original too, so nothing of it ever happened. If that is right, say why in nothing_left'}
    if running and nothing_there(java[0][-1]) and 'nothing_left' not in case:
        return out | {'verdict': 'script wrong', 'why': 'nothing is there at the end in the original, so any mistake looks the same. If that is right, say why in nothing_left'}
    if (idle := java[0][-1].get(NOTHING_DONE)) and not (running or 'may_fail' in case):
        return out | {'verdict': 'script wrong', 'why': f'{len(idle)} commands do nothing in the original, such as "{next(iter(idle))}". If that is right, say why in may_fail'}
    if running == REOPEN and 'stop_loses' in case:
        return out | kept_on_stop(case['stop_loses']['items'], [one[-1] for one in java], port[-1])
    if never:
        return out | {'verdict': 'script wrong', 'why': f'the original never says yes to "{never[0]}"{f" and {len(never) - 1} more kinds" if never[1:] else ""}, so it tests nothing. If that is right, say why in never'}
    repeats = [against(java[0], other) for other in java[1:]]
    if running:
        chance = {path for r in repeats for path, _ in r['paths'] if '.stacks[' in path or '.around' in path}
        drop += [path.partition('[')[0] + '*' for path in chance]
        out['by_chance'] = sorted({path.partition('[')[0] for path in chance})
        drop += ['*.stacks*'] if 'stacks_by_chance' in case else []
        repeats = [against(java[0], other) for other in java[1:]]
    lost = [c for c, how in port[-1].get(NOTHING_DONE, {}).items() if how == 'never ran' and java[0][-1].get(NOTHING_DONE, {}).get(c) != how]
    if running and lost:
        return out | {'verdict': 'cannot tell', 'why': f'nobody knows whether Horizon ever ran {lost[0]!r}'}
    if 'can_not_read' not in case and '"not read"' in json.dumps(java[0][-1]) + json.dumps(port[-1]):
        return out | {'verdict': 'cannot tell', 'why': 'an item in a menu has data that our robot player can\'t read, so neither it nor what comes after it was compared. If that is known, say why in can_not_read'}
    if any(r.get('restless') for r in [*runs['java'], runs['port']] if r):
        return out | {'verdict': 'cannot tell', 'why': 'things still changed when it was read for the last time'}
    unsteady = next((r for r in repeats if r['first'] is not None), None)
    as_late = [one['readings'] for one in runs['java'] if one and 'as late as ours' in one]
    if unsteady and as_late and (on_time := against(java[0], port)['first'] is None) | any(against(one, port)['first'] is None for one in as_late):
        return out | {'verdict': 'same', 'why': 'same on every tick' if on_time else 'Java does the same when its steps come as late as ours did on this computer'}
    if unsteady:
        if 'cannot_tell' in case and any(against(one, port)['first'] is None for one in java):
            return out | {'verdict': 'same', 'why': 'Java does it in several ways, and this is one of them'}
        # What ours ends with can be another of the ways. How many there are, and all else that is never chance, can't
        if not any(against([in_all(one[-1])], [in_all(port[-1])])['first'] is None for one in java):
            return out | {'verdict': 'different', 'compare': against(java[0], port),
                          'why': f'Java differs from itself, but in none of its {len(java)} plays the same is left at the end as in ours'}
        what, one, other = (unsteady['at_first'] or [('?', '?', '?')])[0]
        return out | {'verdict': 'cannot tell', 'why': f'Java differs from itself. {what}: once {str(one)[:300]!r}, once {str(other)[:300]!r}', 'compare': unsteady, 'chance': True}
    if running is True and (slow := next((one for one in runs['java'] if one and 'later' in one), None)):
        # A slow computer is read later. What Java itself has changed by then may be as at its first reading or as at its second
        early, later = slow['readings'][-1], slow['later']
        port = [*port[:-1], {what: early[what] if what in early and what in later and against([{what: early[what]}], [{what: later[what]}])['first'] is not None
                             and against([{what: later[what]}], [{what: found}])['first'] is None else found for what, found in port[-1].items()}]
    result = against(java[0], port)
    plain = against(runs['java_plain']['readings'], runs['port_plain']['readings']) if case.get('plain', True) else NOT_PLAYED
    out |= {'compare': result, 'plain': plain}
    if result['first'] is None:
        return out | {'verdict': 'same', 'why': 'same on every tick'}
    if plain['first'] is not None and {p for p, _ in result['paths']} <= {p for p, _ in plain['paths']}:
        counted = against([in_all(java[0][-1])], [in_all(port[-1])])['first'] is None
        return out | {'verdict': 'cannot tell' if counted else 'different', 'chance': counted,
                      'why': 'the two games already differ here without the mod' + ('' if counted else ', but not in what is left at the end')}
    if not result['at_end'] and 'order_may_differ' in case:
        order = case['order_may_differ']
        if order['row'] in decided:
            return out | {'verdict': 'same end', 'why': order['why']}
        undecided.append(order['row'])
    if not result['at_end'] and case.get('cannot_tell'):  # two plays of Java can be alike by luck
        return out | {'verdict': 'cannot tell', 'why': 'on the way there it is chance in Java too, and it ends the same', 'chance': True}
    return out | {'verdict': 'different', 'why': 'the port does something else' + (
        f'. The script calls it wanted, but no decision allows it: PORT.md {", ".join(sorted(set(undecided)))}' if undecided else '')}


# A build with pauses at what regions share spends most of a long tick waiting. Horizon tells of a tick after 5 seconds, and again
# every 5 seconds, so one that is really stuck says more than this
PAUSED = re.compile(r'region \d+ near chunk \S+ has ticked for [5-9]\.\d s ')


def without_the_stops(lines, worlds):
    """The lines without those of a world where ours has to stop with an error, as `stops_because` says: that situation itself looks whether it does."""
    stops = tuple(name + end for name, world in worlds.items() if 'ours' in world.get('stops_because', {}) for end in (': ', ' ('))
    return [line for line in lines if not line.startswith(stops)]


def without_pauses(lines):
    return [line for line in lines if not PAUSED.search(line)]


def unexpected(lines, setup):
    """The lines without those the mod's log.toml expects, and the expected ones that never came. An expected line has a
    reason and a highest number: with more of them than that, all of them count. One that only comes in a `situation` can't be missed at a start."""
    if 'log' not in setup:
        return lines, []
    left, missing = list(lines), []
    for one in tomllib.loads(Path(setup['log']).read_text())['line']:
        if not (one['why'].strip() and one['most'] > 0):
            raise ScriptError(f'{one["says"]}: an expected line needs a reason and how many there are at most')
        found = [line for line in left if re.search(one['says'], line)]
        if not found:
            missing += [] if one.get('situation') else [one['says']]
        elif len(found) <= one['most']:
            left = [line for line in left if line not in found]
    return left, missing


def describe(found, limit=4):
    lines = [f'    {path}: Java {a!r}, port {b!r}' for path, a, b in found[:limit]]
    return lines + ([f'    and {len(found) - limit} more'] if len(found) > limit else [])


def report(results):
    lines = []
    for r in results:
        lines.append(f'{r["verdict"].upper():13} {r["name"]}')
        if r['verdict'] == 'same':
            continue
        ends = f' End: Java {r["java_end"]}, port {r["port_end"]}'
        lines.append(f'    {r["why"]}.' + (ends if len(ends) < 300 else ''))
        if 'known' in r:
            lines.append(f'    Expected: {r["known"]}')
        c = r.get('compare')
        if c and c['first'] is not None:
            lines.append(f'    first difference at tick {c["first"]}:')
            lines += describe(c['at_first'])
    plain = [r['name'] for r in results if r.get('plain', {}).get('first') is not None]
    if plain:
        names = ', '.join(plain) if len(plain) < 6 else f'{len(plain)} situations'
        lines.append(f'Without the mod the two games differ in: {names}')
    count = {v: sum(r['verdict'] == v for r in results) for v in dict.fromkeys(r['verdict'] for r in results)}
    lines.append(', '.join(f'{n} {v}' for v, n in count.items()) + f' of {len(results)} cases')
    return '\n'.join(lines)


def maker(setup, engine):
    def make(world, with_mod, folder):
        own = setup[engine]
        settings = {**own, 'properties': world.get('properties', {}), 'files': world.get('files', {}).get(engine, {}) if with_mod else {},
                    'packs': {k: v for k, v in world.get('packs', {}).items() if with_mod or k == 'twinlist'}}
        if engine == 'java':
            settings['mods'] = own['mods'] if with_mod else []
            return JavaServer(folder, settings)
        settings['threads'] = own.get('threads', 'off')
        settings['engine_path'] = own.get('with_mods', own['plain']) if with_mod else own['plain']
        settings['mods'] = own.get('mods', []) if with_mod else []
        return HorizonServer(folder, settings)
    return make


def same_play(old, new):
    """Whether what was recorded still says what these cases would do. A case can be left out or
    judged differently without playing it again."""
    def as_played(played):
        return {c['name']: recorded.as_played(c) for c in played.get('cases', [])}
    before, now = as_played(json.loads(json.dumps(old))), as_played(json.loads(json.dumps(new)))
    return all(before.get(name) == case for name, case in now.items()) and all(
        json.loads(json.dumps(new[k])) == old.get(k) for k in new if k not in ('cases', 'threads'))


def other_mode(case):
    """Whether a player of this situation is in creative, adventure or only watches. What friends play is survival."""
    told = [*case.get('do', []), *case.get('before', []), *(line for step in case.get('step', []) for line in step['do'])]
    return case.get('mode', 'survival') != 'survival' or any(re.search(r'\bgamemode (?!survival)', line) for line in told if isinstance(line, str))


def tool_version():
    """Changes with anything that decides what a server is told and how it is read."""
    here = Path(__file__).parent
    names = ('twin.py', 'apart.py', 'cut.py', 'recorded.py', 'players.py', 'messages.py', 'bot.py', 'rcon.py', 'servers.py', 'snbt.py', 'until.py', 'land.py', 'old_world.py')
    return hashlib.sha256(b''.join((here / name).read_bytes() for name in names)).hexdigest()


def listed(script, results, left_out, expected, decided):
    """Everything in which the port isn't like Java or isn't compared with it, for the list of all differences."""
    cases, out = {c['name']: c for c in script['case']}, []

    def add(where, what='', java='', ours='', decision=None, why='', **more):
        out.append({'where': where, 'what': str(what)[:200], 'java': str(java)[:200], 'ours': str(ours)[:200], 'decision': decision, 'why': why, **more})
    for r in results:
        case, found = cases[r['name']], r.get('compare') or {'paths': [], 'at_first': []}
        for d in r.get('wanted', ()):
            add(r['name'], d['watch'], d['java'], d['port'], decided[d['row']], d['why'])
        if r['verdict'] == 'same' and 'row' in case.get('stops_because', {}):
            add(r['name'], 'whether the server starts', 'it stops', 'it goes on', decided[case['stops_because']['row']], case['stops_because']['why'])
        if r['verdict'] == 'different':
            for path, java, ours in found['at_first'][:5]:
                add(r['name'], path, java, ours, None, r['why'])
        elif r['verdict'] == 'same end':
            for path, java, ours in found['at_first'][:1]:
                add(r['name'], path, java, ours, decided[case['order_may_differ']['row']], r['why'])
        elif r['verdict'] == 'cannot tell':
            add(r['name'], 'what is left at the end', r['java_end'], r['port_end'], why=r.get('known') or r['why'], compared=False)
        for what in r.get('by_chance', ()):
            if 'stacks_by_chance' not in case:
                add(r['name'], what, why='Java differs from itself in it, with the clock running', compared=False)
        if script['running'] and 'stacks_by_chance' in case:
            add(r['name'], 'the stacks things end up in, with the clock running', why=str(case['stacks_by_chance']), compared=False)
        for one in case.get('ignore', ()):
            add(r['name'], one['path'], why=one.get('why', ''), compared=False)
    for name, why in left_out.items():
        add(name, 'the whole situation in this way of playing', why=why, compared=False)
    for one in script.get('ignore', ()):
        add('every situation', one['path'], why=one.get('why', ''), compared=False)
    for one in expected:
        add("the server's log", one['says'], why=one['why'], compared=False)
    return out


def conclude(results, left_out, lines, quiet):
    """A whole run in one word. `fail`: something is different. `unsure`: something couldn't be
    compared and nobody wrote down why. Never `pass` while either is true, or when nothing was played."""
    known = [r for r in results if r['verdict'] == 'cannot tell' and r.get('known')]
    count = {v: sum(r['verdict'] == v for r in results) for v in dict.fromkeys(r['verdict'] for r in results)}
    good = count.get('same', 0) + count.get('same end', 0)
    if lines or count.get('different'):
        word = 'fail'
    elif quiet or not good or good + len(known) != len(results):
        word = 'unsure'
    else:
        word = 'pass'
    return {'conclusion': word, 'cases': len(results), 'same': good, 'count': count,
            'names': [*(r['name'] for r in results), *left_out],
            'different': [r['name'] for r in results if r['verdict'] == 'different'],
            'unsure': [f'{r["name"]}: {r["why"]}' for r in results
                       if r['verdict'] not in ('same', 'same end', 'different') and r not in known],
            'known': {r['name']: r['known'] for r in known}, 'left_out': left_out, 'log': lines, 'proves_nothing': quiet}


def broke_off(runs, case):
    """Whether our side of a case stopped with an error, without a sign that our server broke down: then it's trouble of this computer or of the test."""
    sides = runs['port'] if isinstance(runs['port'], list) else [runs['port']]
    return any('error' in said and 'died' not in said and 'because' not in said for said in (side.get(case['name'], {}) for side in sides))


def how_late(runs, cases, world):
    """How many ticks later than Java ours was read at most, with the clock running. A computer that is slow because of planted pauses needs
    thousands, and by then a furnace has burned out. Java then goes on for as long in the second look, and shows that too."""
    def ticks(one):
        return [said['ticks'] for c in cases if c['world'] == world and 'ticks' in (said := one.get(c['name'], {}))]
    ours = [n for one in (runs['port'] if isinstance(runs['port'], list) else [runs['port']]) for n in ticks(one)]
    late = max(ours, default=0) - min(ticks(runs['java'][0]), default=0)
    return min(LATER, -(-late // 500) * 500) if late > 100 else 0


def late_steps(runs, case):
    """When ours did each step of a situation, if that was much later than Java did it: of its plays the latest."""
    own = (runs['java'][0].get(case['name']) or {}).get('when', {})
    plays = [said['when'] for one in (runs['port'] if isinstance(runs['port'], list) else [runs['port']]) if 'when' in (said := one.get(case['name']) or {})]
    late = {max((at - own.get(tick, at) for tick, at in one.items()), default=0): one for one in plays}
    return late[max(late)] if late and LATE_STEP < max(late) <= LATER else None


def with_neighbours(cases, names, running):
    """What has to be played to play these situations again. With the clock running that's their whole batch: what stands beside them makes the
    regions join and split. With a stopped one each stands for itself, and playing its whole world took FramedBlocks five minutes each time."""
    if not running:
        return [c for c in cases if c['name'] in names]
    worlds = dict.fromkeys(c['world'] for c in cases if c['name'] in names)
    return [c for world in worlds for batch in cut.batches([c for c in cases if c['world'] == world]) if any(c['name'] in names for c in batch) for c in batch]


def second_look(script, cases, runs, unclear, java_runs, java, horizon, out, earlier):
    """Most situations are the same the first time, and then one play of each game says it all. Where ours isn't like Java, both play it
    once more: Java, because by chance it may differ from itself, and ours, to know who is to blame, see `blamed`."""
    worlds = {c['world'] for c in unclear}
    own = [c | {'late': late} if (late := how_late(runs, cases, c['world'])) else c for c in with_neighbours(cases, {c['name'] for c in unclear}, script.get('running'))]
    own = [c | {'when': when} if script.get('running') is True and (when := late_steps(runs, c)) else c for c in own]
    names = [c['name'] for c in unclear]
    print(f'Not the same the first time in {", ".join(sorted(worlds))}, so that is played once more: {", ".join(names[:5])}{f" and {len(names) - 5} more" if names[5:] else ""}', flush=True)
    sets = {f'java-{n + 1}': (java, True, out / f'java-{n + 1}' / 'second look') for n in range(1, java_runs)
            if any(c['name'] not in (runs['java'][n] if n < len(runs['java']) else {}) for c in own)}
    if script.get('running') is not True:  # with the clock running it was played several times already
        sets['again'] = horizon, True, out / 'port-again'
    said = play_sets(script, own, sets, go_on=True, recorded=earlier)
    for name, one in said.items():
        if name == 'again':
            runs['again'] = one
            for c in own:  # nothing was said the first time
                if broke_off(runs, c) and 'error' not in one.get(c['name'], {'error': ''}):
                    print(f'{c["name"]}: its first play broke off, the second one counts: {runs["port"][c["name"]]["error"][-200:]}', flush=True)
                    runs['port'][c['name']] = one[c['name']]
        else:
            number = int(name.partition('-')[2])
            while len(runs['java']) < number:
                runs['java'].append({})
            runs['java'][number - 1] = one | runs['java'][number - 1]
    play_java_again(script, own, runs['java'][:java_runs], java, out, earlier)


def judge_or_say(case, *others):
    """As `judge`. Where a game left out an answer there's nothing to compare, and the other situations still get their verdict."""
    try:
        return judge(case, *others)
    except (KeyError, IndexError, TypeError) as error:
        return {'name': case['name'], 'verdict': 'not played', 'why': f'an answer of a game is missing: {error!r}', 'java_end': None, 'port_end': None, 'wanted': []}


def blamed(result, script, case, runs, decided):
    """A verdict with who is to blame for it. Twice the same is our mod. What differed from Java once, and the other time didn't, can't be told:
    the test read at a wrong moment, or our mod has a bug that comes and goes. It never counts as good, and somebody has to look."""
    again = json.loads(json.dumps(runs.get('again', {}).get(case['name'])))
    if result['verdict'] != 'different' or not again or 'error' in again or isinstance(runs['port'], list) or 'died' in runs['port'][case['name']]:
        return result  # a server that broke down once is bad enough
    sides = {'java': [r.get(case['name']) for r in runs['java']], 'port': again, 'java_plain': runs['java_plain'].get(case['name']), 'port_plain': runs['port_plain'].get(case['name'])}
    second = judge(case, json.loads(json.dumps(sides)), script.get('ignore', []), script.get('tolerance', 0.0), script.get('running', False), decided, script.get('mod'))
    if second['verdict'] in ('same', 'same end'):
        return result | {'verdict': 'cannot tell', 'why': 'ours was different once and like Java the second time. The test reads it at a wrong moment, or our mod has '
                                                          f'a bug that comes and goes. The first time: {result["why"]}'}
    return result | {'why': f'{result["why"]}. Ours said so twice, so it\'s no chance'}


def play_java_again(script, cases, plays, java, out, earlier):
    """On a busy computer what a robot player does can reach Java a tick late. Then Java differs from itself, and nothing can be compared with it.
    So those worlds are played again with nothing beside them, all of `plays`, and only that counts. When Java then still differs,
    it's no matter of this computer. Ours is never played again: what differs there is told."""
    def differs(case):
        said = [json.loads(json.dumps(play.get(case['name']) or {})) for play in plays]
        if 'cannot_tell' in case or any('readings' not in one for one in said):
            return False
        verdict = judge(case, {'java': said, 'port': said[0], 'java_plain': said[0], 'port_plain': said[0]}, script.get('ignore', []),
                        script.get('tolerance', 0.0), script.get('running', False))
        return verdict['verdict'] == 'cannot tell' and verdict.get('chance')
    unsure = {case['name'] for case in cases if differs(case)}
    for world in dict.fromkeys(case['world'] for case in cases if case['name'] in unsure):
        some = with_neighbours([c for c in cases if c['world'] == world], unsure, script.get('running'))
        print(f'Java differed from itself in {world}, so it plays that again with nothing beside it: {", ".join(c["name"] for c in some if c["name"] in unsure)[:300]}', flush=True)
        if earlier:
            earlier.forget({world})
        with room.all_of_it():
            for number, play in enumerate(plays, 1):
                folder = out / f'java-{number}' / 'once more'
                try:
                    play |= play_world(script, some, world, java, True, folder)
                except (RuntimeError, ValueError, OSError) as error:
                    print(f'It could not: {str(error)[-300:]}', flush=True)
                    break


def there_now(folder):
    """Waits until another run, which plays meanwhile, has put its recorded sides in this folder."""
    while not (folder / 'runs.json').exists():
        if folder.with_name(f'{folder.name}.none').exists():
            raise ScriptError(f'{folder} will not come; run without --reuse')
        time.sleep(0.5)
    return folder


def run(script, setup, out, only=(), java_runs=2, reuse=None, port_runs=1, decided=None, paused=None, later=False):
    """Plays both games and judges every case. `paused` is a second build of the port, with pauses at what regions share: the port
    as it is then plays once, and that one `port_runs` times. `later`: what `reuse` names is still being played."""
    cases = [c for c in script['case'] if not only or c['name'] in only]
    if not cases:
        raise ScriptError('no case has that name')
    java, horizon = maker(setup, 'java'), maker(setup, 'horizon')
    sets = {f'java-{i + 1}': (java, True, out / f'java-{i + 1}') for i in range(java_runs)}
    # Where chance decides, two plays say too little about what Java can do
    more = [c for c in cases if 'cannot_tell' in c and not script.get('running')]
    sets |= {f'java-{java_runs + i + 1}': (java, True, out / f'java-{java_runs + i + 1}') for i in range(JAVA_MORE if more else 0)}
    sets |= {'java_plain': (java, False, out / 'java-plain'), 'port_plain': (horizon, False, out / 'port-plain')}
    slowed = maker({**setup, 'horizon': {**setup['horizon'], 'with_mods': str(paused)}}, 'horizon') if paused else horizon
    port_runs += bool(paused)
    ports = {f'port-{i + 1}' if i else 'port': (slowed if i else horizon, True, out / (f'port-{i + 1}' if i else 'port'))
             for i in range(port_runs)}
    sets |= ports
    waiting = [*ports][1:] if paused else []
    # What the recorded sides depend on: the script, the original and the plain Horizon build.
    played = {'cases': cases, 'worlds': script['worlds'], 'files': script.get('files', {}),
              'mask': script.get('mask', []), 'running': script.get('running', False),
              'java': setup['java'], 'plain': setup['horizon']['plain'],
              'threads': setup['horizon'].get('threads', 'off'), 'tool': tool_version()}
    earlier = recorded.Recorded.there(played)
    if reuse:
        late = later and play_sets(script, cases, {**ports, 'port_plain': sets['port_plain']}, go_on=True, waiting=waiting, recorded=earlier)
        old = json.loads(((there_now(reuse) if later else reuse) / 'runs.json').read_text())
        if not same_play(old.get('played', {}), played):
            raise ScriptError(f'{reuse} was played with another script or another setup; run without --reuse')
        # Java is the same however Horizon shares its work, plain Horizon isn't.
        again = {} if old['played'].get('threads') == played['threads'] else {'port_plain': sets['port_plain']}
        runs = {**old, **(late or play_sets(script, cases, ports | again, go_on=True, waiting=waiting, recorded=earlier)), 'played': played}
    else:
        runs = play_sets(script, cases, sets, go_on=True, waiting=waiting, recorded=earlier, few=[name for name in sets if re.fullmatch(r'java-\d+', name)][1:])
        runs['java'] = [runs.pop(name) for name in sets if re.fullmatch(r'java-\d+', name)]
        runs['played'] = played
    if port_runs > 1:
        runs['port'] = [runs.pop(name) for name in ports]

    def judged():
        """The same whether just played or read back with `reuse`."""
        sides = {k: v for k, v in json.loads(json.dumps(runs)).items() if k not in ('played', 'again')}
        return [judge_or_say(case, {k: [r.get(case['name']) for r in v] if isinstance(v, list) else v.get(case['name']) for k, v in sides.items()},
                      script.get('ignore', []), script.get('tolerance', 0.0), script.get('running', False), decided, script.get('mod')) for case in cases]
    results = judged()
    if unclear := [c for r, c in zip(results, cases) if r['verdict'] == 'different' or r['verdict'] == 'cannot tell' and 'cannot_tell' not in c or broke_off(runs, c)]:
        second_look(script, cases, runs, unclear, java_runs, java, horizon, out, earlier)
        results = [blamed(r, script, c, runs, decided) for r, c in zip(judged(), cases)]
    if any('error' in case and 'because' not in case for side in ('java', 'java_plain', 'port_plain')
           for one in (runs[side] if side == 'java' else [runs[side]]) for case in one.values()):
        runs['played'] = {}  # so that nobody reuses it
    (out / 'runs.json').write_text(json.dumps(runs))
    # The reason in the script is about chance and what the games do by themselves, so it excuses nothing else
    results = [r | ({'known': c['cannot_tell']} if 'cannot_tell' in c and r.get('chance') else {}) for r, c in zip(results, cases)]
    if earlier:
        earlier.forget({c['world'] for r, c in zip(results, cases) if r['verdict'] not in ('same', 'same end', 'not played') and not r.get('known')})
    return results


def caught(script, case, runs, broken):
    """Whether one case notices a broken build, compared with a sound run of the same game."""
    drop = [i['path'] for i in script.get('ignore', [])] + [i['path'] for i in case.get('ignore', [])]
    result = compare.compare(runs['readings'], broken['readings'], drop, script.get('tolerance', 0.0))
    return bool(result['at_end'] if 'order_may_differ' in case else result['paths']), result


def noticed_with_threads(script, case, runs):
    """Whether a case notices a mistake with several threads. A difference that the script writes down is there without the mistake too, so it's no sign."""
    known = {d['row']: 'known' for d in case.get('on_purpose', [])}
    return judge(case, runs, script.get('ignore', []), script.get('tolerance', 0.0), True, known, script.get('mod'))['verdict'] == 'different'


def again_and_again(cases, plays):
    """The same cases with a number behind their names, round after round, until there are `plays`. The first ones stand
    where they always do, the others on new ground after them."""
    rounds, free = -(-plays // len(cases)), max(case['slot'] for case in cases) + 1
    return [{**case, 'name': f'{case["name"]} #{n + 1}', 'slot': free + (n - 1) * len(cases) + i if n else case['slot']}
            for n in range(rounds) for i, case in enumerate(cases)]


def run_breaks(script, plan, setup, reference, out, only=(), every_world=False, at_once=5):
    """Plays the script on builds broken on purpose and says which breaks nobody noticed.

    A break of the original is compared with the sound original, a break of the port with the sound
    port. A break is done with at the first world that notices it, unless `every_world`, so only one
    that nobody notices costs a full run. A case marked `order_may_differ` only counts what is still different at the end, because
    that is all it would report in a real run.

    With several threads a mistake shows by chance. So it gets the pauses of shared.py, as in the check. The situations that can
    notice it (`by`, or all of the worlds in `try`) are played PLAYS times each, and what counts is how often it showed. After that comes the whole
    script once, if it never did. A mistake that still doesn't show isn't proven to be harmless or impossible."""
    sound = json.loads((reference / 'runs.json').read_text())
    building = threading.Lock()  # one build already uses every core
    running = script.get('running', False)

    def notices(case, broken):
        name = case['name'].rpartition(' #')[0] or case['name'] if running else case['name']
        if not running:
            return caught(script, case, (sound['java'][0] if broken['side'] == 'java' else sound['port'])[case['name']],
                          broken[case['name']])[0]
        runs = {'java': [r[name] for r in sound['java'] if name in r], 'port': broken[case['name']],
                'java_plain': sound['java_plain'].get(name), 'port_plain': sound['port_plain'].get(name)}
        return noticed_with_threads(script, case, runs)

    def attempt(number, item):
        begin = time.time()
        engine, folder = item['side'], out / f'{number:02}'
        entry = {'name': item['name'], 'side': engine, 'noticed': [], 'error': None, 'plays': 0}

        def play_broken(cases, place):
            """The names of the cases that notice it."""
            try:
                broken = play_all(script, cases, maker(built, engine), True, place)
                found = [c['name'] for c in cases if notices(c, {**broken, 'side': engine})]
            except (ServerError, RconError, OSError) as error:  # such as players thrown out because their region died, or all of it
                died = broke_down(place)
                if not running or not died and 'threw out' not in str(error):
                    raise
                found = [f'{cases[0]["world"]}: {line[:200]}' for line in died[:1] or [str(error)]]
            if running:
                found += [f'log: {line[:200]}' for line in unexpected(without_pauses(new_complaints(place, reference / 'port-plain', reference / 'java-1')), setup)[0]]
            return found

        try:
            with building:
                begin = time.time()  # not while it waits for the others
                built = breaks.build(item, setup, folder / 'build')
            likely = item.get('try', [])  # only the order: a break nobody notices still plays them all
            if running:
                able = [c for c in script['case'] if (c['name'] in item['by'] if 'by' in item else c['world'] in likely)]
                if not able:
                    raise ScriptError('no situation of that name or world is played with regions')
                entry['noticed'] = play_broken(again_and_again(able, PLAYS * len(able)), folder / 'again')
                entry['plays'], entry['situations'] = PLAYS * len(able), len(able)
            for world in sorted(script['worlds'], key=lambda name: name not in likely):
                cases = [c for c in script['case'] if c['world'] == world]
                if cases and (every_world or not entry['noticed']):
                    entry['noticed'] += play_broken(cases, folder / 'once')
        except (ServerError, ScriptError, RconError, OSError, breaks.BuildError) as error:
            entry['error'] = str(error)[-1500:]
        shutil.rmtree(folder / 'build', ignore_errors=True)  # a built game is over a gigabyte
        state = 'ERROR' if entry['error'] else 'caught' if entry['noticed'] else 'NOT PROVEN' if running else 'MISSED'
        often = f' of {entry["plays"]} plays' if running else ' cases'
        print(f'{state:10} {item["name"]} ({engine}): {len(entry["noticed"])}{often}', flush=True)
        entry['took'] = round(time.time() - begin)
        return entry

    chosen = [(i + 1, b) for i, b in enumerate(plan['break'])
              if (b['name'] in only if only else b.get('threads', False) == running)]
    with ThreadPoolExecutor(at_once) as pool:
        results = list(pool.map(lambda b: attempt(*b), chosen))
    ran = [r for r in results if not r['error']]
    print(f'{sum(bool(r["noticed"]) for r in ran)} of {len(ran)} breaks caught, '
          f'{len(results) - len(ran)} could not be tried')
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest='action', required=True)
    play = sub.add_parser('run')
    play.add_argument('script', type=Path)
    play.add_argument('--setup', type=Path, required=True)
    play.add_argument('--out', type=Path, required=True)
    play.add_argument('--only', action='append', default=[])
    play.add_argument('--world', action='append', default=[], help='only the situations of this world, or of a part of it such as "flat (2 of 3)"')
    play.add_argument('--java-runs', type=int, default=2)
    play.add_argument('--threads', choices=THREADS, default='off', help="how Horizon's servers share the work")
    play.add_argument('--reuse', type=Path, help='an earlier --out folder: play only the port again')
    play.add_argument('--later', action='store_true', help='with --reuse: another run is still playing it, so play the port meanwhile')
    play.add_argument('--running', action='store_true',
                      help='leave the clock running, with players far apart (--threads regions always does)')
    play.add_argument('--reopen', action='store_true',
                      help='save, stop and start both servers halfway through every case, and compare the end')
    play.add_argument('--port-runs', type=int, help='how often the port plays: 1, or 3 with the clock running')
    play.add_argument('--paused', type=Path, help='a game with the port and pauses at what regions share, see shared.py: it plays as often as --port-runs, and the port as it is once')
    play.add_argument('--decided', action='append', default=[], metavar='ROW=CODE',
                      help='a row of PORT.md that the owner allows to differ, and the decision that says so')
    test = sub.add_parser('breaks')
    test.add_argument('script', type=Path)
    test.add_argument('plan', type=Path)
    test.add_argument('--setup', type=Path, required=True)
    test.add_argument('--reference', type=Path, required=True, help='the --out folder of a sound run')
    test.add_argument('--out', type=Path, required=True)
    test.add_argument('--only', action='append', default=[])
    test.add_argument('--threads', choices=('off', 'regions'), default='off',
                      help='regions: the breaks marked `threads = true`, with pauses at what regions share; --reference was played that way too')
    test.add_argument('--world', action='append', default=[], help='only this world, when --reference has no other. A break nobody notices there is told as missed')
    test.add_argument('--every-world', action='store_true', help='count all cases that notice a break')
    args = parser.parse_args()
    if args.action == 'breaks':
        out = args.out.resolve()
        out.mkdir(parents=True)
        script, setup = load_script(args.script), tomllib.loads(args.setup.read_text())
        script['running'], setup['horizon']['threads'] = args.threads == 'regions', args.threads
        script['case'] = [c for c in script['case'] if args.threads not in c.get('not_with', {}) and (not args.world or c['world'] in args.world)]
        results = run_breaks(script, tomllib.loads(args.plan.read_text()), setup, args.reference, out, args.only,
                             args.every_world, **({'at_once': 2} if script['running'] else {}))
        (out / 'breaks.json').write_text(json.dumps(results, indent=1))
        return 1 if any(not r['noticed'] and not r['error'] for r in results) else 2 if any(r['error'] for r in results) else 0
    if args.java_runs < 2:
        parser.error('Java has to be compared with itself: --java-runs 2 or more')
    out = args.out.resolve()
    out.mkdir(parents=True)
    setup = tomllib.loads(args.setup.read_text())
    setup['horizon']['threads'] = args.threads
    if not {'with_mods', 'mods'} & set(setup['horizon']):
        setup['horizon']['with_mods'] = breaks.export(setup['horizon'], out / 'build')
    script = load_script(args.script)
    # Horizon has regions only while its clock runs
    how = REOPEN if args.reopen else args.threads
    left_out = {c['name']: c['not_with'][how] for c in script['case'] if how in c.get('not_with', {})}
    script['running'] = REOPEN if args.reopen else args.running or args.threads == 'regions'
    if args.world:
        parts = [cut.read(name) for name in args.world]
        if unknown := {world for world, *_ in parts} - set(script['worlds']):
            parser.error(f'no such world: {", ".join(sorted(unknown))}')
        try:
            script['case'] = [c for world, part, of in parts for c in cut.cut([c for c in script['case'] if c['world'] == world], part, of, script['running'] is True)]
        except ValueError as error:
            parser.error(str(error))
        asked = list(dict.fromkeys(world for world, *_ in parts))  # they begin in the order they're asked for
        script['worlds'] = {world: script['worlds'][world] for world in [*asked, *(w for w in script['worlds'] if w not in asked)]}
    left_out = {c['name']: left_out[c['name']] for c in script['case'] if c['name'] in left_out}
    script['case'] = [c for c in script['case'] if c['name'] not in left_out]
    if args.reopen and (args.running or args.threads != 'off'):
        parser.error('--reopen plays with the clock stopped, on one thread')
    decided = dict(one.split('=', 1) for one in args.decided)
    if args.world and left_out and not script['case']:  # each has its written reason, so there's nothing to say about our mod
        (out / 'result.json').write_text('[]')
        (out / 'summary.json').write_text(json.dumps(conclude([], left_out, [], []) | {'conclusion': 'pass', 'listed': listed(script, [], left_out, [], decided)}, indent=1))
        print('\n'.join(f'NOT PLAYED    {name}: {why}' for name, why in left_out.items()))
        return 0
    results = run(script, setup, out, args.only, args.java_runs, args.reuse,
                  args.port_runs or (script.get('port_runs', PORT_RUNS) if script['running'] is True else 1), decided, args.paused and args.paused.resolve(), args.later)
    (out / 'result.json').write_text(json.dumps(results, indent=1))
    print(report(results))
    for name, why in left_out.items():
        print(f'NOT PLAYED    {name}: {why}')
    plain, java = (out if (out / side).exists() else args.reuse.resolve() for side in ('port-plain', 'java-1'))
    lines = sorted({line for port in out.glob('port*') if port.name != 'port-plain'
                    for line in (without_pauses if args.paused and port.name != 'port' else list)(new_complaints(port, plain / 'port-plain', java / 'java-1'))})
    lines = without_the_stops(lines, script['worlds'])
    # What a script spoils itself is complained about in each game's own words
    lines = [line for line in unexpected(lines, setup)[0] if not any(name in line for name in script.get('spoils', [])) and not any(re.search(one['says'], line) for one in script.get('complains', []))]
    quiet = []
    if args.threads == 'regions':
        for log in sorted(out.glob('port*/*/twin-server.log')):
            split, joined = moved(log.read_text(errors='replace'))
            print(f'{log.parent.relative_to(out)}: regions split {split} times and joined {joined} times')
            stops = 'ours' in script['worlds'].get(world_of(script, log.parent.name), {}).get('stops_because', {})
            if not (split and joined) and not stops and not log.is_relative_to(out / 'port-plain'):
                quiet.append(str(log.parent.relative_to(out)))
        if quiet:
            print(f'PROVES NOTHING about threads: no regions split and joined in {", ".join(quiet)}')
    print('\n'.join(['The log complains only with the port:', *(f'    {line}' for line in lines)] if lines
                    else ['Nothing new in the log with the port']))
    expected = tomllib.loads(Path(setup['log']).read_text())['line'] if 'log' in setup else []
    whole = conclude(results, left_out, lines, quiet) | {'listed': listed(script, results, left_out, expected, decided)}
    (out / 'summary.json').write_text(json.dumps(whole, indent=1))
    return {'pass': 0, 'fail': 1, 'unsure': 2}[whole['conclusion']]


if __name__ == '__main__':
    end_together()
    sys.exit(main())
