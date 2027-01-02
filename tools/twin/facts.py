#!/usr/bin/env python3
"""Compares what both games know about every block, item and recipe of a mod: hardness, light, sounds, shape, tags,
components, ingredients, cooking times, the recipe book's tab and so on. And every text in every language, and every sound.

    facts.py MOD_ID --setup SETUP.toml --package MOD.hmod --out FOLDER [--known KNOWN.toml] [--decided B1=D1]

A small mod (facts/Facts.java) writes down what the running original knows. Horizon keeps the same in tables of its own.
Minecraft 26.4.1 changed things too, so every difference is held against Minecraft's own blocks, items and recipes: when
nine of ten of those that had the old value have the new one, it's Minecraft's change and not ours. What is then left is a
mistake, or stands in KNOWN.toml with its reason. That alone lets nothing pass: `row` names the row of the mod's PORT.md,
and only a decision of the owner about that row does (`--decided ROW=CODE`, which checks.py takes from the decisions):

    [[different]]
    fact = "sound_break"            as in the report
    ids = "mymod:compressed_*"      which things, `*` for any
    java = "...", port = "..."      exactly these values; leave one out for any
    row = "B1"
    why = "..."

Some things are the same in the game while the tables differ, because a port does them in its code. Then `shown_by` names the
situation of twin.toml next to it that plays exactly this, or the test of own.toml, and no decision is needed. Without one it counts as different.

Ends with 0, with 1 when something differs, with 2 when a side didn't answer, and with 3 when the mod has none of these.

A text only counts as missing in ours when it can be seen: the name of a block or item that neither game has, because it
belongs to another mod, is left out.
"""
import argparse
import collections
import hashlib
import json
import re
import subprocess
import sys
import time
import tomllib
import zipfile
from fnmatch import fnmatchcase
from pathlib import Path

from servers import ServerError, end_together
from twin import maker

HERE = Path(__file__).parent
NONE = '(nothing)'
MOSTLY = 0.9
NO_RECIPE = "Can't find element"
# Horizon's name for what Facts.java calls it, in its table gameplay-facts.json
SAME_NAME = ('hardness', 'explosion_resistance', 'emission', 'dampening', 'requires_tool', 'random_ticks', 'friction', 'speed_factor',
             'jump_factor', 'map_color', 'can_occlude', 'solid_render', 'skylight_down', 'ignited_by_lava', 'push', 'replaceable',
             'full_collision', 'block_entity')
SOUNDS = ('break', 'step', 'place', 'hit', 'fall')
# The tab of the recipe book Horizon puts a recipe in: crates/horizon-client/src/recipe_book.rs, `Book::build`
CRAFTING_TABS = {'building': 'crafting_building_blocks', 'redstone': 'crafting_redstone', 'equipment': 'crafting_equipment'}
COOKING_TABS = {'smelting': {'food': 'furnace_food', 'blocks': 'furnace_blocks', '': 'furnace_misc'},
                'blasting': {'blocks': 'blast_furnace_blocks', '': 'blast_furnace_misc'}, 'smoking': {'': 'smoker_food'},
                'campfire_cooking': {'': 'campfire'}, 'stonecutting': {'': 'stonecutter'},
                'smithing_transform': {'': 'smithing'}, 'smithing_trim': {'': 'smithing'}}
WHOLE = 'the whole language'
SILENT = {'id': 'minecraft:intentionally_empty'}


class NothingThere(RuntimeError):
    pass


def helper(setup, folder):
    """Compiles facts/Facts.java into a mod for the original's server."""
    own, classes = setup['java'], folder / 'classes'
    home = Path(own['home'])
    # An old library inside another one has the same names, so the real one goes first
    jars = sorted(home.glob('libraries/**/*.jar'), key=lambda p: (not p.name.startswith('gson-'), str(p)))
    done = subprocess.run([str(Path(own['java']).with_name('javac')), '-proc:none', '-nowarn', '-d', str(classes), '-cp',
                           ':'.join(map(str, [*jars, *home.glob('versions/**/*.jar')])), str(HERE / 'facts/Facts.java')],
                          capture_output=True, text=True)
    if done.returncode:
        raise NothingThere(f'Facts.java does not compile:\n{done.stderr[-2000:]}')
    jar = folder / 'twinfacts.jar'
    with zipfile.ZipFile(jar, 'w') as out:
        for file in classes.rglob('*.class'):
            out.write(file, file.relative_to(classes))
        out.write(HERE / 'facts/neoforge.mods.toml', 'META-INF/neoforge.mods.toml')
    return str(jar)


