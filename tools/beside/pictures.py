#!/usr/bin/env python3
"""The same looks at every mod, in the real Java window and in ours, without anybody writing them down for a mod. (dashboard, P2CR)

    pictures.py MOD --out DIR [--only NAME ...] [--part 2/3]     # opens both windows, looks, closes them, and writes DIR/pictures.json
    pictures.py MOD --out DIR --piece 'hand 2 of 3' ...          # only these, as looks.py names them
    pictures.py MOD --out DIR --open                             # the same with windows that `windows.py MOD start` opened, and leaves them open

What is looked at: every block from two sides and once in the dark, every item in the inventory, in the hand, in an item frame and on somebody's
head, its text (also with Shift), the mod's things in the creative inventory's search, what opens with a click on each
block, with each item in the hand and with each of the mod's keys, and Minecraft's own windows, in which a mod can put something.

A difference counts when it is seen twice: the second time each window gives several pictures, and a dot is only wrong when it fits none of the
other game's. So what moves (a flame, a glint) is no wrong alarm. Two dots are the same when they are FAR apart at most, and dark ones
when they differ less than DARK of their brightness: 6 of 255 is nothing beside white and a lot beside black.

What is meant to look different stands in tools/twin/ordinary/MOD.toml: [[fine]] with `name`, `dots` (how many at most), `row` of PORT.md and `why`.
"""
import argparse
import faulthandler
import json
import re
import shutil
import sys
import time
import tomllib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from PIL import Image, ImageChops

import looks as looks_of
import windows
from windows import CELLS, EYES, HIGH, MANY, MANY_FAR, WIDE, Window, both

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'twin'))
import everyday as ordinary  # noqa: E402
from until import NotDone, until  # noqa: E402

FAR, DARK, LITTLE = 30, .28, 6
CLOSE = 2.4  # blocks away, for a second look
STILL = 2  # of 255, how much a dot may change in a picture where nothing moves
FRAMES = 6  # pictures of each game in a second look
LONGER = 20  # and in the last one
IN_HAND = 40  # dots: some faces lie in one place, and GitHub's computers round them otherwise
CHANGED = 12  # how much a dot has to change to count as new
LOOKS = 8  # of one block at most, and two of one that only has another colour than a block before it
GLASS = 'minecraft:black_concrete'
FRAME_VIEW = (4.5, 260 + 2 - EYES + .5, 9.3, 180, 0)


# -- two pictures

def numbers(picture):
    import numpy
    return numpy.asarray(picture, dtype=numpy.int16)


def wrong(ones, others):
    """A picture that is white where nothing that one game showed fits anything that the other showed."""
    import numpy
    from PIL import Image
    out = None
    for one in map(numbers, ones):
        for other in map(numbers, others):
            apart = abs(one - other).max(2)
            light = numpy.maximum(one.max(2), other.max(2))
            here = (apart > FAR) | ((apart > LITTLE) & (apart > DARK * light))
            out = here if out is None else out & here
    return Image.fromarray((out * 255).astype('uint8'), 'L')


def settled(w, longest=1.6, where=(0, 0, WIDE, HIGH), hide=None):
    """The picture once nothing moves any more in this part of it, or what there is after a while. The player's figure, `hide`, always
    moves, and the light in a room goes up and down by one all the time: waiting for that took most of the time that pictures took."""
    def still(one, other):
        apart = ImageChops.difference(one, other)
        if hide:
            apart.paste(0, hide)
        return max(most for _, most in apart.crop(where).getextrema()) <= STILL
    from PIL import ImageChops
    time.sleep(.25)  # what was just done has to be drawn first
    last, end = w.picture(), time.time() + longest
    while True:
        time.sleep(.12)
        now = w.picture()
        if still(now, last) or time.time() >= end:
            return now
        last = now


def bright(picture):
    """How light a picture is as a whole, from 0 to 255."""
    from PIL import ImageStat
    return round(ImageStat.Stat(picture.convert('L')).mean[0])


STUCK = 300  # seconds without anything new, and then it ends and says where it stood. On January 2, 2027 a computer stood still for 25 minutes


