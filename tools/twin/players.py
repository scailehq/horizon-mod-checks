"""The players of a script: joins them, does what the script says they do, and reads them.

`players = ["Anna"]` in a case makes a player for it. A step that starts with `!Anna` is something
Anna does with her own mouse and keys, and `player`, `menu` and `heard` watch her.
"""
import collections
import hashlib
import json
import re
import time
import uuid
from pathlib import Path

import compare
import messages
from bot import Bot, BotError, string
from servers import ENTITY
from until import NotDone, until

# What is kept of a player's data. The rest differs between Minecraft versions, or by the clock.
DYING = 20  # turns somebody who died is still there, in both games
KEPT = ('Inventory', 'equipment', 'EnderItems', 'Health', 'XpLevel', 'XpTotal', 'Dimension', 'Pos', 'playerGameType')
MODES = ('survival', 'creative', 'adventure', 'spectator')
ACTIONS = {'use', 'use_on', 'dig', 'hold', 'click', 'button', 'rename', 'close', 'drop', 'say', 'walk', 'step', 'drive', 'glide', 'respawn',
           'message', 'sneak', 'look', 'pick', 'join', 'leave', 'chat', 'signed', 'key'}
REGION_ECHO = re.compile(r'\[\["chat\.type\.admin", \{[^}]*\}, \[\[\["Player", ')


def parse(step, labels):
    """`!Anna click 37 0 shift` as (Anna, click, [37, 0, shift])."""
    name, _, rest = step[1:].partition(' ')
    action, _, rest = rest.partition(' ')
    if name not in labels or action not in ACTIONS:
        raise ValueError(f'no player or no action: {step!r}')
    return name, action, [rest] if action in ('say', 'rename', 'message', 'chat', 'signed') else rest.split()