def ask_java(setup, mod, out):
    setup = {**setup, 'java': {**setup['java'], 'mods': [*setup['java']['mods'], helper(setup, out)]}}
    folder = out / 'java'
    with maker(setup, 'java')({'files': {'java': {'facts-of.txt': mod}}}, True, folder) as server:
        file, deadline = folder / 'facts.jsonl', time.time() + 120
        while not (file.exists() and '"kind":"end"' in file.read_text()):
            if time.time() > deadline:
                raise NothingThere(f'the original never wrote its facts:\n{server.log_text()[-1500:]}')
            time.sleep(0.5)
    found = {'block': {}, 'item': {}, 'recipe': {}, 'tab': {}}
    for line in file.read_text().splitlines():
        fact = json.loads(line)
        if fact['kind'] != 'end':
            found[fact['kind']][name_of(fact['id'], fact.get('state', {}))] = fact
    return found


def name_of(name, state):
    return name + (f'[{",".join(f"{k}={v}" for k, v in sorted(state.items()))}]' if state else '')


def tag_members(tables):
    """{thing: its tags} from {tag: the text of its file}, with the tags inside tags."""
    lists = {}
    for tag, text in tables.items():
        values = json.loads(text)['values'] if isinstance(text, str) else text.get('values', text) if isinstance(text, dict) else text
        lists[tag] = [v['id'] if isinstance(v, dict) else v for v in values]

    def inside(tag, seen=()):
        for value in lists.get(tag, []):
            if not value.startswith('#'):
                yield value
            elif value[1:] not in seen:
                yield from inside(value[1:], (*seen, tag))
    out = collections.defaultdict(set)
    for tag in lists:
        for thing in inside(tag):
            out[thing].add(tag)
    return out, set(lists)


def item_tags(data):
    """Every item tag of a folder of data, as {tag: what its file says}."""
    return {f'{space.name}:{file.relative_to(space / "tags/item").as_posix()[:-5]}': json.loads(file.read_text())
            for space in data.iterdir() for file in (space / 'tags/item').rglob('*.json')}


def burn_time(data, package, name):
    """Ticks an item burns. Horizon keeps it as the name of a small sum: so much, divided by how fast the furnace is."""
    if not isinstance(name, str):
        return name
    space, _, path = name.partition(':')
    file = f'{space}/context_int_provider/{path}.json'
    if (data / file).exists():
        text = (data / file).read_text()
    else:  # a mod's own is only read when a world opens
        with zipfile.ZipFile(package) as inside:
            text = inside.read(f'data/{file}')
    sum_ = json.loads(text)
    return sum_['left'] if isinstance(sum_, dict) and sum_.get('type') == 'minecraft:div' else json.dumps(sum_)


def ask_horizon(setup, mod, recipes, package, out, java_blocks):
    """The tables Horizon made with the port in it, and which of the named recipes it has."""
    folder = out / 'port'
    with maker(setup, 'horizon')({}, True, folder) as server:
        # The console can only say whether there is a recipe of that name
        has = {name for name in recipes if NO_RECIPE not in server.run(f'recipe give @a {name}')}
        if recipes and NO_RECIPE not in server.run(f'recipe give @a {mod}:twin_not_there'):
            raise NothingThere("Horizon doesn't say any more when a recipe is unknown")
        found, tags = read_tables(folder, mod, package)
        late = tags_of_the_world(server.run, java_blocks, found['block'], mod)
    return found, tags | late, has


def tags_of_the_world(run, java, ours, mod):
    """A mod can hand over a tag when a world opens, and then Horizon's tables don't have it yet. So for each tag that only
    Java's blocks have, the block is put down and the open world is asked. Adds the tags it finds, and returns them."""
    missing = {(fact['id'], tag) for name, fact in java.items() if name in ours and fact['id'].startswith(f'{mod}:')
               for tag in fact.get('tags', ()) if tag not in ours[name]['tags']}
    if not missing:
        return set()
    run('forceload add 0 0')
    there = set()
    for block, tag in sorted(missing):
        run('setblock 0 100 0 air')
        run(f'setblock 0 100 0 {block}')
        asked = [run(f'execute if block 0 100 0 {what}') for what in (block, f'#{tag}')]
        there |= {(block, tag)} if all('passed' in answer for answer in asked) else set()
    for fact in ours.values():
        fact['tags'] = sorted({*fact['tags'], *(tag for block, tag in there if block == fact['id'])})
    return {tag for _, tag in there}