class Looks:
    """Collects what was looked at."""
    def __init__(self, two, out, notes=None):
        self.two, self.out, self.found, self.notes, self.seconds = two, out, [], notes or {}, {}
        self.fine = {one['name']: one for one in self.notes.get('fine', ())}

    def do(self, job, *more):
        faulthandler.dump_traceback_later(STUCK, exit=True)  # begins anew with everything that is done
        return both(self.two, job, *more)

    def changed(self, since, longest=2.5, hide=None):
        """Waits until each window shows something else than it did. Not for ever: some things show nothing."""
        def wait(w, old):
            def apart():
                found = windows.difference(old, w.picture(), CHANGED)
                if hide:
                    found.paste(0, hide)
                return windows.dots(found)
            try:
                until(lambda: apart() > MANY, 'something new in the window', longest)
            except NotDone:
                pass
        with ThreadPoolExecutor(2) as pool:
            list(pool.map(wait, self.two, since))

    def seen(self, name, boxes=None, most=MANY, only_new=None, settle=True, hide=None, count=windows.dots, last=True):
        """Compares what both windows show now. `boxes` {what: part of the picture}. `only_new`: the pictures from before, and only what changed since counts."""
        boxes = boxes or {name: (0, 0, WIDE, HIGH)}

        where = [edge(at) for edge, at in zip((min, min, max, max), zip(*boxes.values()))]  # the name of an item at the bottom fades for two seconds

        def look(w):
            return settled(w, where=where, hide=hide) if settle else w.picture()

        def bare_of(pictures):
            for picture in pictures if hide else ():
                picture.paste(0, hide)
            return pictures

        def compared(ones, others):
            """What doesn't fit. Of a picture with a before, only where either game changed something since."""
            apart = wrong(ones, others)
            if only_new:
                new = None
                for old, film in zip(only_new, (ones, others)):
                    for picture in film:
                        here = windows.difference(old, picture, CHANGED)
                        new = ImageChops.lighter(new, here) if new else here
                apart = ImageChops.darker(apart, new)
            return apart
        one, other = bare_of(self.do(look))
        apart, off = compared([one], [other]), {}
        much = {what: count(apart.crop(box)) for what, box in boxes.items()}
        for wait in (.8, 2.5) if last else (.8,):  # look again, for longer, and when the land was still being drawn
            if all(n <= most for n in much.values()):
                break
            time.sleep(wait)

            def film(w, slowly=last and wait > 1):  # a banner takes five seconds to wave once
                out = []
                for _ in range(LONGER if slowly else FRAMES):
                    out.append(w.picture())
                    time.sleep(.25 if slowly else .12)
                return out
            films = [bare_of(film) for film in self.do(film)]
            (one, *_), (other, *_) = films
            apart = compared(*films)
            much = {what: count(apart.crop(box)) for what, box in boxes.items()}
        file = f'{re.sub(r"[^a-z0-9]+", "-", name.lower()).strip("-")}.png'
        for what, n in much.items():
            allowed = self.fine.get(what, {})
            off[what] = n > max(most, allowed.get('dots', 0))
            if last or not off[what]:  # what somebody looks at again from near isn't decided yet
                self.found.append({'name': what, 'same': not off[what], 'dots': n, **({'why': allowed['why']} if n > most and not off[what] else {}), **({'picture': file} if n > most else {})})
        if any(n > most for n in much.values()):
            windows.beside(one, other, apart, self.out / file)
        else:
            (self.out / file).unlink(missing_ok=True)  # from a look further away
        return off

    def missing(self, name, where):
        self.found.append({'name': name, 'same': False, 'dots': 0, 'missing': f'{where} doesn\'t know it, so it wasn\'t compared'})


# -- what is looked at. Each gets (looks, the mod, its blocks, its items)

