#!/usr/bin/env python3
"""Divides a full run into groups for several computers that take about equally long, so that no slow one holds up the rest.

    tools/workshop/split.py MOD... COMPUTERS FOLDER    # writes FOLDER/<number>.json for each, for checks.py --pieces, and tells the plan

It takes fewer than COMPUTERS when more wouldn't make it quicker. FOLDER/all.json has every group with its mod and a name.

    tools/workshop/split.py MOD --learn RUN...      # takes the times from the logs of finished runs: the folders with report.json

The pieces come from checks.py: a whole check, one world of a check that plays (each has a server of its own), or one
mistake made on purpose, or one size of a scene of the speed check. A world that would hold up the rest is cut in parts by
itself, see ../twin/cut.py, so nobody has to split a new test by hand. Nothing is left out and nothing is there twice; join.py looks at that again when all are done.
The times were measured, and are in tools/workshop/times/. A piece that was never measured counts as a long one of its kind,
until it has been.
"""
import argparse
import collections
import functools
import itertools
import json
import os
import re
import sys
from pathlib import Path

import checks
import cut
import join
import looks
import twin

TIMES = Path(__file__).resolve().parent / 'times'
GUESS = 'guess/kinds.json'
UNKNOWN = 1200  # seconds, for a kind that was never measured at all
# Seconds a check takes for a world with nearly nothing in it, on GitHub's computers. Every part of a world costs that again
SAVES = 60  # seconds that more computers have to save, or they aren't taken (map, D179)
LONG = 20 * 60  # seconds that no plan may be over, and most computers for a mod of each size (map, D196)
CAREFUL = 2  # a world takes some checks much longer than others, most of all `regions`. Only for guesses (measured on December 30: FramedBlocks took 30 minutes and not 10)
COMPUTERS = {'small': 10, 'medium': 20, 'big': 30, 'giant': 40}
TARGET, MOST = 420, 60  # how many seconds a group may take when nobody says how many computers there are, and how many GitHub gives us at once
READY = {'twin': 15, 'parallel': 20, 'regions': 6, 'world': 15, 'update': 4}
# Games that a check needs besides the mod's own. One computer builds each and hands it to the others, see games.py: what that costs one of those
BUILT = {'regions': ('the game with pauses', 5), 'update': ('the game of the version before', 5)}
LATER = {'regions': 70, 'update': 70}  # seconds after its own game is ready that a computer has it and those servers can start
READ_AGAIN = 20  # what a speed scene takes longer when it looks slow by chance: 75 seconds, but only 2 of 11 did
# How the seconds of the pieces make up the time of a computer, from what 48 computers took on December 29, 2026
BEFORE = 135  # building the game with the mod before anything plays, and writing down the answers at the end
BUILDS_ANYWAY = 55  # of that, the launcher's build with what's kept. Its check builds it from nothing, and the rest waits
FROM_NOTHING = 60  # what else such a computer builds first, because it gets nothing ready-made
ALONE_FIRST = 15  # what a computer with a speed scene does before it: waiting until all is quiet
SERVER = 0.85  # what a second of a server costs, because pieces fill each other's gaps
PROGRAM = 0.4  # and one of a program that runs beside the servers
# Planted mistakes, measured with Curios on January 2, 2027: 33 from one game took 345 seconds, and 1,300 when each one's own seconds are added up
ONE_GAME = 90  # building the game that holds them all, and seeing that it's the sound one with all switches off
MISTAKE = 0.25  # what a second of a mistake costs, because five play side by side. One with several threads has a game of its own, and two play
MISTAKE_MOST = 90  # and none takes longer itself than this and its longest world. What test 1 measured is with building each alone
MISTAKE_WITH_THREADS = 0.6
WINDOWS = 150  # opening both real windows, with fetching Minecraft's own first. Nothing else plays beside them, because what is drawn late looks like a difference
GUESSED = 4  # so many servers usually play side by side
CLOCK = {'stopped': False, 'running': True, 'reopened': 'reopen'}  # as recorded.py calls them


def kind(piece):
    return piece.partition('/')[0]


def together(pieces):
    """The pieces in bundles that one computer has to get whole. The original plays the same for some of the checks, so beside
    each other they need it once, and apart each of them would play it again."""
    out = {}
    for piece in pieces:
        key, _, world = piece.partition('/')
        clock = checks.CLOCKS.get(key)
        out.setdefault((clock, world) if clock and world else piece, []).append(piece)
    return list(out.values())