def read_tables(folder, mod, package):
    """What Horizon made of all blocks and items, and the names of all their tags."""
    made = [p for p in folder.glob('.horizon-cache/mod-content/*') if (p / 'facts.json').exists()]
    if len(made) != 1:
        raise NothingThere(f'{len(made)} folders with tables in .horizon-cache/mod-content')
    read = lambda name: json.loads((made[0] / name).read_text())  # noqa: E731
    states, behaviours = read('facts.json'), read('block-behaviours.json')['states']
    found, defaults = {'block': {}, 'item': {}, 'recipe': {}}, states['defaults']
    tags, known_tags = tag_members(read('block-tags.json'))
    for i, (row, told) in enumerate(zip(states['states'], read('gameplay-facts.json')['states'])):
        name, state = row[0], row[4].get('properties', {}) if isinstance(row[4], dict) else {}
        if not name.startswith(f'{mod}:') and defaults[name] != i:
            continue
        fact = {'id': name, 'default': defaults[name] == i, 'outline': told['outline'], 'instrument': behaviours[i][8],
                'tags': sorted(tags.get(name, ())), **{k: told.get(k, NONE) for k in SAME_NAME}}
        sound = told['sound']
        fact |= {f'sound_{k}': (sound[k] or SILENT)['id'] for k in SOUNDS}
        fact |= {'sound_volume': sound['volume'], 'sound_pitch': sound['pitch']}
        found['block'][name_of(name, state)] = fact
    tags, of_items = tag_members(item_tags(made[0] / 'data'))
    for name, parts in read('items.json').items():
        fuel, compost = parts.pop('minecraft:cooking_fuel', None), parts.pop('minecraft:compostable', None)
        found['item'][name] = {'id': name, 'components': parts, 'tags': sorted(tags.get(name, ())),
                               'burn_time': burn_time(made[0] / 'data', package, fuel['burn_time']) if fuel else 0,
                               'compost': compost['layers'] if compost else -1}
    return found, known_tags | of_items


def package_recipes(package, mod):
    with zipfile.ZipFile(package) as inside:
        head = f'data/{mod}/recipe/'
        return {f'{mod}:{n[len(head):-5]}': json.loads(inside.read(n)) for n in inside.namelist()
                if n.startswith(head) and n.endswith('.json')}


def tab(recipe):
    """The tab of the recipe book this recipe is under in Horizon, or NONE when nobody knows."""
    kind, category = recipe.get('type', '').removeprefix('minecraft:'), recipe.get('category', '')
    if kind.startswith('crafting_'):
        return f'minecraft:{CRAFTING_TABS.get(category, "crafting_misc")}'
    tabs = COOKING_TABS.get(kind)
    return f'minecraft:{tabs.get(category, tabs[""])}' if tabs else NONE


def languages(archive):
    """{language: {key: text}} of a mod's file. Minecraft only reads the files directly in `lang`, not in a folder there."""
    found = {}
    with zipfile.ZipFile(archive) as inside:
        for name in inside.namelist():
            if said := re.fullmatch(r'assets/[^/]+/lang/([^/]+)\.json', name):
                try:
                    texts = json.loads(inside.read(name).decode('utf-8-sig'))
                except ValueError:  # a broken file: the game writes a warning and goes on without it, in both games
                    continue
                found.setdefault(said[1], {}).update(texts)
    return found