def chosen(mod, all_looks):
    """[(block, look)]: every look of a block up to LOOKS of them, in which every word it has is there. Of blocks of one kind the first has all, the others two."""
    by, kinds, out = {}, set(), []
    for block, look in all_looks:
        by.setdefault(block, []).append(look)
    for block, looks in by.items():
        kind = (mod.kind(block), tuple(looks))
        most = 2 if kind in kinds and len(looks) > 2 else LOOKS
        kinds.add(kind)
        if len(looks) > most:
            left, some = {pair for look in looks for pair in look.split(',')}, []
            while len(some) < most:
                best = max((look for look in looks if look not in some), key=lambda look: (len(left & set(look.split(','))), look == looks[len(some) * len(looks) // most]))
                some.append(best)
                left -= set(best.split(','))
            looks = some
        out += [(block, look) for look in looks]
    return out


def of(things, part, size):
    """The pieces of `size` of these things that this part of the work looks at: [(number, things)]."""
    number, parts = part
    return [(n, some) for n, some in enumerate(things[at:at + size] for at in range(0, len(things), size)) if n % parts == number - 1]


def put(w, part):
    w.run('fill -1 259 -1 12 263 12 air strict')
    for (x, y, z), (block, look) in zip(CELLS, part):
        w.run(f'setblock {x} {y} {z} {block}[{look}] strict')
    w.run('kill @e[type=item]')


def stand(w, view):
    x, y, z = windows.place(view)
    yaw, pitch = windows.VIEWS[view]
    w.run(f'tp {{me}} {x:.3f} {y - EYES:.3f} {z:.3f} {yaw} {pitch}')
    time.sleep(.5)  # the land is drawn anew


def near(looks, block, look, view, words, before=()):
    """One block alone, from close by. From afar an edge can fall on this dot in one game and on the next in the other. What is really
    wrong only gets bigger from near, so here it has to be three dots wide and high."""
    looks.do(put, [(block, look)])
    x, y, z = CELLS[0]
    yaw, pitch = windows.VIEWS[view]
    ahead = [b - a for a, b in zip(windows.place(view), windows.CENTRE)]
    name = f'{block}[{look}]{words}'
    for close in (CLOSE, CLOSE * .87):  # from a little nearer every edge falls on other dots, and only what is really wrong stays
        at = [p + .5 - step * close / windows.AWAY for p, step in zip((x, y, z), ahead)]
        old = looks.do(Window.picture)
        looks.do(lambda w: (w.run(f'tp {{me}} {at[0]:.3f} {at[1] - EYES:.3f} {at[2]:.3f} {yaw} {pitch}'), [w.run(c) for c in before]))
        looks.changed(old)
        off = looks.seen(name, {name: (WIDE // 2 - HIGH // 2, 0, WIDE // 2 + HIGH // 2, HIGH)}, most=0, count=windows.squares, last=close != CLOSE)
        if not off[name]:
            break
    return off


def far_then_near(looks, name, some, view, words, before=()):
    """All of them at once, and then each that looks different there by itself."""
    boxes = cells(some, view, words)
    off = looks.seen(name, boxes, MANY_FAR, last=False)
    for block, look in some:
        if off[f'{block}[{look}]{words}']:
            near(looks, block, look, view, words, before)
    return off


def cells(part, view, words=''):
    return {f'{block}[{look}]{words}': windows.around([p + .5 for p in cell], view) for cell, (block, look) in zip(CELLS, part)}


def blocks(looks, mod, all_looks, items, part):
    bare(looks)
    for number, some in of(chosen(mod, all_looks), part, len(CELLS)):
        looks.do(put, some)
        asked = {f'execute if block {x} {y} {z} {block}[{look}]': (block, look) for (x, y, z), (block, look) in zip(CELLS, some)}
        for w, unknown in zip(looks.two, looks.do(lambda w: w.knows(asked))):  # before anything is looked at from near: then it stands alone
            for one in sorted(unknown):
                looks.missing('{}[{}]'.format(*asked[one]), w.name)
        for view in windows.VIEWS:
            looks.do(stand, view)
            if any(far_then_near(looks, f'blocks {number} {view}', some, view, f' from {view}').values()):
                looks.do(put, some)
    dressed(looks)


def dark(looks, mod, all_looks, items, part):
    """One look of each block in a room with little light: what glows by itself, and the shadows on it."""
    bare(looks)
    looks.do(lambda w: [w.run(c) for c in ('effect clear {me} night_vision', 'time set midnight', f'fill -9 246 -9 18 246 18 {GLASS}', f'fill -9 275 -9 18 275 18 {GLASS}')])
    one_each = list({block: (block, look) for block, look in reversed(chosen(mod, all_looks))}.values())[::-1]
    try:
        for number, some in of(one_each, part, len(CELLS)):
            looks.do(put, some)
            looks.do(lambda w: w.run('fill 0 263 0 8 263 8 light[level=7]'))
            looks.do(stand, 'above')
            far_then_near(looks, f'dark {number}', some, 'above', ' in the dark', ('fill 0 263 0 8 263 8 light[level=7]',))
    finally:
        looks.do(lambda w: [w.run(c) for c in ('time set noon', 'fill -9 246 -9 18 246 18 glowstone', 'fill -9 275 -9 18 275 18 glowstone', 'effect give {me} night_vision infinite 0 true', 'fill -1 259 -1 12 263 12 air strict')])
        dressed(looks)


def bare(looks):
    """Only the land, without the bars at the bottom."""
    looks.do(lambda w: w.run('gamemode spectator {me}'))
    looks.do(Window.hide_bars)


def dressed(looks):
    looks.do(Window.hide_bars)


def no_arm(looks):
    """Nothing of the player in the picture: an arm still swings or sinks a little after everything else is at rest."""
    looks.do(windows.ready_for_items)
    looks.do(lambda w: (w.run('effect give {me} invisibility infinite 0 true'), w.run('effect give {me} night_vision infinite 0 true'), w.select(9), time.sleep(1.5)))  # the new light reaches the last corner late


ONE_LINE = '[tooltip_display={split_lines:false}]'  # the newer game breaks a name of more than 170 dots in two lines, also its own


def held(looks, part, size, ours=''):
    """Fills the bag with some items, and says which ones a game doesn't know."""
    unknown = [set(one) for one in looks.do(lambda w: windows.fill(w, [one + ours * (w.name != 'Java' and one != 'minecraft:air')
                                                                       for one in ([*part[:8], 'minecraft:air', *part[8:]] if size > 9 else part)]))]
    unknown = [{one.partition('[')[0] for one in ones} for ones in unknown]  # the ninth place is the one in the hand
    for w, ones in zip(looks.two, unknown):
        for item in sorted(ones - set.intersection(*unknown)):  # what neither knows, such as a name that only the original's files have, is the same
            looks.missing(item, w.name)


def icons(looks, mod, all_looks, items, part):
    no_arm(looks)
    for number, some in of(items, part, 35):
        held(looks, some, 35)
        looks.do(lambda w: (w.inventory(), w.move(9, 9), w.move(5, 5)))
        boxes = {}
        for at, item in enumerate(some):
            x, y = windows.slot(at + (at > 7))
            boxes[f'{item} in the bag'] = (x - 18, y - 18, x + 18, y + 18)
        looks.seen(f'icons {number}', boxes)
        looks.do(Window.close)
    looks.do(lambda w: w.run('clear {me}'))


AGAIN = 6  # texts of 35 that are looked at again alone, half a minute each. When nearly all looked different a computer went on for over an hour (January 2, 2027)
AT_THE_LEFT = 0, 8, 17, 26  # the bag's first column: a long text has room there, and four go at once


def texts(looks, mod, all_looks, items, part):
    """What stands beside the mouse, and the same with Shift. Not with F3+H: that counts an item's parts, and the newer game gives each a few more.
    What differs is looked at again in the first column: where the text has no room at the right, the newer game moves it a little less to the left."""
    no_arm(looks)

    def read(some, last, places=range(35)):
        off, bag = [], dict(zip(places, some))
        held(looks, [bag.get(at, 'minecraft:air') for at in range(max(bag) + 1)], 35, ONE_LINE)
        for how in ('', ' with Shift'):
            looks.do(lambda w: (w.inventory(), w.move(9, 9), w.move(5, 5)))
            empty = looks.do(settled)
            for picture in empty:
                picture.paste(0, windows.FIGURE)
            if how == ' with Shift':
                looks.do(lambda w: w.tool('keydown', 'shift'))
            for at, item in bag.items():
                old = looks.do(Window.picture)
                looks.do(lambda w: w.move(*windows.slot(at + (at > 7))))
                looks.changed(old, hide=windows.FIGURE)
                name = f'text {item}{how}'
                off += [item] * looks.seen(name, only_new=empty, hide=windows.FIGURE, last=last)[name]
            if how == ' with Shift':
                looks.do(lambda w: w.tool('keyup', 'shift'))
            looks.do(Window.close)
        return off
    for number, some in of(items, part, 35):
        off = list(dict.fromkeys(read(some, False)))
        if len(off) > 1:  # many long names stand at the right, or the window wasn't ready
            print(f'{len(off)} of {len(some)} texts are read again at the left: {", ".join(off[:5])}', flush=True)
            looks.found = [one for one in looks.found if one['name'] not in {f'text {item}{how}' for item in off for how in ('', ' with Shift')}]
            no_arm(looks)
            off = list(dict.fromkeys(item for at in range(0, len(off), 4) for item in read(off[at:at + 4], False, AT_THE_LEFT)))
        for item in off:
            looks.found = [one for one in looks.found if one['name'] not in (f'text {item}', f'text {item} with Shift')]
        for item in off[:AGAIN]:
            read([item], True)
        for item in off[AGAIN:]:
            looks.found.append({'name': f'text {item}', 'same': False, 'dots': 0, 'missing': f'different beside {len(off) - 1} others, and only {AGAIN} were looked at again alone'})
    looks.do(lambda w: w.run('clear {me}'))


def hand(looks, mod, all_looks, items, part):
    """In the right hand, as the player sees it."""
    looks.do(windows.ready_for_items)
    looks.do(lambda w: (w.run('effect give {me} night_vision infinite 0 true'), w.run('fill 0 260 7 8 263 7 white_concrete'), w.run('tp {me} 4.5 260 4.5 0 0')))
    looks.do(lambda w: (w.run('clear {me}'), w.select(9)))
    empty = looks.do(settled)
    for number, some in of(items, part, 9):
        held(looks, some, 9)
        for at, item in enumerate(some):
            looks.do(lambda w: w.select(at + 1))
            looks.changed(empty)  # the arm comes up
            looks.seen(f'{item} in the hand', {f'{item} in the hand': (WIDE // 2, 0, WIDE, HIGH - 70)}, most=IN_HAND, count=windows.solid)  # two faces in one place: a line one dot wide
    looks.do(lambda w: (w.run('clear {me}'), w.run('fill 0 260 7 8 263 7 air')))


def shown(looks, mod, all_looks, items, part):
    """In an item frame, and on the head of an armor stand: 15 at once."""
    bare(looks)
    looks.do(lambda w: w.run('gamemode creative {me}'))  # who only watches sees what is invisible, and the stand itself is the game's own
    spots = [(x, y) for y in (264, 262, 260) for x in (8, 6, 4, 2, 0)]
    try:
        def look(number, some, last):
            """Whether all of them look the same. Without `last`, what doesn't is only said and looked at again later."""
            def hang(w):
                w.run('kill @e[type=!player]')
                w.run('fill -1 259 -1 12 266 12 air strict')
                w.run('fill -2 259 -1 10 266 -1 white_concrete')
                for (x, y), item in zip(spots, some):
                    w.run(f'summon item_frame {x} {y} 0 {{Facing:3b,Invisible:1b,Item:{{id:"{item}",count:1}}}}')
                w.run('setblock 4 260 5 barrier')
                w.run('tp {me} 4.5 261 5.6 180 0')

            def wear(w):
                w.run('kill @e[type=!player]')
                for (x, y), item in zip(spots, some):
                    w.run(f'summon armor_stand {x + .5} {y} 1.5 {{NoGravity:1b,Small:1b,Invisible:1b,equipment:{{head:{{id:"{item}",count:1}}}}}}')
            same = True
            for name, job in ((f'item frames {number}', hang), (f'on a head {number}', wear)):
                old = looks.do(Window.picture)
                looks.do(job)
                looks.changed(old)
                if looks.seen(name, most=MANY_FAR, last=last)[name] and not last:
                    print(f'{name} is looked at again later. How bright Java and ours are: {looks.do(lambda w: bright(w.picture()))}', flush=True)
                    same = False
            return same
        pieces = of(items, part, len(spots))
        # Six in a row were once wrong all over, and right again after three minutes: a busy computer hadn't drawn the wall (January 2, 2027)
        for number, some in [one for one in pieces if not look(*one, False)]:
            looks.found = [one for one in looks.found if one['name'] not in (f'item frames {number}', f'on a head {number}')]
            look(number, some, True)
    finally:
        looks.do(lambda w: (w.run('kill @e[type=!player]'), w.run('fill -2 259 -1 12 266 12 air strict')))
        dressed(looks)


def search(looks, mod, all_looks, items, part):
    """All of the mod's things in the creative inventory."""
    if part[0] != 1:
        return
    looks.do(lambda w: (w.run('clear {me}'), w.run('gamemode creative {me}'), w.run('tp {me} 4.5 260 4.5 0 0')))
    for space in sorted({item.partition(':')[0] for item in items}):
        for step in (Window.inventory, lambda w: w.click(596, 80), lambda w: (w.write(f'{space}:'), w.move(5, 5))):
            old = looks.do(settled)
            looks.do(step)
            looks.changed(old)
        looks.seen(f'the search for {space}', {f'the search for {space}': (246, 136, 572, 282)})
        looks.do(Window.close)
    looks.do(lambda w: w.run('gamemode spectator {me}'))


TABS = {'building_blocks': (0, 0), 'colored_blocks': (1, 0), 'natural_blocks': (2, 0), 'functional_blocks': (3, 0), 'redstone_blocks': (4, 0),
        'tools_and_utilities': (0, 1), 'combat': (1, 1), 'food_and_drinks': (2, 1), 'ingredients': (3, 1), 'spawn_eggs': (4, 1)}  # where each is, and in which row


def last_ones(picture, many):
    """The last `many` things in the creative inventory, one beside the other. The older game has fewer of its own, so they lie in other places."""
    cells = [(250 + 36 * x, 140 + 36 * y, 282 + 36 * x, 172 + 36 * y) for y in range(5) for x in range(9)]
    full = [cell for cell in cells if sum(high - low for low, high in picture.crop(cell).getextrema()) > 20]
    out = Image.new('RGB', (36 * many, 32))
    for n, cell in enumerate(full[-many:]):
        out.paste(picture.crop(cell), (36 * n, 0))
    return out


def tabs(looks, mod, all_looks, items, part):
    """What the mod put into Minecraft's own tabs: the original lays it at their end, and facts.py sees to it that the list is right."""
    looks.do(lambda w: (w.run('clear {me}'), w.run('gamemode creative {me}'), w.run('tp {me} 4.5 260 4.5 0 0')))
    for name, many in looks.notes.get('minecrafts_tabs', {}).items():
        column, row = TABS[name.partition(':')[2]]
        for step in (Window.inventory, lambda w: w.click(260 + 54 * column, 400 if row else 80), lambda w: wheel(w, 400, 200, 150, 5)):
            old = looks.do(settled)
            looks.do(step)
            looks.changed(old)
        one, other = (last_ones(picture, many) for picture in looks.do(settled))
        apart = wrong([one], [other])
        dots = windows.dots(apart)
        file = f'{name.replace(":", "-")}.png'
        looks.found.append({'name': f'the end of {name}', 'same': dots <= MANY, 'dots': dots, **({'picture': file} if dots > MANY else {})})
        windows.beside(one, other, apart, looks.out / file) if dots > MANY else None
        looks.do(Window.close)
    looks.do(lambda w: w.run('gamemode spectator {me}'))


def opens(looks, mod, all_looks, items, part):
    """A click on each block and with each item, and each of the mod's keys: whatever comes up on the screen has to be the same."""
    no_arm(looks)
    first = {block: look for block, look in reversed(all_looks)}
    todo = [('a click on', block) for block in mod.some(sorted(first), mod.kind)] + [('a click with', item) for item in items if item not in first]
    each_opens(looks, mod, of(todo, part, 1))


def by_key(looks, mod, all_looks, items, part):
    """Each of the mod's own keys."""
    no_arm(looks)
    each_opens(looks, mod, of([('the key', name) for name in keys(looks, mod)], part, 1))


AT_IT = 'tp {me} 4.5 260 4.5 0 38'  # looks at the middle of the ground that the block stands on, so that a flat one is hit too


def wheel(w, x, y, turns, delay=250):
    """Java only knows where the mouse is when it moved twice in its window. And on these screens without a real mouse the newer game takes each
    turn for two, also in Minecraft's own lists, so Java gets twice as many."""
    for at in (x - 9, x):
        w.move(at, y)
        time.sleep(.3)
    w.tool('click', '--repeat', turns * (1 + (w.name == 'Java')), '--delay', delay, 5)
    time.sleep(.3)
    w.move(5, 5)


def in_it(looks, name, before):
    """What a window does with the keyboard and the wheel, and whether the player's own inventory is whole again after it."""
    def typed(w):
        w.write('abx')  # none of them does anything in Minecraft's own windows
        for key in ('Left', 'BackSpace', 'Tab', 'Down'):
            w.key(key)

    # The keys last: when the mouse moves after Tab, the newer game lets go of the button that was chosen, also in Minecraft's own windows
    for what, act in (('after the wheel', lambda w: wheel(w, WIDE // 2, HIGH // 2, 3)), ('after typing', typed)):
        old = looks.do(Window.picture)
        looks.do(act)
        looks.changed(old, longest=.5)
        looks.seen(f'{name}, {what}', most=2 * MANY_FAR, only_new=before)
    looks.do(Window.leave)
    old = looks.do(Window.picture)
    looks.do(Window.inventory)
    looks.changed(old)
    looks.do(lambda w: w.move(5, 5))
    looks.seen(f"Minecraft's own inventory after {name}", most=MANY_FAR, only_new=before)


def each_opens(looks, mod, todo):
    for number, ((how, what),) in todo:
        def ready(w):
            w.run('clear {me}')
            w.run('fill 3 260 5 5 263 8 air strict')
            w.run(AT_IT)
            if how == 'a click on':
                w.run(f'setblock 4 260 6 {what}')
            elif how == 'a click with':
                w.run(f'item replace entity {{me}} weapon.mainhand with {what}')
        old = looks.do(Window.picture)
        looks.do(ready)
        looks.changed(old, longest=.6)
        before = looks.do(settled)

        def act(w):
            if how == 'the key':
                w.key(keys(looks, mod)[what])
            else:
                w.click(WIDE // 2, HIGH // 2, 3)
        looks.do(act)
        looks.changed(before, longest=.8)
        looks.do(lambda w: w.move(5, 5))
        looks.seen(f'{how} {what}', most=2 * MANY_FAR, only_new=before)  # a whole screen, with all its far edges
        if any(windows.dots(windows.difference(old, new, CHANGED)) > WIDE * HIGH / 2 for old, new in zip(before, looks.do(Window.picture))):  # a window: all behind it is darker
            in_it(looks, f'{how} {what}', before)
        looks.do(Window.leave)
    looks.do(lambda w: (w.run('clear {me}'), w.run('fill 3 260 5 5 263 8 air strict')))


FULL = ('apple', 'bread', 'carrot', 'potato', 'stick', 'bone', 'string', 'feather', 'flint', 'coal', 'iron_ingot', 'gold_ingot', 'diamond', 'emerald', 'brick', 'paper', 'book',
        'arrow', 'bucket', 'egg', 'sugar', 'leather', 'snowball', 'stone', 'dirt', 'oak_planks', 'cobblestone')  # as many as a chest holds, all different


def usual(looks, mod, all_looks, items, part):
    """Minecraft's own windows with the mod in the game, empty and with something in every place, and the inventory again after them."""
    no_arm(looks)
    places = {'chest': 27, 'furnace': 3, 'hopper': 5, 'dispenser': 9}
    for how in ('', ' full'):
        for block in ('', 'crafting_table', 'chest', 'furnace', 'anvil', 'hopper', 'dispenser', ''):
            def ready(w):
                w.run(AT_IT)
                if block:
                    w.run(f'setblock 4 260 6 {block}' + (f'{{Items:[{",".join(f"{{Slot:{n}b,id:{chr(34)}minecraft:{what}{chr(34)},count:{n % 16 + 1}}}" for n, what in enumerate(FULL[:places[block]]))}]}}' if how and block in places else ''))
                if how:
                    for n in range(36):
                        w.run(f'item replace entity {{me}} container.{n} with {FULL[n % len(FULL)]} {n % 16 + 1}')
            looks.do(ready)
            old = looks.do(settled)
            looks.do((lambda w: w.click(WIDE // 2, HIGH // 2, 3)) if block else Window.inventory)
            looks.changed(old)
            looks.do(lambda w: w.move(5, 5))
            looks.seen(f"Minecraft's own {block or 'inventory'}{how}", most=MANY_FAR, only_new=old)
            looks.do(Window.leave)
            looks.do(lambda w: w.run('fill 3 260 5 5 263 8 air strict'))
            looks.do(lambda w: w.run('kill @e[type=item]'))
    looks.do(lambda w: w.run('clear {me}'))


def keys(looks, mod):
    """{what the mod calls it: the key} from the options that Java's game wrote: it knows every mod's own keys."""
    file, out = windows.client_folder() / 'options.txt', {}
    for name, key in re.findall(r'(?m)^key_(\S+?):key\.keyboard\.([a-z0-9]+)', file.read_text()) if file.exists() else ():
        if mod.id in name and key != 'unknown':
            out[name] = key
    return out


ALL = {'blocks': blocks, 'dark': dark, 'icons': icons, 'texts': texts, 'hand': hand, 'shown': shown, 'search': search, 'tabs': tabs, 'opens': opens, 'keys': by_key, 'usual': usual}


def play(mod_id, two, out, pieces):
    """`pieces` [(what, (this part, of so many))]."""
    jars = windows.quick.setup_of(mod_id)['java']['mods']
    all_looks, items = windows.of_the_original(jars[:1])
    notes = ordinary.NOTES / f'{mod_id}.toml'
    looks, mod = Looks(two, out, tomllib.loads(notes.read_text()) if notes.exists() else {}), ordinary.Mod(windows.quick.REPO / 'mods' / mod_id)
    for name, part in pieces:
        begin, job, name = time.time(), ALL[name], f'{name} {part[0]} of {part[1]}'
        looks.do(Window.leave)
        try:
            job(looks, mod, all_looks, items, part)
        finally:
            looks.seconds[name] = round(time.time() - begin, 1)
        print(f'{name}: {looks.seconds[name]} s, {sum(one["same"] for one in looks.found)} of {len(looks.found)} the same so far', flush=True)
    return looks


def main():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument('mod')
    ask.add_argument('--out', type=Path, required=True)
    ask.add_argument('--only', nargs='*', default=())
    ask.add_argument('--part', default='1/1')
    ask.add_argument('--piece', action='append', default=[])
    ask.add_argument('--open', action='store_true')
    args = ask.parse_args()
    pieces = [looks_of.read(piece) for piece in args.piece] or [(name, tuple(map(int, args.part.split('/')))) for name in ALL if not args.only or name in args.only]
    shutil.rmtree(args.out, ignore_errors=True)
    args.out.mkdir(parents=True)
    if not args.open:
        print(windows.start(args.mod), flush=True)
    try:
        two = [Window(name, windows.state_of(args.mod)) for name in windows.SCREENS]
        looks = play(args.mod, two, args.out, pieces)
    finally:
        if not args.open:
            windows.stop(args.mod)
    faulthandler.cancel_dump_traceback_later()
    (args.out / 'pictures.json').write_text(json.dumps({'seconds': looks.seconds, 'looks': looks.found}, indent=1))
    for one in looks.found:
        if not one['same']:
            print('DIFFERENT', one['name'], one.get('missing') or f'{one["dots"]} dots, {one["picture"]}')
    return any(not one['same'] for one in looks.found) or not looks.found


if __name__ == '__main__':
    sys.exit(main())