def times(mod):
    """{piece: seconds}, and what one of each kind takes that was never measured: longer than nine of ten of all mods. The very longest would make
    every new piece look like the one worst of all, and then nothing is divided well."""
    all_of_them = {p.stem: json.loads(p.read_text()) for p in TIMES.glob('*.json')}
    each = collections.defaultdict(list)
    for piece, took in itertools.chain.from_iterable(t.items() for t in all_of_them.values()):
        each[kind(piece)].append(took)
    if (told := TIMES / GUESS).exists():  # in the public project, which hasn't got the times of other mods
        return all_of_them.get(mod, {}), json.loads(told.read_text())
    return all_of_them.get(mod, {}), {key: sorted(took)[len(took) * 9 // 10] for key, took in each.items()}


def slowest_server(mod):
    """{world of a check: how long the slowest of its servers plays, and the slowest one with our mod}."""
    file = TIMES / 'alone' / f'{mod}.json'
    return json.loads(file.read_text()) if file.exists() else {}


def without_original(mod, folder):
    """Says for a piece, also for one part of a world, whether the games without our mod don't have to play there, because `folder` has
    what they said, see ../twin/recorded.py. They answered for one cut of a world, and for another cut they play again."""
    if not folder or not Path(folder).is_dir():
        return lambda piece: False
    tool, there = twin.tool_version(), {True: set(), False: set(), 'reopen': set()}
    for about in map(json.loads, (p.read_text() for p in Path(folder).glob('*/about.json'))):
        if about['tool'] == tool and about['one'] == 'java-1':
            there[about['running']].add(frozenset(about['cases']))

    @functools.cache
    def recorded(piece):
        whole, part, of = cut.read(piece)
        key, _, place = whole.partition('/')
        stem, _, world = place.partition(':')
        script = next((s for s in mod.scripts_there() if s.stem == stem), None) if key in checks.CLOCKS else None
        clock = CLOCK[checks.CLOCKS[key]] if script else None
        cases = checks.situations(script, key).get(world, ()) if script else ()
        if not cases:
            return False
        here = cut.cut(cases, part, of, clock is True)
        needed, most = {c['name'] for c in here if not c['left out']}, {c['name'] for c in here}
        return any(needed <= said <= most for said in there[clock])
    return recorded


def only_ours(mod):
    """{piece: seconds} of the worlds in which only our mod plays."""
    file = TIMES / 'ours' / f'{mod}.json'
    return json.loads(file.read_text()) if file.exists() else {}


def length(piece, whole):
    """How long one part of something takes that takes `whole` seconds: getting the servers ready isn't cut."""
    of = cut.read(piece)[2]
    ready = min(whole, READY.get(kind(piece), 0))
    return ready + (whole - ready) / of


def pack(bundles, limit, took, base, most, alone=lambda piece: 0):
    """The pieces in groups that take `limit` seconds at most, as few as it finds. A bundle is what one computer gets whole.
    Too long a bundle is cut in as few parts as fit. What is still too long then gets a computer for itself, so it doesn't decide how
    much the others get. `alone(piece)` is how long the slowest server of it plays: nothing beside it makes that shorter."""
    def cost(group):
        """`base(piece)` is what has to be played beside a piece, to compare with. It costs a group its time once."""
        every = group | {need for p in group for need in base(p)}
        if sound := {p for p in every if kind(p) == 'sound'}:  # planted mistakes wait for one sound play, and play meanwhile
            if len(sound) > 1 or not all(p.startswith('mistakes/') for p in group):  # so they're never with anything else
                return float('inf')
            own, wait = ONE_GAME + max(sum(map(took, group)), max(map(alone, group), default=0)), took(*sound)
            # The one that plays it does so before its own mistakes. The others build no sound game
            return BEFORE + (wait + own if any(kind(p) == 'gives' for p in every) else max(own - BUILDS_ANYWAY, wait))
        if seen := [p for p in every if p.startswith('pictures/')]:
            return BEFORE + WINDOWS + sum(map(took, seen)) if len(seen) == len(every) else float('inf')
        parts = collections.Counter(cut.read(p)[0] for p in every)  # one server plays all parts of a world that are here
        # The speed check waits until nothing else plays, and everything waits for the launcher's build and for the check of the source, so those times always come on top
        quiet = {p for p in every if kind(p) in ('speed', 'launcher', 'source')}
        beside = sum(took(p) * (SERVER if kind(p) in checks.CLOCKS else PROGRAM) for p in every - quiet)
        # A check plays its scripts one after the other, and the worlds of a script side by side
        turns = collections.defaultdict(lambda: collections.defaultdict(int))
        for p in every - quiet:
            if long := alone(p) * parts[cut.read(p)[0]]:
                check, script = (kind(p), p.partition('/')[2].partition(':')[0]) if kind(p) in checks.CLOCKS else (p, '')
                turns[check][script] = max(turns[check][script], long)
        kinds = set(map(kind, every))
        return BEFORE + FROM_NOTHING * ('launcher' in kinds) + ALONE_FIRST * ('speed' in kinds) + sum(map(took, quiet)) + max(beside, *(LATER.get(check, 0) + sum(scripts.values()) for check, scripts in turns.items()), 0)

    ready = []
    for some in bundles:
        for of in range(1, min(most(p) for p in some) + 1):
            parts = [frozenset(cut.named(p, n, of) for p in some) for n in range(1, of + 1)]
            if all(cost(p) <= limit for p in parts):
                break
        ready += parts
    groups = []
    for some in sorted(ready, key=lambda some: (-cost(some), sorted(some))):
        # Where it adds the least, so what needs the same base comes together. Then the fullest, so that the rest stays free
        # Mistakes that wait for a sound play longer than the limit still take others that don't make them longer
        fits = [(cost(group | some) - cost(group), -cost(group), n) for n, group in enumerate(groups)
                if cost(group | some) <= (max(limit, cost(group)) if any(p.startswith('mistakes/') for p in group) else limit)]
        if fits:
            groups[min(fits)[2]] |= some
        else:
            groups.append(some)
    return [(cost(group), sorted(group)) for group in groups]


def split(pieces, count, took, base=lambda piece: (), most=lambda piece: 1, alone=lambda piece: 0):
    """The pieces in at most `count` groups that are done as early as possible, as [(seconds, [piece])], the longest first."""
    bundles = together(pieces)
    low, high, best = 0, BEFORE + sum(max(took(p), alone(p)) + sum(map(took, base(p))) for p in pieces) + 1, None
    while high - low > max(5, low / 100):
        limit = (low + high) / 2
        groups = pack(bundles, limit, took, base, most, alone)
        if len(groups) <= count:
            best, high = groups, limit
        else:
            low = limit
    best = best or pack(bundles, high, took, base, most, alone)
    return sorted(best, key=lambda g: (-g[0], g[1]))


def shorter(group, most):
    """Whether more computers could make this group shorter: not when it's one bundle that is cut as small as can be."""
    return len(together(group)) > 1 or any(cut.read(p)[2] < most(p) for p in group)


def known_about(mod, without=(), recorded=None, just=()):
    """(the pieces of a mod, those with a time, and what `split` asks about them: what one takes, what it's compared with, in how many
    parts it can be cut, and how long its slowest server plays)."""
    known, longest = times(mod.id)
    said, ours = without_original(mod, recorded), only_ours(mod.id)
    slow = slowest_server(mod.id)
    every = checks.every_piece(mod)
    if unknown := set(without) - {*every, *map(kind, every)}:
        raise SystemExit(f'nothing to leave out is called {", ".join(sorted(unknown))}')
    pieces = [p for p in every if not {p, kind(p)} & set(without) and (not just or kind(p) in just)]
    if not pieces:
        raise SystemExit(f'{mod.id} has nothing to play of: {", ".join(just)}')
    mistakes = {f'mistakes/{r["name"]}': r for r in mod.own_mistakes()}
    # Mistakes with several threads take much longer, so a new one of those isn't judged by the others
    slowest = {on: max((t for p, t in known.items() if p in mistakes and mistakes[p].get('threads', False) == on), default=longest.get('mistakes', UNKNOWN)) for on in (True, False)}

    script = next((s for s in mod.scripts_there() if s.stem == 'twin'), None)
    built, seen = dict(BUILT.values()), {f'pictures/{piece}': took for piece, took in looks.pieces(mod.id).items()}
    alike = lambda piece: re.sub(r'_\d+$', '', piece.partition('/')[2])  # noqa: E731

    def like_it(piece):
        """A guess for a piece that was never measured: what the same world takes in another check, or the next world of the same kind, such as
        flat_1 for flat_2. A mod with many blocks has much bigger worlds than most, and what the other mods take says little about it."""
        own = [t * (1 if kind(p) == kind(piece) else CAREFUL) for p, t in known.items()
               if kind(p) in checks.CLOCKS and kind(p) != 'update' and alike(p) == alike(piece)] if kind(piece) in checks.CLOCKS else []
        return max([*own, longest.get(kind(piece), UNKNOWN)])

    def measured(whole):
        return known.get(whole, slowest[mistakes[whole].get('threads', False)] if whole in mistakes else like_it(whole))

    @functools.cache
    def lasts(whole):
        """A planted mistake by itself, without building a game for it. The worlds where it may show can be long ones: Nature's Compass waits
        two minutes for each of six searches in one of them."""
        if mistakes[whole].get('threads'):
            return measured(whole) * MISTAKE_WITH_THREADS
        needed = mod.base_worlds(mistakes[whole], script) or ()
        return min(measured(whole), MISTAKE_MOST + max((known.get(f'twin/twin:{world}', 0) for world in needed), default=0))

    @functools.cache
    def took(piece):
        whole = cut.read(piece)[0]
        if whole in mistakes:
            return measured(whole) * MISTAKE_WITH_THREADS if mistakes[whole].get('threads') else lasts(whole) * MISTAKE
        if kind(whole) == 'sound':  # so that mistakes that wait for the same sound play come together
            return sound_play(whole.partition('/')[2])
        if whole == 'mistakes':  # only looks up the old proofs
            return 1
        if whole == 'own':  # the mod has no program of its own
            return 0
        if whole in built:
            return built[whole]
        if whole in seen:
            return known.get(whole, seen[whole])
        if whole == 'launcher':
            return max(0, known.get(whole, longest.get(whole, UNKNOWN)) - BUILDS_ANYWAY)  # measured where nothing ready-made was there
        if whole in known and kind(whole) == 'speed':
            return known[whole] + READ_AGAIN
        if whole in ours and said(piece):
            return length(piece, ours[whole])
        return length(piece, measured(whole))

    gives = gives_sound(mod, known)

    @functools.cache
    def base(piece):
        """The worlds that have to be played whole beside a planted mistake, and Horizon's check of the source beside what needs it."""
        if piece in ('tests', 'lint', 'package'):
            return tuple(need for need in checks.NEEDED[piece] if need in every)
        if kind(piece) in BUILT:
            return (BUILT[kind(piece)][0],)
        if piece not in mistakes:
            return ()
        key = sound_of(mod, mistakes[piece], script)  # one computer plays those worlds for the others, see hand_sound()
        return (f'sound/{key}', *([f'gives/{key}'] if piece in gives else []))

    def sound_play(kind_of_play):
        """How long one computer plays the sound game in all worlds that the planted mistakes of this kind need."""
        needed, key = set(), kind_of_play.partition(':')[0]
        for worlds in (mod.base_worlds(r, script) for r in mistakes.values() if sound_of(mod, r, script) == kind_of_play):
            needed |= set(checks.worlds(script, key) if worlds is None else worlds)
        there = [p for p in every if kind(p) == key and p.partition(f'{key}/twin:')[2] in needed]
        return max(SERVER * sum(map(took, there)), LATER.get(key, 0) + max(map(alone, there), default=0))

    @functools.cache
    def alone(piece):
        whole = cut.read(piece)[0]
        if whole in slow:
            return length(piece, slow[whole][said(piece)])
        if kind(whole) in checks.CLOCKS and whole not in known:  # only guessed, and its slowest server isn't quicker than that
            return took(piece)
        return 0 if kind(whole) in checks.CLOCKS or whole in built else lasts(whole) if whole in mistakes else took(piece)
    most = functools.cache(lambda piece: checks.most_parts(mod, cut.read(piece)[0]))
    return pieces, known, (took, base, most, alone)


def most_for(mod):
    """How many computers a mod may have at most. Its size is in the build order; one that isn't there counts as medium."""
    order = checks.REPO / 'tools/build-order/order.json'
    return COMPUTERS[json.loads(order.read_text())['pack'].get(mod, {}).get('size', 'medium')]


@functools.cache
def shortest(bundle, asked):
    return max(seconds for seconds, _ in pack([bundle], 0, *asked))


def plan(mod, count, without=(), recorded=None, about=None):
    """(the groups, the pieces that only have a guess, how long the longest takes that more computers could make shorter)."""
    pieces, known, asked = about or known_about(mod, without, recorded)
    most = asked[2]
    groups = split(pieces, count, *asked)
    given, gone = join.counted(p for _, group in groups for p in group)

    def alone(group):
        """What the slowest bundle of a group takes on a computer of its own, cut as small as can be. More computers get it no lower than that."""
        return max(shortest(tuple(some), asked) for some in together(sorted({cut.read(p)[0] for p in group})))
    if gone or given != collections.Counter(pieces):
        raise SystemExit('the groups are not the whole run')
    return groups, [p for p in pieces if p not in known], max((seconds for seconds, group in groups if shorter(group, most) and seconds - alone(group) > 30), default=0)


def pile(mods, count, without=(), recorded=None, just=()):
    """The groups of several mods in one pile, as [(seconds, mod, [piece])], for `count` computers together. Each computer builds one mod.
    With a `count` of 0 each mod gets as many as it needs for no group to take longer than TARGET."""
    if 0 < count < len(mods):
        raise SystemExit(f'{len(mods)} mods need as many computers')
    asked = {mod.id: known_about(mod, without, recorded, just) for mod in mods}

    @functools.cache
    def planned(name, many):
        return plan(next(m for m in mods if m.id == name), many, without, recorded, asked[name])
    if not count:
        count = min(MOST, sum(len(pack(together(pieces), TARGET, *questions)) for pieces, _, questions in asked.values()))
    # About how many each needs, so that not every number from 1 on is tried
    low, high, most = 0, 10 ** 6, {mod.id: 1 for mod in mods}
    while high - low > max(5, low / 100):
        limit = (low + high) / 2
        need = {name: len(pack(together(pieces), limit, *questions)) for name, (pieces, _, questions) in asked.items()}
        if sum(need.values()) <= count:
            most, high = need, limit
        else:
            low = limit
    plans = {name: planned(name, many) for name, many in most.items()}
    for _ in range(count - sum(most.values())):  # the next computer always helps the mod that would be done last
        last = max(plans, key=lambda name: plans[name][2])
        if not plans[last][2]:
            break
        most[last] += 1
        plans[last] = planned(last, most[last])
    # Nothing is over before the longest group, also when no computer can make that one shorter
    slowest = max(max(longest + SAVES, min(groups[0][0], LONG)) for groups, _, longest in plans.values())
    for name, many in most.items():  # computers that hardly make it quicker aren't taken
        while many > 1 and planned(name, many - 1)[2] <= slowest:
            many -= 1
            plans[name] = planned(name, many)
    guessed = [f'{name}: {p}' for name, (_, some, _) in plans.items() for p in some]
    return sorted(((seconds, name, group) for name, (groups, _, _) in plans.items() for seconds, group in groups), key=lambda g: (-g[0], g[1], g[2])), guessed


def too_long(mod, just=(), about=None):
    """What more computers can't bring below LONG, in words, with what to change in the mod's own lists. Empty when everything can fit."""
    pieces, _, asked = about or known_about(mod, just=just)
    over = {}
    for bundle in together(pieces):
        if (seconds := shortest(tuple(bundle), asked)) > LONG:
            over |= dict.fromkeys(bundle, seconds)
    said = [f'- {piece}: about {seconds / 60:.0f} minutes. Its world has too much in it: share its situations out over more worlds.'
            for piece, seconds in over.items() if kind(piece) in checks.CLOCKS]
    said += [f'- {piece}: about {seconds / 60:.0f} minutes. Make it shorter, or two of it.'
             for piece, seconds in over.items() if kind(piece) not in (*checks.CLOCKS, 'mistakes')]
    script = next((s for s in mod.scripts_there() if s.stem == 'twin'), None)
    for key in ('twin', 'regions'):  # the sound mod plays all worlds of these mistakes on one computer, so the mistakes are looked at together
        mine = {r['name']: mod.base_worlds(r, script) or checks.worlds(script, key) for r in mod.own_mistakes()
                if f'mistakes/{r["name"]}' in over and ('regions' if r.get('threads') else 'twin') == key}
        if not mine:
            continue
        worlds = {w: [name for name, needed in mine.items() if w in needed] for w in sorted({w for needed in mine.values() for w in needed})}
        said.append(f'- {len(mine)} planted mistake{"s" * (len(mine) > 1)}, about {max(over[f"mistakes/{name}"] for name in mine) / 60:.0f} minutes. The sound mod plays every world that they name '
                    'on one computer, whole. In breaks.toml, name in `by` only the one situation where a mistake shows best, and in `try` nothing more. '
                    'If one world alone is too long, put that situation in a small world of its own. The worlds now:')
        said += [f'    {w}, about {max(asked[0](f"{key}/twin:{w}") * SERVER, asked[3](f"{key}/twin:{w}")) / 60:.0f} minutes, for: {", ".join(names[:4])}{f" and {len(names) - 4} more" if len(names) > 4 else ""}'
                 for w, names in worlds.items()]
    return said


def sound_of(mod, row, script):
    """Which sound play a planted mistake is compared with. Those with several threads share one only when they need the same worlds: with
    regions a world is played nine times over, and one computer with the worlds of all of them took Explorer's Compass 20 minutes."""
    return 'regions:' + ' '.join(mod.base_worlds(row, script) or checks.worlds(script, 'regions')) if row.get('threads') else 'twin'


def gives_sound(mod, known):
    """The planted mistakes whose computer plays the sound game for the others, one for each sound play: of those that need the most worlds the shortest,
    so that this computer is done soon after."""
    script, best = next((s for s in mod.scripts_there() if s.stem == 'twin'), None), {}
    for row in mod.own_mistakes():
        key, worlds, piece = sound_of(mod, row, script), mod.base_worlds(row, script), f'mistakes/{row["name"]}'
        many = len(checks.worlds(script, key.partition(':')[0]) if worlds is None else worlds)
        this = -many, known.get(piece, UNKNOWN), piece
        best[key] = min(best.get(key, this), this)
    return {piece for *_, piece in best.values()}


def sound_plays(mods, groups):
    """For each group that has nothing but planted mistakes: {check: the worlds of the sound play it compares them with}. The others say {}."""
    found = []
    for _, name, group in groups:
        mod, needs = next(m for m in mods if m.id == name), {}
        rows = {f'mistakes/{r["name"]}': r for r in mod.own_mistakes()}
        for row in map(rows.get, group) if set(group) <= set(rows) else ():
            key, script = 'regions' if row.get('threads') else 'twin', next(s for s in mod.scripts_there() if s.stem == 'twin')
            worlds, there = mod.base_worlds(row, script), set(checks.worlds(script, key))
            needs[key] = needs.get(key, frozenset()) | (there if worlds is None else there & set(worlds))
        found.append(needs)
    return found


def hand_sound(groups, sounds, gives=frozenset()):
    """(the groups with those that give first, what each gives and gets as `handing` says it). One group plays the sound game in the worlds of its
    mistakes, and every other group that needs no more than those worlds gets what it said. Those that give go first, so that nobody waits for
    a computer that hasn't begun. Of those with the same worlds, one with a mistake of `gives` does it, or else the one with the least to do."""
    order = sorted(range(len(groups)), key=lambda n: (-sum(map(len, sounds[n].values())), not gives & set(groups[n][2]), groups[n][0]))
    givers, gets = {}, {n: {} for n in order}  # {group: the check it gives}
    for n in order:
        for key, worlds in sounds[n].items():
            giver = next((g for g, given in givers.items() if given == key and groups[g][1] == groups[n][1] and worlds <= sounds[g][key]), None)
            if giver is not None:
                gets[n][key] = giver
            else:
                givers.setdefault(n, key)
    givers = {n: key for n, key in givers.items() if n in {g for some in gets.values() for g in some.values()}}
    new = sorted(range(len(groups)), key=lambda n: n not in givers)
    number = {n: i for i, n in enumerate(new, 1)}
    return [groups[n] for n in new], [(f'sound-{givers[n]}-{number[n]}' if n in givers else None, [f'sound-{key}-{number[g]}' for key, g in gets[n].items()]) for n in new]


def handing(groups):
    """Who builds which game for the others: [(what this group gives, [what it gets])]. Everybody gives one game at most, the group
    with the least to do first, but one that builds a lot for its own pieces only when there is no other, and builds it itself where nobody else needs it."""
    out = [(None, []) for _ in groups]
    for mod in dict.fromkeys(mod for _, mod, _ in groups):
        for key in BUILT:
            need = [n for n, (_, name, group) in enumerate(groups) if name == mod and key in map(kind, group)]
            free = [n for n in need if not out[n][0]]
            if len(need) > 1 and free:
                giver = min(free, key=lambda n: (len({'launcher', 'source', 'lint', 'tests'} & set(groups[n][2])), groups[n][0]))
                out[giver] = key, out[giver][1]
                for n in need:
                    if n != giver:
                        out[n][1].append(key)
    return out


def about(seconds, group):
    """A name for a group that says what takes its time."""
    many = collections.Counter(map(kind, group))
    return f'{seconds / 60:.0f} min, ' + ', '.join(f'{key} {n}' if n > 1 else key for key, n in many.most_common(3)) + (' and more' if len(many) > 3 else '')


def shares(run):
    """{server's folder: the seconds of this computer it cost}. While several servers play side by side they share the seconds, so all
    of them together are the time in which anything played at all. When fewer than GUESSED play, the others could have played too: a world of
    searches that waits alone for ten minutes costs a computer little (Nature's Compass and Explorer's Compass, January 2, 2027). What an earlier run said never played here, so that is a guess."""
    there = {file.parent: int(file.read_text()) for file in run.glob('*/*/*/took')}
    began = {place: ((place / 'took').stat().st_mtime - took, (place / 'took').stat().st_mtime) for place, took in there.items() if not (place / 'recorded').exists()}
    out, moments = dict.fromkeys(began, 0.0), sorted({t for times in began.values() for t in times})
    for since, until in itertools.pairwise(moments):
        playing = [place for place, (begin, end) in began.items() if begin <= since and end >= until]
        for place in playing:
            out[place] += (until - since) / max(GUESSED, len(playing))
    return out | {place: took / GUESSED for place, took in there.items() if place not in began}


def learned(mod, run, ours=False, alone=False):
    """{piece: seconds} from the logs of one run. With `ours` only the worlds, and only what our mod's own servers took. With `alone`
    what the slowest server of each world took."""
    rows = [r for r in json.loads((run / 'report.json').read_text())['checks'] if r['note'] != 'not asked for']
    found, done = {r['check']: r['took'] for r in rows}, {r['check']: r.get('pieces', ()) for r in rows}
    cost = {file.parent: int(file.read_text()) for file in run.glob('*/*/*/took')} if alone else shares(run)
    for key in READY:
        for script in mod.scripts_there():
            for world in checks.worlds(script, key):
                sides = [(p.parts[-3], cost[p.parent]) for way in (key, *(['old-only'] if key == 'update' else []))
                         for p in (run / f'{script.stem}-{way}').glob(f'*/{world}/took')]
                if ours:
                    sides = [(side, seconds) for side, seconds in sides if re.fullmatch(r'port(-\d+)?', side)]
                piece = f'{key}/{script.stem}:{world}'
                # A server without the mod starts in the first world even when nothing is played there
                if sides and (not done.get(key) or piece in {cut.read(p)[0] for p in done[key]}):
                    # A computer that had one part of it says how long the whole would take
                    parts = [of for whole, _, of in map(cut.read, done.get(key, ())) if whole == piece]
                    of = parts[0] / len(parts) if parts else 1
                    took = max(1, (max if alone else sum)(seconds for _, seconds in sides))
                    ready = min(took, READY[key])
                    found[piece] = ready + (took - ready) * of
    if ours or alone:
        return {p: round(t) for p, t in found.items() if ':' in p}
    if 'speed' in found and (run / 'speed/speed.json').exists():  # with the time for what every size needs, such as the game with the idle mod
        # What looked slow by chance is played again, and nobody plans with that. What stays slow will be played again next time too
        rows = json.loads((run / 'speed/speed.json').read_text())
        rest = max(0, found['speed'] - sum(r.get('took', 0) for r in rows))
        found |= {f'speed/{r["scene"]} x{r["copies"]}': r['took'] - (0 if r.get('verdict') == 'slower' else r.get('again', 0)) + rest for r in rows if 'took' in r}
    if (run / 'hour/hour.json').exists():
        found |= {f'hour/{row["scene"]}': row['all'] for row in json.loads((run / 'hour/hour.json').read_text())}
    found |= {f'own/{said["name"]}': said['took'] for said in (json.loads(file.read_text()) for file in run.glob('own-*.json'))}
    if (run / 'pictures/pictures.json').exists():
        found |= {f'pictures/{piece}': max(1, took) for piece, took in json.loads((run / 'pictures/pictures.json').read_text())['seconds'].items()}
    for file in run.glob('mistakes-*/breaks.json'):
        found |= {f'mistakes/{b["name"]}': b['took'] for b in json.loads(file.read_text()) if 'took' in b}
    return {p: round(t) for p, t in found.items()}


def gather(name, parts, folder=None):
    """Takes the times that the computers of one run measured (times.json, ours.json and alone.json beside each report.json) into this mod's
    lists, so the next plan of this mod knows them. Each piece comes from a computer that played it. Gives how many pieces have a time now."""
    folder = folder or TIMES
    for kept, file in (('times', folder / f'{name}.json'), ('ours', folder / 'ours' / f'{name}.json'), ('alone', folder / 'alone' / f'{name}.json')):
        found = json.loads(file.read_text()) if file.exists() else {}
        new, by_others, cuts = {}, {}, collections.defaultdict(list)
        for part in parts:
            said = Path(part).with_name(f'{kept}.json')
            if not said.exists():
                continue
            rows = [r for r in json.loads(Path(part).read_text())['checks'] if r['note'] != 'not asked for']
            played = {cut.read(p)[0] for r in rows for p in r.get('pieces') or [r['check']]}
            # Where nearly nothing was the same as Java, a server broke early, and its time says nothing about a sound round
            broken = {cut.read(p)[0] for r in rows if (said_same := [tuple(map(int, two)) for two in re.findall(r'(\d+) of (\d+) the same as Java', r['note'])])
                      and 2 * sum(same for same, _ in said_same) < sum(of for _, of in said_same) for p in r.get('pieces') or ()}
            in_parts = {cut.read(p)[0] for r in rows for p in r.get('pieces') or () if cut.read(p)[2] > 1}
            for piece, took in json.loads(said.read_text()).items():
                if piece in broken:
                    continue
                (new if piece in played or kind(piece) in played else by_others)[piece] = took
                if piece in in_parts:
                    cuts[piece].append(took)
        # Each computer that had a part said how long the whole would take, judged by its own part. One slow part says little, all of them do
        middle = lambda said: round(sum(said) / len(said))  # noqa: E731
        new |= {piece: middle(said) if kept != 'alone' else [middle(side) for side in zip(*said)] for piece, said in cuts.items()}
        if now := {**by_others, **found, **new}:
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(json.dumps({p: now[p] for p in sorted(now)}, **({} if kept == 'alone' else {'indent': 1})) + '\n')
            count = len(now) if kept == 'times' else count
        elif kept == 'times':
            count = 0
    return count


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('what', nargs='+', metavar='MOD... COMPUTERS FOLDER')
    parser.add_argument('--learn', type=Path, nargs='+', metavar='RUN')
    parser.add_argument('--without', action='append', default=[], metavar='PIECE', help='a piece, or a whole check, that is left out; join.py says NOT TESTED until it is there')
    parser.add_argument('--just', action='append', default=[], choices=checks.CHECKS, help='only this check, such as mistakes. Can be repeated')
    parser.add_argument('--kept', type=json.loads, default=[], metavar='LIST', help='the worlds whose last answer still counts, as a list in JSON, see worlds.py. join.py looks at each again')
    parser.add_argument('--recorded', type=Path, help='the folder with what the games without our mod said in earlier runs, so those worlds take less')
    args = parser.parse_args()
    env = os.environ | checks.workshop()
    if args.learn:
        mod = checks.Mod(args.what[0], env, Path())
        there = set(checks.every_piece(mod))
        slow = slowest_server(mod.id)
        for run in args.learn:
            ours = learned(mod, run, ours=True, alone=True)
            slow |= {p: [t, ours.get(p, t)] for p, t in learned(mod, run, alone=True).items()}
        (TIMES / 'alone').mkdir(parents=True, exist_ok=True)
        (TIMES / 'alone' / f'{mod.id}.json').write_text(json.dumps({p: slow[p] for p in sorted(slow) if p in there}) + '\n')
        now = {**times(mod.id)[0], **{p: t for run in args.learn for p, t in learned(mod, run).items()}}
        (TIMES / 'ours').mkdir(parents=True, exist_ok=True)
        file = TIMES / 'ours' / f'{mod.id}.json'
        ours = {**(json.loads(file.read_text()) if file.exists() else {}), **{p: t for run in args.learn for p, t in learned(mod, run, ours=True).items()}}
        file.write_text(json.dumps({p: ours[p] for p in sorted(ours) if p in there}, indent=1) + '\n')
        (TIMES / f'{mod.id}.json').write_text(json.dumps({p: now[p] for p in sorted(now) if p in there}, indent=1) + '\n')
        print(f'{sum(p in now for p in there)} of {len(there)} pieces have a time')
        return 0
    if len(args.what) < 3 or not args.what[-2].isdigit() :
        parser.error('which mods, how many computers, and which folder?')
    *names, computers, folder = args.what
    mods, folder = [checks.Mod(name, env, Path()) for name in dict.fromkeys(names)], Path(folder)
    groups, guessed = pile(mods, int(computers), [*args.without, *args.kept], args.recorded, args.just)
    groups, sound = hand_sound(groups, sound_plays(mods, groups), frozenset().union(*(gives_sound(mod, times(mod.id)[0]) for mod in mods)))
    folder.mkdir(parents=True)
    named = [{'number': f'{n:02}', 'mod': mod, 'about': about(seconds, group), 'pieces': group, 'gives': gives or sound_given or '', 'gets': ' '.join([*gets, *sound_got])}
             for n, ((seconds, mod, group), (gives, gets), (sound_given, sound_got)) in enumerate(zip(groups, handing(groups), sound), 1)]
    (folder / 'all.json').write_text(json.dumps(named))
    for number, (seconds, mod, group) in enumerate(groups, 1):
        (folder / f'{number:02}.json').write_text(json.dumps(group, indent=1))
        print(f'{number:02}: about {seconds / 60:.0f} min, {mod}, {len(group)} pieces: {", ".join(group)}'[:400] + (f'. Plays the sound game for others: {sound[number - 1][0]}' if sound[number - 1][0] else ''))
    cuts = {(mod, cut.read(p)[0]) for _, mod, g in groups for p in g if cut.read(p)[2] > 1}
    print(f'{len(groups)} computers, the longest about {max(groups)[0] / 60:.0f} min. Every piece once, {len(cuts)} of them cut in parts.'
          + (f' Left out: {", ".join(args.without)}.' if args.without else '') + (f' No time yet, so a guess: {", ".join(guessed)}'[:600] if guessed else ''))
    return 0


if __name__ == '__main__':
    sys.exit(main())