def sounds_of(archive):
    """{sound: {what: value}} of a mod's file: what sounds.json says, with the values that Minecraft takes where none is written, and
    what each recording is, so that a wrong, a missing and a changed one all show."""
    found = {}
    with zipfile.ZipFile(archive) as inside:
        names = set(inside.namelist())
        for name in names:
            if not (said := re.fullmatch(r'assets/([^/]+)/sounds\.json', name)):
                continue
            try:
                told = json.loads(inside.read(name).decode('utf-8-sig'))
            except ValueError:  # the game goes on without it
                continue
            for sound, about in told.items():
                fact = {'subtitle': about.get('subtitle'), 'replace': about.get('replace', False)}
                for number, one in enumerate(about.get('sounds', ()), 1):
                    one = {'name': one} if isinstance(one, str) else one
                    place, _, path = one['name'].rpartition(':')
                    file = f'assets/{place or "minecraft"}/sounds/{path}.ogg'
                    whole = {'volume': 1.0, 'pitch': 1.0, 'weight': 1, 'type': 'file', 'stream': False, 'preload': False, 'attenuation_distance': 16} | one
                    whole['name'] = f'{place or "minecraft"}:{path}'
                    if whole['type'] in ('file', 'sound') and place not in ('', 'minecraft'):
                        whole['recording'] = hashlib.sha256(inside.read(file)).hexdigest()[:12] if file in names else 'not there'
                    fact |= {f'{number} {k}': float(v) if k in ('volume', 'pitch') and isinstance(v, (int, float)) else v for k, v in whole.items()}
                found[f'{said[1]}:{sound}'] = fact
    return found


def compare_sounds(java, port):
    """What differs: {('sound', what, Java's, ours): [sounds]}."""
    wrong = collections.defaultdict(list)
    for sound in sorted(java.keys() | port.keys()):
        if sound not in java or sound not in port:
            wrong['sound', 'the whole sound', sound in java, sound in port].append(sound)
            continue
        for what in sorted(java[sound].keys() | port[sound].keys()):
            theirs, ours = java[sound].get(what), port[sound].get(what)
            if theirs != ours:
                wrong['sound', what, NONE if theirs is None else theirs, NONE if ours is None else ours].append(sound)
    return wrong


def tabs_of(package):
    """{tab: {title, icon, items}} that the port's file adds to the creative inventory, as Facts.java tells those of the original."""
    def stack(one):
        return {'id': one, 'components': {}} if isinstance(one, str) else {'id': one['id'], 'components': one.get('components', {})}
    found = {}
    with zipfile.ZipFile(package) as inside:
        for name in inside.namelist():
            if said := re.fullmatch(r'data/([^/]+)/horizon/creative_tab/(.+)\.json', name):
                tab = json.loads(inside.read(name))
                found[f'{said[1]}:{said[2]}'] = {'title': tab['title'], 'icon': stack(tab['icon']), 'items': [stack(one) for one in tab['items']]}
    return found


def compare_tabs(java, port, mod, things, noted):
    """What differs. Ours puts something in Minecraft's own tabs only while the game's window runs, so the pictures look at those: `noted`
    {tab: how many items}, `minecrafts_tabs` of ordinary/MOD.toml, tells them where, and has to be what the original does. Tabs belong together by their title: a player never sees another name.
    An item that our game doesn't know isn't shown there. `things` are the names of all that either game has."""
    def words(stack):
        return stack['id'] + (json.dumps(stack['components'], sort_keys=True) if stack['components'] else '')
    wrong, minecrafts = collections.defaultdict(list), {n: f for n, f in java.items() if n.startswith('minecraft:')}
    for name in sorted(minecrafts.keys() | noted.keys()):
        there = minecrafts.get(name, {'items': [], 'last': 0})
        if (many := len(there['items'])) != noted.get(name, 0):
            wrong['tab', f'items in {name}, which ordinary/{mod}.toml has to say as minecrafts_tabs', many, noted.get(name, 0)].append(name)
        if many != there['last']:
            wrong['tab', 'not the last ones of the tab, and no check looks at that yet', many, there['last']].append(name)
    theirs, ours = ({f['title']: f for n, f in side.items() if not n.startswith('minecraft:')} for side in (java, port))
    for title in sorted(theirs.keys() | ours.keys()):
        if title not in theirs or title not in ours:
            wrong['tab', 'the whole tab', title in theirs, title in ours].append(title)
            continue
        if (a := words(theirs[title]['icon'])) != (b := words(ours[title]['icon'])):
            wrong['tab', 'icon', a, b].append(title)
        a, b = ([words(one) for one in side[title]['items'] if not one['id'].startswith(f'{mod}:') or one['id'] in things] for side in (theirs, ours))
        for item in sorted(set(a) | set(b)):
            if a.count(item) != b.count(item):
                wrong['tab', f'how often in {title}', a.count(item), b.count(item)].append(item)
        if a != b and sorted(a) == sorted(b):
            at = next(n for n, (x, y) in enumerate(zip(a, b)) if x != y)
            wrong['tab', f'place {at + 1}', a[at], b[at]].append(title)
    return wrong