class Players:
    """Everybody one script has on one server."""

    def __init__(self, server, channels=(), hotbar_first=None, messages=None, own_data=None):
        self.server, self.channels, self.hotbar_first, self.bots, self.reports = server, channels, hotbar_first, {}, None
        self.own_data = own_data
        self.messages = messages or {}
        self.left = {}  # {who left in the middle of a situation: when the game last saved them before that}
        self.fallen = set()  # who was dead when everything last settled

    @staticmethod
    def name(slot, label):
        return f'{label}_{slot}' if slot >= 0 else f'{label}_r{-slot}'

    def know_names(self):
        """Reads once how this Minecraft version numbers what it sends."""
        if self.reports:
            return
        folder = Path(self.server.setup['reports'])
        names = json.loads((folder / 'registries.json').read_text())
        self.packets = json.loads((folder / 'packets.json').read_text())
        self.reports = {
            kind: {v['protocol_id']: k for k, v in names[f'minecraft:{kind}']['entries'].items()}
            for kind in ('item', 'menu', 'data_component_type', 'entity_type')}

    def join(self, slot, label, middle, mode='survival'):
        self.know_names()
        setup, name = self.server.setup, self.name(slot, label)
        brand = 'horizon' if self.server.engine == 'Horizon' else 'neoforge' if setup['mods'] else 'vanilla'
        bot = Bot(self.server.port, name, self.packets, setup['protocol'], brand,
                  self.channels if brand == 'neoforge' else (), self.reports, self.hotbar_first if brand == 'neoforge' else None)
        bot.messages = messages.readers(self.messages, brand == 'horizon')
        bot.own_data = self.own_data
        self.bots[slot, label] = bot
        bot.join()
        if middle:
            # Horizon's console sometimes doesn't reach a player who is just being given to a region.
            for _ in range(60):
                self.server.run(f'gamemode {mode} {name}')
                found = self.server.data(self.server.run(f'data get entity {name}'), ENTITY)
                if found and found[0].get('playerGameType') == MODES.index(mode):
                    break
                time.sleep(0.05)
            else:
                raise BotError(f'{name} never got to {mode} mode')
            for _ in range(60):
                if 'No entity was found' not in self.server.run(
                        f'tp {name} {middle[0]} {middle[1]} {middle[2]} 0 0'):
                    break
                time.sleep(0.05)
            bot.wait(lambda: max(abs(a - b) for a, b in zip(bot.position, middle)) < 0.1, 'way to its place')
        self.settle([bot])

    def saved(self, name):
        """When the game last wrote down what this player has, or None."""
        number = uuid.UUID(bytes=hashlib.md5(f'OfflinePlayer:{name}'.encode(), usedforsecurity=False).digest(), version=3)
        found = [file.stat().st_mtime_ns for file in (self.server.folder / 'world').glob(f'play*/**/{number}.dat')]
        return max(found, default=None)

    def wait_saved(self, who):
        """Somebody who comes back comes back after the game saved them. With regions Horizon lets them in before that, as somebody older or
        new. That is Horizon's own, and a mod can't help it. A game that never saves them shows that in the readings."""
        if who in self.left:
            before = self.left.pop(who)
            try:
                until(lambda: self.saved(self.name(*who)) not in (None, before), 'who left was saved', 20)
            except NotDone as error:
                print(f'{self.server.engine}, {self.name(*who)}: {error}', flush=True)

    def everyone_quiet(self):
        """Forgets what was said so far, such as who joined."""
        for bot in self.bots.values():
            bot.heard.clear()
            bot.above.clear()
            bot.chat.clear()

    def say_where(self):
        """Everybody says where they stand, as a real game does every second, also when it stands still. In Java nobody sees
        a mob or another player before that: someone who came in with land that wasn't sent yet heard nothing about them."""
        here = [bot for bot in self.bots.values() if bot.open]
        self.settle(here)
        for bot in here:
            bot.stand(ground=bot.on_ground)
        self.settle(here)

    def settle(self, bots):
        """Waits until the server did what these players sent, and told them what came of it."""
        for _ in range(2):
            for bot in bots:
                if bot.open:
                    bot.ask()
            for bot in bots:
                if bot.open:
                    try:
                        bot.wait_answered()
                    except BotError as error:
                        bot.log.append(str(error))
            self.server.turns(2)
        if out := [bot.name for bot in bots if not bot.open]:  # thrown out. The others hear of it a turn or two later
            try:
                until(lambda: not set(out) & set(re.findall(r'\w+', self.server.run('list').partition(':')[2])), f'{", ".join(out)} had left', 20)
            except NotDone as error:
                print(f'{self.server.engine}: {error}', flush=True)
            self.server.turns(2)
        fell = {bot for bot in bots if bot.open and bot.health is not None and bot.health <= 0}
        for bot in fell - self.fallen:
            self.wait_gone(bot)
        self.fallen = self.fallen - set(bots) | fell

    def wait_gone(self, bot):
        """Players go on while the world stands still: who dies is there for DYING of its own turns more, and things they wear with them. The player's
        own statistics say how many it had. Counting the server's turns was wrong on GitHub's computers: a player had fewer."""
        def turns():
            bot.ask()
            bot.wait_answered()
            return bot.turns
        try:
            begin = turns()
            until(lambda: turns() >= begin + DYING, f'{bot.name}, who died, was gone', 20)
        except (BotError, NotDone) as error:
            print(f'{self.server.engine}: {error}', flush=True)
        self.server.turns(2)

    def act(self, slot, step, labels, middle):
        label, action, args = parse(step, labels)
        if action == 'join':
            self.wait_saved((slot, label))
            return self.join(slot, label, None)
        bot = self.bots[slot, label]
        if not bot.open:
            return None  # thrown out: the readings show it from then on
        try:
            if action == 'use_on':
                at = [int(m + float(a)) if m >= 0 else int(m + float(a) - 0.999) for m, a in zip(middle, args)]
                bot.use_on(*at, *map(int, args[3:]))
            elif action == 'pick':
                at = [int(m + float(a)) if m >= 0 else int(m + float(a) - 0.999) for m, a in zip(middle, args)]
                bot.pick(*at, args[3:] == ['whole'])
            elif action == 'sneak':
                bot.sneak(args == ['on'])
            elif action == 'look':
                bot.look(*map(float, args))
            elif action == 'dig':
                self.dig(bot, [int(m + float(a)) if m >= 0 else int(m + float(a) - 0.999) for m, a in zip(middle, args)], *map(int, args[3:]),
                         [other for (own, _), other in self.bots.items() if own == slot and other is not bot])
            elif action == 'click':
                place = args[0]
                if place.startswith('hotbar.'):  # the nine last places, in a window of any size
                    place = int(place.removeprefix('hotbar.')) + (max(bot.slots, default=44) - 8 if bot.menu else 36)
                bot.click(int(place), *map(int, args[1:2]), *args[2:])
            elif action == 'drop':
                bot.drop(args == ['all'])
            elif action == 'say':
                bot.command(args[0])
            elif action in ('chat', 'signed'):
                words = args[0]
                for name in labels:
                    words = words.replace(f'@@{name}@@', self.name(slot, name))
                if action == 'chat':
                    bot.talk(words.removeprefix('signed: '), words.startswith('signed: '))
                else:
                    parts, _, words = words.partition(' ')
                    bot.signed_command(words, *(part for part in parts.split(',') if part != '-'))
            elif action == 'key':
                bot.tell_key()
            elif action == 'message':
                channel, _, words = args[0].partition(' ')
                for name in labels:
                    words = words.replace(f'@@{name}@@', self.name(slot, name))
                channel, data = messages.send(self.messages, channel, words, bot.brand == 'horizon', {name: number for number, name in self.reports['item'].items()})
                bot.send('custom_payload', string(channel) + data)
            elif action == 'walk':
                bot.walk(*map(float, args))
            elif action == 'step':
                bot.stand(*map(float, args[:3]), ground=args[3:] != ['air'])
            elif action == 'drive':
                bot.drive(*(m + float(a) for m, a in zip(middle, args)))
            elif action == 'use' and args:
                bot.use(1)
            elif action == 'close':
                bot.close_menu()
            elif action == 'leave':
                self.left[slot, label] = self.saved(bot.name)
                bot.leave()
            else:
                getattr(bot, action)(*(args if action == 'rename' else map(int, args)))
        except (BotError, OSError) as error:
            bot.log.append(str(error))
        if action != 'leave':
            self.settle([bot])
        return None

    def dig(self, bot, place, side, ticks, watchers):
        """Digs a block for as many ticks as it should take, and tells the player whether it's gone. A player's own computer
        counts the time too, and 26.4.1 believes it. So how fast the server thinks the block breaks is only in the cracks that
        it shows to somebody else who is near: they go from 0 to 9, as evenly as the time."""
        gone = f'execute if block {place[0]} {place[1]} {place[2]} minecraft:air'
        rate = getattr(self.server, 'rate', None)
        if rate:  # a stopped game runs its players much faster
            self.server.run('tick rate 20')
        try:
            bot.stand()  # else Horizon counts a player who never moved as in the air, who is five times as slow
            time.sleep(0.15)
            begin = time.time()
            number = bot.dig(*place, side)
            if ticks:
                time.sleep(ticks / 20)
                bot.dig(*place, side, True)
            while 'Test passed' not in self.server.run(gone):
                if time.time() > begin + ticks / 20 + 2:
                    bot.heard.append('dug, but the block is still there')
                    return
                time.sleep(0.05)
            bot.heard.append('dug')
            for other in watchers:
                seen = [(when, far) for when, where, far in list(other.cracks) if where == number and when >= begin and 0 <= far <= 9]
                if ticks < 20 or len(seen) < 2:
                    continue
                whole = (seen[-1][0] - seen[0][0]) / (seen[-1][1] - seen[0][1]) * 10 * 20
                # Compared as loosely as it's measured: 27 ticks in place of 28 is this computer, not how the game digs. So the words don't decide either
                near = abs(whole / ticks - 1) < 0.25
                other.heard.append({'said': f'the cracks take about {ticks} ticks' if near else f'the cracks take {whole:.0f} ticks and not {ticks}',
                                    'about': round(whole, 1), 'within': round(whole / 4, 1)})
        finally:
            if rate:
                self.server.run(f'tick rate {rate}')

    def held(self, answer):
        """What a player has on them, from what the console says of them."""
        found = self.server.data(answer, ENTITY)
        return [found[0].get(key) for key in ('Inventory', 'equipment', 'EnderItems')] if found else []

    def in_menus(self, slot):
        """What lies in the menus these players have open and on their pointers. The last 36 slots are their own pockets."""
        out = []
        for (own, _), bot in self.bots.items():
            if own == slot and bot.menu:
                rest = [bot.slots.get(n) for n in range(max(0, len(bot.slots) - 36))]
                out += [{'id': one[0], 'count': one[1]} for one in [*rest, bot.carried] if isinstance(one, list)]
        return out

    def kept(self, slot, label, answer):
        """What is compared of what the console says of a player."""
        found = self.server.data(answer, ENTITY)
        if not found:
            return {'gone': self.bots[slot, label].error or 'left'}
        return {key: found[0].get(key, compare.MISSING) for key in KEPT}

    def read(self, slot, kind, label):
        """What this player sees or heard."""
        bot = self.bots[slot, label]
        if kind == 'menu':
            return bot.seen_menu()
        if kind == 'numbers':
            return bot.seen_numbers()
        if kind == 'above':
            return list(bot.above)
        others = [other.name for (s, _), other in self.bots.items() if s != slot]
        own = re.compile(rf'\b({"|".join(map(re.escape, others))})\b') if others else None
        # With regions on, Horizon tells operators what the console did in a region, as if a "Player"
        # had done it, also when they shouldn't be told. That is Horizon itself: `tp` and `setblock` do it too.
        return [said for said in list(bot.chat if kind == 'chat' else bot.heard)
                if not (own and own.search(json.dumps(said))) and not REGION_ECHO.match(json.dumps(said))]

    def leave(self, slots):
        for (slot, _), bot in self.bots.items():
            if slot in slots:
                bot.leave()


def check(case, known=None):
    """Finds a mistyped player before any server starts."""
    labels = case.get('players', [])
    for label in labels:
        if not re.fullmatch(r'[A-Za-z]{1,12}', label):
            raise ValueError(f'{label!r} cannot be a player')
    for step in [*case.get('do', []), *(s for step in case.get('step', []) for s in step['do'])]:
        if step.startswith('!') and not re.match(r'!((wait|files|gone|settings) |reload$)', step):
            _, action, args = parse(step, labels)
            if action == 'sneak' and args not in (['on'], ['off']):
                raise ValueError(f'sneak takes on or off: {step!r}')
            if action == 'message':
                channel, _, words = args[0].partition(' ')
                if channel not in (known or {}):
                    raise ValueError(f'`messages` has no {channel!r}')
                for ours in (False, True):
                    messages.send(known, channel, words, ours, collections.defaultdict(int))  # any item: which ones there are only a game knows
    for watch in case['watch']:
        kind, _, label = watch.partition(' ')
        if kind in ('player', 'menu', 'numbers', 'heard', 'chat', 'above') and label not in labels:
            raise ValueError(f'nobody called {label!r}')