def jars_of(jars, mod):
    """The files of the original itself among all that are played with it."""
    own = []
    for jar in map(Path, jars):
        with zipfile.ZipFile(jar) as inside:
            if 'META-INF/neoforge.mods.toml' in inside.namelist():
                about = tomllib.loads(inside.read('META-INF/neoforge.mods.toml').decode('utf-8-sig'))
                own += [jar] if any(one.get('modId') == mod for one in about.get('mods', ())) else []
    if not own:
        raise NothingThere(f'none of the original\'s files says that it is {mod}')
    return own


def compare_texts(java, port, mod, things):
    """(what differs, how many texts nobody can see): {('text', key, Java's, ours): [languages]}, and a language that only
    one side has as a whole. `things` are the names of all blocks and items that either game has."""
    wrong, unseen = collections.defaultdict(list), 0
    for language in sorted(java.keys() | port.keys()):
        if language not in java or language not in port:
            wrong['text', WHOLE, language in java, language in port].append(language)
            continue
        ours, theirs = port[language], java[language]
        for key in sorted(theirs.keys() | ours.keys()):
            if theirs.get(key) == ours.get(key):
                continue
            named = re.match(rf'(?:block|item)\.{re.escape(mod)}\.([^.]+)', key)
            if key not in ours and named and f'{mod}:{named[1]}' not in things:
                unseen += 1
            else:
                wrong['text', key, theirs.get(key, NONE), ours.get(key, NONE)].append(language)
    return wrong, unseen


def plain_recipes(setup):
    """Minecraft's own recipes in Horizon's version of it, to tell what 26.4.1 changed."""
    folder = Path(setup['horizon']['resources']) / 'data/minecraft/recipe'
    return {f'minecraft:{p.relative_to(folder).as_posix()[:-5]}': json.loads(p.read_text()) for p in folder.rglob('*.json')}


def flat(value, path=''):
    """Nested data as {path: value}, with lists that have no order sorted."""
    if isinstance(value, dict):
        out = {}
        for key, inside in value.items():
            out |= flat(inside, f'{path}.{key}' if path else key)
        return out or {path: '{}'}
    if isinstance(value, list) and value and all(isinstance(v, list) for v in value):
        return {path: json.dumps(sorted(value))}
    return {path: value if not isinstance(value, list) else json.dumps(value)}


def simple(fact, shared_tags):
    """One thing's facts as {name: value}, numbers rounded. Each tag is a fact of its own."""
    out = {k: v for k, v in flat({k: v for k, v in fact.items() if k not in ('id', 'kind', 'state', 'tags', 'collision')}).items()}
    out |= {f'tag {tag}': True for tag in fact.get('tags', ()) if tag in shared_tags}
    return {k: round(float(v), 4) if isinstance(v, (int, float)) and not isinstance(v, bool) else v for k, v in out.items()}


def differences(java, port):
    """{(fact, Java's value, the port's)} for one thing."""
    return {(key, java.get(key, NONE), port.get(key, NONE)) for key in java.keys() | port.keys() if java.get(key, NONE) != port.get(key, NONE)}


def minecrafts_changes(java, port):
    """The changes nine of ten of Minecraft's own things went through: {(fact, old): new}."""
    seen = collections.defaultdict(collections.Counter)
    for name in java.keys() & port.keys():
        a, b = java[name], port[name]
        for key in a.keys() | b.keys():
            seen[key, a.get(key, NONE)][b.get(key, NONE)] += 1
    out = {}
    for key, counts in seen.items():
        (new, times), = counts.most_common(1)
        if new != key[1] and times >= MOSTLY * sum(counts.values()):
            out[key] = new
    return out


def compare(java, port, mod, shared_tags):
    """(what differs, what is Minecraft's own change), each {(kind, fact, Java's value, the port's): [names]}.
    A fact that 26.1.2 doesn't have at all can't differ. When ours has the one most of Minecraft's things have, it
    counts as Minecraft's change, and else it is shown to be looked at. A port that kept a number Minecraft moved away
    from differs too: a blast furnace recipe with the old number cooks twice as fast now."""
    wrong, changed = collections.defaultdict(list), collections.defaultdict(list)
    for kind in java:
        sides = [{n: simple(f, shared_tags) for n, f in side[kind].items()} for side in (java, port)]
        own = [{n: f for n, f in side.items() if n.startswith(f'{mod}:')} for side in sides]
        base = [{n: f for n, f in side.items() if n.startswith('minecraft:')} for side in sides]
        moved = minecrafts_changes(*base)
        old, usual = {key for f in base[0].values() for key in f}, collections.defaultdict(collections.Counter)
        for facts in base[1].values():
            for key, value in facts.items():
                usual[key][value] += 1
        moved |= {(key, NONE): counts.most_common(1)[0][0] for key, counts in usual.items() if key not in old}
        for name in sorted(own[0].keys() | own[1].keys()):
            if name not in own[0] or name not in own[1]:
                wrong[kind, 'is there', name in own[0], name in own[1]].append(name)
                continue
            java_has, port_has = own[0][name], own[1][name]
            for key, a, b in differences(java_has, port_has):
                (changed if moved.get((key, a), a) == b else wrong)[kind, key, a, b].append(name)
            for key, value in java_has.items():
                if port_has.get(key, NONE) == value and isinstance(moved.get((key, value)), float) and isinstance(value, float):
                    wrong[kind, f'{key} (Minecraft 26.4.1 has {moved[key, value]!r} now)', value, value].append(name)
    return wrong, changed


def split_known(wrong, known, decided, situations=()):
    """Takes out what KNOWN.toml explains and a decision of the owner allows. A row that explains nothing any more is an
    error of its own. Also gives every difference as it goes on the list: one for each pattern and kind of value."""
    left, explained, used, listed = collections.defaultdict(list), collections.defaultdict(list), set(), {}
    for (kind, fact, a, b), names in wrong.items():
        for name in names:
            row = next((i for i, k in enumerate(known) if fnmatchcase(fact, k['fact']) and fnmatchcase(name, k['ids'].replace('[', '[[]'))
                        and k.get('java', a) == a and k.get('port', b) == b), None)
            about = {} if row is None else known[row]
            code = decided.get(about.get('row')) or ('seen in the game' if about.get('shown_by') in situations else None)
            used |= {row}
            if code:
                explained[f'{code}: {about["why"]}'].append(name)
            else:
                left[kind, fact, a, b].append(name)
            listed.setdefault((about.get('ids') or (kind, fact, a, b), fact, a, b), (about, code, []))[2].append(name)
    told = [{'where': about.get('ids') or ', '.join(names[:4]) + (f' and {len(names) - 4} more' if len(names) > 4 else ''), 'what': fact,
             'java': str(a)[:200], 'ours': str(b)[:200], 'decision': code,
             'why': about.get('why', 'nobody wrote it down') + ('' if code or not about else f'. No decision allows it: {about.get("row", "it names no row of PORT.md")}')}
            for (_, fact, a, b), (about, code, names) in listed.items()]
    return left, explained, [k for i, k in enumerate(known) if i not in used], told


def lines(found, limit=6):
    return [f'{kind} {fact}: Java {a!r}, ours {b!r}: {len(names)} ({", ".join(names[:limit])}{", ..." if len(names) > limit else ""})'[:400]
            for (kind, fact, a, b), names in sorted(found.items(), key=lambda pair: (-len(pair[1]), str(pair[0])))]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('mod')
    parser.add_argument('--setup', type=Path, required=True)
    parser.add_argument('--package', type=Path, required=True, help="the port's .hmod")
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--known', type=Path)
    parser.add_argument('--decided', action='append', default=[], metavar='ROW=CODE', help='a row of PORT.md that the owner allows, and the decision')
    args = parser.parse_args()
    setup, out = tomllib.loads(args.setup.read_text()), args.out.resolve()
    out.mkdir(parents=True)
    try:
        both = [*jars_of(setup['java']['mods'], args.mod), args.package]
        texts, heard = [languages(file) for file in both], [sounds_of(file) for file in both]
        java = ask_java(setup, args.mod, out)
        java_tabs, port_tabs = java.pop('tab'), tabs_of(args.package)
        files = package_recipes(args.package, args.mod)
        named = sorted({n for n in java['recipe'] if n.startswith(f'{args.mod}:')} | files.keys())
        port, port_tags, has = ask_horizon(setup, args.mod, named, args.package, out, java['block'])
    except (NothingThere, ServerError) as error:
        print(f'Nothing to compare: {error}')
        return 2
    files = {n: f for n, f in files.items() if n in has}  # some are only there with other mods
    # Recipes the port makes while it runs can only be seen to be there
    unread = [n for n in java['recipe'] if n in has and n not in files]
    java['recipe'] = {n: {'id': n, 'book': f['book'], **f['recipe']} for n, f in java['recipe'].items() if n not in unread}
    port['recipe'] = {n: {'id': n, 'book': tab(f), **f} for n, f in (plain_recipes(setup) | files).items()}
    for recipe in (*java['recipe'].values(), *port['recipe'].values()):  # one is what a game makes when no number is written
        if isinstance(recipe.get('result'), dict):
            recipe['result'] = {'count': 1, **recipe['result']}
    java_tags = {tag for facts in (java['block'], java['item']) for f in facts.values() for tag in f.get('tags', ())}
    # A tag of Minecraft's or NeoForge's own that only one side has isn't the port's doing. Any other one is
    shared = {tag for tag in java_tags | port_tags if tag in java_tags & port_tags or tag.split(':')[0] not in ('minecraft', 'neoforge')}
    wrong, changed = compare(java, port, args.mod, shared)
    known = tomllib.loads(args.known.read_text()).get('different', []) if args.known and args.known.exists() else []
    script = args.known.parent / 'twin.toml' if args.known else None
    situations = {case['name'] for case in tomllib.loads(script.read_text())['case']} if script and script.exists() else set()
    own = args.known.parent / 'own.toml' if args.known else None
    situations |= {test['name'] for test in tomllib.loads(own.read_text()).get('test', ())} if own and own.exists() else set()
    *theirs, ours = texts
    theirs = {language: {k: v for one in theirs for k, v in one.get(language, {}).items()} for one in theirs for language in one}
    things = {f['id'] for side in (java, port) for kind in ('block', 'item') for f in side[kind].values()}
    other_texts, unseen = compare_texts(theirs, ours, args.mod, things)
    notes = HERE / 'ordinary' / f'{args.mod}.toml'
    noted = tomllib.loads(notes.read_text()).get('minecrafts_tabs', {}) if notes.exists() else {}
    other_tabs = compare_tabs(java_tabs, port_tabs, args.mod, things, noted)
    wrong, explained, unused, told = split_known(wrong | other_texts | other_tabs | compare_sounds({n: f for one in heard[:-1] for n, f in one.items()}, heard[-1]), known, dict(one.split('=', 1) for one in args.decided), situations)
    own = {kind: sum(n.startswith(f'{args.mod}:') for n in java[kind]) for kind in java}
    own['text'] = sum(map(len, theirs.values()))
    own['creative tab'] = sum(not n.startswith('minecraft:') for n in java_tabs)
    own['sound'] = len({n for one in heard for n in one})
    result = {'compared': own, 'different': lines(wrong), 'minecraft_changed': lines(changed), 'known': {w: len(n) for w, n in explained.items()},
              'listed': told, 'in_minecrafts_tabs': noted, 'texts_of_other_mods': unseen, 'only_there': unread, 'known_but_gone': unused}
    (out / 'facts.json').write_text(json.dumps(result, indent=1))
    print('Compared: ' + ', '.join(f'{n} {kind}s' for kind, n in own.items()))
    for title, told in (('Different:', result['different']), ("Minecraft's own changes:", result['minecraft_changed']),
                        ('Known, with the reason:', [f'{why}: {n}' for why, n in result['known'].items()]),
                        ('Not compared:', [f'{unseen} names of blocks and items that only exist with other mods'] if unseen else []),
                        ('Only seen to be there:', [f'{len(unread)} recipes the port makes while it runs'] if unread else []),
                        ('Written down as different, but they are the same:', [str(k) for k in unused])):
        if told:
            print('\n'.join([title, *(f'    {line}' for line in told)]))
    if not sum(own.values()) and not wrong:
        print(f'The original has no blocks, items or recipes called {args.mod}:..., and no texts')
        return 3
    return 1 if wrong or unused else 0


if __name__ == '__main__':
    end_together()
    sys.exit(main())
