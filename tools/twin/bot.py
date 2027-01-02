"""A player made of nothing but its network connection, for the Java and the Horizon server.

It answers what every game answers by itself, keeps what it was told, and does what a script says: use
an item, click a slot, close a menu, walk, die, leave. It draws nothing and predicts nothing. The
packets are the same in both games' versions, only their numbers differ; those come from the
report Mojang's own server writes (`packets.json`).
"""
import base64
import hashlib
import socket
import struct
import threading
import time
import uuid
import zlib


class BotError(RuntimeError):
    pass


# A public chat key that belongs to nobody, and a signature that is none. A server that looks at either throws the player out.
CHAT_KEY = base64.b64decode(
    'MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAxhgRQGIQN+Ax3uJP4yVpnczXfUy+Ckeqw0RUhtUtKGb5I677zmEtlKz6NhBX2gJyhldIPyBhI6/17Ea0ntvRRX'
    'TIpSTe227fXiN62uHJk76YF4reAdQM7yj7Wmc4J8psdDDOEUKB74gzcrSJloVwJ3vGBX5Y2HV11AAwRV3CN7V2x6Ar5klpYW9x0XkLMNxK35cH5tMGDlTGCGlLKNnhkm4m'
    'Ih8gjZVFd/IKuE5Qu3MfMFao3GsllaJMko3pmIqJxIYVmI4yyxE2K38DYLbGH9+YiXWAiIFf41RFSTMjvyNr6qp63Mjp0GD7fn9KOzcQy4BxfwqCwhDUkdwTnXhrAQIDAQ'
    'AB')
NO_SIGNATURE = b'\7' * 256
SEEN_NOTHING = b'\0' * 5  # which lines of others it saw; 0 as the sum says that it isn't told


class UnreadItem(Exception):
    """An item with data this file doesn't know the length of. Carries what is known of it."""


class Number(int):
    """The number of an entity in a mod's message. Each game counts for itself, so only who has it can be compared."""


def varint(value):
    value &= 0xffffffff
    out = bytearray()
    while value > 0x7f:
        out.append(value & 0x7f | 0x80)
        value >>= 7
    return bytes(out) + bytes([value])


def string(text):
    data = text.encode()
    return varint(len(data)) + data


class Reader:
    def __init__(self, data):
        self.data, self.at = data, 0

    def take(self, count):
        if self.at + count > len(self.data):
            raise BotError('a packet ended too early')
        self.at += count
        return self.data[self.at - count:self.at]

    def unpack(self, form):
        found = struct.unpack('>' + form, self.take(struct.calcsize('>' + form)))
        return found[0] if len(found) == 1 else found

    def varint(self):
        value = shift = 0
        while True:
            byte = self.take(1)[0]
            value |= (byte & 0x7f) << shift
            shift += 7
            if byte < 0x80:
                return value - (1 << 32) if value >= 1 << 31 else value

    def string(self):
        return self.take(self.varint()).decode()

    def nbt(self, kind=None):
        """One value as the network sends it: its kind, then the value without a name."""
        kind = self.unpack('B') if kind is None else kind
        if kind == 0:
            return None
        if kind in (1, 2, 3, 4, 5, 6):
            return self.unpack('bhiqfd'[kind - 1])
        if kind in (7, 11, 12):
            return [self.unpack({7: 'b', 11: 'i', 12: 'q'}[kind]) for _ in range(self.unpack('i'))]
        if kind == 8:
            return self.take(self.unpack('H')).decode('utf-8', 'surrogatepass')
        if kind == 9:
            inner, count = self.unpack('Bi')
            return [self.nbt(inner) for _ in range(count)]
        if kind == 10:
            out = {}
            while inner := self.unpack('B'):
                name = self.take(self.unpack('H')).decode()
                out[name] = self.nbt(inner)
            return out
        raise BotError(f'unknown NBT kind {kind}')


def plain(text):
    """A text component as one line: what it says, or its translation key and what goes in it."""
    if isinstance(text, list):
        return ''.join(plain(part) for part in text)
    if not isinstance(text, dict):
        return str(text)
    if '' in text:  # a plain string inside a mixed list
        return plain(text[''])
    said = text.get('text', '')
    if 'translate' in text:
        said = text['translate'] + '(' + ', '.join(plain(p) for p in text.get('with', [])) + ')'
    return str(said) + plain(text.get('extra', []))


STYLES = ('color', 'shadow_color', 'bold', 'italic', 'underlined', 'strikethrough', 'obfuscated', 'font',
          'insertion', 'click_event', 'hover_event')


def styled(text, above=None):
    """A text component as what a player gets: pieces of [text, look], where the look includes what
    hovering and clicking does. One text can be sent in many ways, and the games choose different ones."""
    above = above or {}
    if isinstance(text, list):  # the first piece's look counts for the others
        first = text[0] if text and isinstance(text[0], dict) else {}
        return joined([*styled(text[0], above), *(p for one in text[1:] for p in styled(one, look(first, above)))]
                      if text else [])
    if not isinstance(text, dict):
        return joined([[str(text), above]])
    if '' in text:
        return styled(text[''], above)
    own = look(text, above)
    if 'translate' in text:
        pieces = [[text['translate'], own, [styled(one, own) for one in text.get('with', [])]]]
    elif 'text' in text:
        pieces = [[text['text'], own]]
    else:
        pieces = [[{k: v for k, v in text.items() if k not in (*STYLES, 'extra')}, own]]
    return joined([*pieces, *(piece for one in text.get('extra', []) for piece in styled(one, own))])


def look(text, above):
    own = above | {key: text[key] for key in STYLES if key in text}
    hover = own.get('hover_event')
    if isinstance(hover, dict) and hover.get('action') == 'show_text' and 'shown' not in hover:
        own['hover_event'] = {'action': 'show_text', 'shown': styled(hover.get('value', ''))}
    elif isinstance(hover, dict) and isinstance(hover.get('uuid'), list):
        whole = b''.join(struct.pack('>i', part) for part in hover['uuid'])
        own['hover_event'] = hover = hover | {'uuid': str(uuid.UUID(bytes=whole))}
    if isinstance(hover, dict) and hover.get('action') == 'show_entity' and isinstance(hover.get('name'), dict):
        own['hover_event'] = hover | {'name': hover['name']['text'] if set(hover['name']) == {'text'} else styled(hover['name'])}
    elif isinstance(hover, dict) and hover.get('action') == 'show_item' and hover.get('count') == 1:  # as many as when nobody says it
        own['hover_event'] = {key: value for key, value in hover.items() if key != 'count'}
    return {key: value for key, value in own.items() if value not in (0, False)}


def joined(pieces):
    out = []
    for piece in pieces:
        if piece[0] == '':
            continue
        if out and len(piece) == len(out[-1]) == 2 and piece[1] == out[-1][1] and isinstance(piece[0], str) \
                and isinstance(out[-1][0], str):
            out[-1] = [out[-1][0] + piece[0], piece[1]]
        else:
            out.append(piece)
    return out


PLAY_TIME = 8, 1  # how the game numbers its statistic of the turns that a player had, also while dead. The same in both versions
# How the game numbers its connection states, for NeoForge's list of channels.
PLAY, CONFIGURATION = 1, 4
TO_SERVER, TO_CLIENT = 0, 1
FROZEN = 'neoforge:frozen_registry'
# What the bot takes part in, with NeoForge's own version of each: (state, channel, version, direction).
NEOFORGE = [(CONFIGURATION, FROZEN + '_sync_completed', '1', None),
            *((CONFIGURATION, name, '1', TO_CLIENT) for name in (
                FROZEN, FROZEN + '_sync_start', 'neoforge:known_registry_data_maps',
                'neoforge:extensible_enum_data', 'neoforge:feature_flags')),
            *((CONFIGURATION, name, '1', TO_SERVER) for name in (
                'neoforge:known_registry_data_maps_reply', 'neoforge:extensible_enum_ack',
                'neoforge:feature_flags_ack')),
            *((PLAY, 'neoforge:' + name, '1', TO_CLIENT) for name in (
                'advanced_add_entity', 'advanced_open_screen', 'auxiliary_light_data', 'registry_data_map_sync',
                'advanced_container_set_data', 'recipe_content', 'sync_attachments'))]
# What it says when asked whether it has the same as the server: always yes.
NEOFORGE_ANSWERS = {'neoforge:known_registry_data_maps': ('neoforge:known_registry_data_maps_reply', b'\0'),
                    'neoforge:extensible_enum_data': ('neoforge:extensible_enum_ack', b''),
                    'neoforge:feature_flags': ('neoforge:feature_flags_ack', b'')}


def channel_list(channels):
    out = varint(len({state for state, *_ in channels}))
    for state in sorted({state for state, *_ in channels}):
        own = [c for c in channels if c[0] == state]
        out += varint(state) + varint(len(own))
        for _, name, version, way in own:
            out += string(name) + string(version)
            out += b'\0' if way is None else b'\1' + varint(way)
            out += b'\0'  # not optional
    return out


class Bot:
    """`packets` is packets.json, `protocol` the version number. `brand` 'horizon' claims the server's
    own mods, as a player with the same pack does; 'neoforge' takes part in NeoForge's exchange, with the
    mods' own `channels`. `hotbar_first` is for an original whose own menu has the hotbar before the rest of the inventory: how many
    slots come before it. A script then counts as in every other menu, with the hotbar last."""

    def __init__(self, port, name, packets, protocol, brand='vanilla', channels=(), names=None, hotbar_first=None):
        self.name, self.brand, self.hotbar_first = name, brand, hotbar_first
        self.item_names, self.menu_names, self.component_names, self.entity_names = (
            (names or {}).get(kind, {}) for kind in ('item', 'menu', 'data_component_type', 'entity_type'))
        self.channels = [*NEOFORGE, *((*one, None)[:4] for one in channels)]
        self.numbers = {state: {name.removeprefix('minecraft:'): p['protocol_id']
                                for name, p in ways.get('serverbound', {}).items()}
                        for state, ways in packets.items()}
        self.names = {state: {p['protocol_id']: name.removeprefix('minecraft:')
                              for name, p in ways.get('clientbound', {}).items()}
                      for state, ways in packets.items()}
        self.state, self.threshold, self.error = 'login', -1, None
        # 26.4 sends where it ended up along with the answer to a teleport, and counts one more
        # way of digging before the ways of dropping.
        self.answers_with_place, self.dropping = protocol > 775, 4 if protocol > 775 else 3
        self.position, self.rotation, self.on_ground = None, (0.0, 0.0), True
        self.menu = self.menu_state = self.asked = self.answered = 0
        self.slots, self.numbers_shown, self.carried, self.enchantments = {}, {}, None, []
        self.menus, self.heard, self.log, self.health = [], [], [], None
        self.above = []  # the texts it saw above its hotbar
        self.chat, self.chat_lines = [], 0  # all lines of its chat window, as they came, and how many were a player's
        self.seen = set()  # the names of the items it was shown and of the dimensions it was sent to, for a run that is only read at the end
        self.sequence, self.closed = 0, False
        self.turns = 0  # how many the game says that this player had
        self.messages = {}  # {channel of a mod: what gives (name, what it says) of its bytes}, see messages.py
        self.entities = {}  # {the number that the game gave an entity: (UUID, kind)}, of all that it was shown
        self.cracks = []  # (when, which block, how far 0 to 9) of what somebody else digs
        self.changed, self.sending = threading.Condition(), threading.Lock()
        self.socket = socket.create_connection(('127.0.0.1', port), 30)
        self.socket.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.stream = self.socket.makefile('rb')
        self._frame(varint(0) + varint(protocol) + string('127.0.0.1') + struct.pack('>H', port) + varint(2))
        own = hashlib.md5(f'OfflinePlayer:{name}'.encode()).digest()
        self.send('hello', string(name) + uuid.UUID(bytes=own, version=3).bytes)
        self.thread = threading.Thread(target=self._listen, daemon=True, name=f'bot {name}')
        self.thread.start()

    # -- the wire

    def _frame(self, body):
        if self.threshold >= 0:
            body = varint(len(body)) + zlib.compress(body) if len(body) >= self.threshold else b'\0' + body
        with self.sending:
            self.socket.sendall(varint(len(body)) + body)

    def send(self, name, body=b'', state=None):
        number = self.numbers[state or self.state].get(name)
        if number is None:
            raise BotError(f'this version has no packet {name}')
        self._frame(varint(number) + body)

    def _receive(self):
        size = shift = 0
        while True:
            byte = self.stream.read(1)
            if not byte:
                raise EOFError
            size |= (byte[0] & 0x7f) << shift
            shift += 7
            if byte[0] < 0x80:
                break
        data = self.stream.read(size)
        if len(data) < size:
            raise EOFError
        if self.threshold >= 0:
            head = Reader(data)
            full = head.varint()
            data = zlib.decompress(data[head.at:]) if full else data[head.at:]
        return Reader(data)

    def _listen(self):
        try:
            while True:
                packet = self._receive()
                name = self.names[self.state].get(packet.varint(), '?')
                if name == 'ping':  # each player gets one each turn of the game, and nobody waits for it
                    self._any_ping(packet)
                    continue
                with self.changed:
                    handler = getattr(self, f'_{self.state}_{name}', None) or getattr(self, f'_any_{name}', None)
                    if handler:
                        handler(packet)
                    self.changed.notify_all()
        except (EOFError, OSError) as error:
            if not self.closed:
                self.error = self.error or f'the server closed the connection {error}'.strip()
        except Exception as error:  # noqa: BLE001 - told to whoever waits for this bot
            if self.closed:
                return
            self.error = self.error or f'{type(error).__name__}: {error}'
        with self.changed:
            self.changed.notify_all()

    # -- joining

    def _login_login_compression(self, packet):
        self.threshold = packet.varint()

    def _login_setup_compression(self, packet):
        self.waiting_threshold = packet.varint()

    def _login_login_finished(self, packet):
        self.uuid = packet.take(16)
        packet.string()
        for _ in range(packet.varint()):
            packet.string(), packet.string()
            if packet.unpack('?'):
                packet.string()
        # 26.4 ends with the session's UUID and the connection's options, and only packs its packets
        # from the next one on.
        packed = packet.at < len(packet.data) and packet.take(16) and packet.varint() & self.COMPRESSED
        self.send('login_acknowledged')
        if packed:
            self.threshold = self.waiting_threshold
        self.state = 'configuration'
        self.send('custom_payload', string('minecraft:brand') + string(self.brand))
        self.send('client_information', string('en_us') + b'\x04' + varint(0) + b'\1\x7f' + varint(1)
                  + b'\0\1' + varint(2))

    COMPRESSED = 2

    def _login_login_disconnect(self, packet):
        raise BotError(f'refused: {packet.string()}')

    def _configuration_custom_payload(self, packet):
        channel = packet.string()
        if channel in ('horizon:mod_list', 'horizon:block_registry') and self.brand == 'horizon':
            self.send('custom_payload', string(channel) + packet.data[packet.at:])
        elif channel == 'horizon:payloads' and self.brand == 'horizon':
            # Asked which packets our mods use, ask the same back; told the server's, have the same.
            self.send('custom_payload', string(channel) + packet.data[packet.at:])
            if packet.data[packet.at] == 1:
                self.send('select_known_packs', self.packs)
        elif channel == 'horizon:menu_extra' and self.brand == 'horizon':
            # Asked which form of a mod's window it reads: the newest that the server knows. Without an answer no mod can open one by itself.
            self.send('custom_payload', string(channel) + b'\1' + packet.data[packet.at + 1:packet.at + 2])
        elif channel == 'neoforge:register' and self.brand == 'neoforge':
            self.send('custom_payload', string(channel) + channel_list(self.channels))
        elif channel in NEOFORGE_ANSWERS and self.brand == 'neoforge':
            self.send('custom_payload', string(NEOFORGE_ANSWERS[channel][0]) + NEOFORGE_ANSWERS[channel][1])
        elif channel == FROZEN + '_sync_completed':
            self.send('custom_payload', string(channel))
        elif channel.endswith('failed'):
            raise BotError(f'NeoForge refused the channels: {packet.data[packet.at:]!r}')

    def _configuration_select_known_packs(self, packet):
        self.packs = packet.data[packet.at:]
        if self.brand != 'horizon':  # Horizon's mods have to be settled before this answer
            self.send('select_known_packs', self.packs)

    def _configuration_registry_data(self, packet):
        """The names of what a server numbers itself. Each game version has other numbers."""
        if packet.string() == 'minecraft:enchantment':
            self.enchantments = []
            for _ in range(packet.varint()):
                self.enchantments.append(packet.string())
                if packet.unpack('?'):
                    packet.nbt()

    def _configuration_code_of_conduct(self, _):
        self.send('accept_code_of_conduct')

    def _configuration_finish_configuration(self, _):
        self.send('finish_configuration')
        self.state = 'play'

    def _any_ping(self, packet):
        self.send('pong', packet.take(4))

    def _any_keep_alive(self, packet):
        self.send('keep_alive', packet.take(8))

    def _any_disconnect(self, packet):
        raise BotError(f'thrown out: {plain(packet.nbt())}')

    # -- playing

    def _play_player_position(self, packet):
        number = packet.varint()
        x, y, z, _, _, _, yaw, pitch = packet.unpack('6d2f')
        relative = packet.unpack('i')
        old = self.position or (0.0, 0.0, 0.0)
        self.position = tuple(new + (old[i] if relative >> i & 1 else 0) for i, new in enumerate((x, y, z)))
        self.rotation = (yaw + (self.rotation[0] if relative & 8 else 0),
                         pitch + (self.rotation[1] if relative & 16 else 0))
        if self.answers_with_place:
            self.send('accept_teleportation', varint(number)
                      + struct.pack('>3d2f', *self.position, *self.rotation))
        else:
            self.send('accept_teleportation', varint(number))
            self.stand()

    def _play_chunk_batch_finished(self, _):
        self.send('chunk_batch_received', struct.pack('>f', 64.0))

    def _play_set_health(self, packet):
        self.health = packet.unpack('f')

    def _play_system_chat(self, packet):
        said, above = styled(packet.nbt()), packet.unpack('?')
        (self.log if above else self.heard).append(said)
        (self.above if above else self.chat).append(said)

    def _play_disguised_chat(self, packet):
        """A line that names somebody and is no player's, such as the console's `say`."""
        self.chat.append(['disguised', styled(packet.nbt()), *self._bound(packet)])

    def _play_player_chat(self, packet):
        number, _, index = packet.varint(), packet.take(16), packet.varint()
        signed = bool(packet.unpack('?') and packet.take(256))
        said = packet.string()
        packet.take(16)
        for _ in range(packet.varint()):
            if packet.varint() == 0:
                packet.take(256)
        instead = styled(packet.nbt()) if packet.unpack('?') else None
        self.chat.append(['player', index, 'signed' if signed else 'not signed', said, instead, packet.varint(), *self._bound(packet)])
        if number != self.chat_lines:  # what the real game does then
            self.socket.shutdown(socket.SHUT_RDWR)
            raise BotError(f'left: this is chat line {number} and not {self.chat_lines}')
        self.chat_lines += 1

    @staticmethod
    def _bound(packet):
        """In which way a line is written, who said it and to whom."""
        kind, name = packet.varint(), styled(packet.nbt())
        return kind, name, styled(packet.nbt()) if packet.unpack('?') else None

    def _play_set_action_bar_text(self, packet):
        self.above.append(styled(packet.nbt()))

    def _play_block_destruction(self, packet):
        packet.varint()
        place = packet.unpack('Q')
        self.cracks.append((time.time(), place, packet.unpack('b')))

    def _play_award_stats(self, packet):
        for _ in range(packet.varint()):
            what, which, number = packet.varint(), packet.varint(), packet.varint()
            if (what, which) == PLAY_TIME:
                self.turns = number
        self.answered += 1

    def _play_open_screen(self, packet):
        self.menu, kind = packet.varint(), packet.varint()
        self.slots, self.numbers_shown = {}, {}
        self.menus.append({'kind': self.menu_names.get(kind, 'of a mod'), 'title': plain(packet.nbt())})

    def _play_login(self, packet):
        self.entities[packet.unpack('i')] = str(uuid.UUID(bytes=self.uuid)), 'minecraft:player'

    def _play_add_entity(self, packet):
        number, own = packet.varint(), str(uuid.UUID(bytes=packet.take(16)))
        self.entities[number] = own, self.entity_names.get(packet.varint(), "a mod's own kind")

    def _who(self, value):
        """A mod's message with who an entity is instead of the number it has in this game."""
        if isinstance(value, Number):
            return list(self.entities.get(value, ('nobody it was shown', None)))
        return [self._who(one) for one in value] if isinstance(value, list) else value

    def _play_respawn(self, packet):
        self.menu, self.carried = 0, None  # a new life or another dimension, without the old screen
        packet.varint()
        self.seen.add(packet.string())

    def _play_custom_payload(self, packet):
        """What NeoForge sends in a packet of its own, because Minecraft's has no room for it."""
        channel = packet.string()
        if channel == 'neoforge:advanced_open_screen':  # with data for the screen behind the name
            self._play_open_screen(packet)
        elif channel == 'neoforge:advanced_container_set_data':  # a number that is too big
            window, which = packet.unpack('bh')
            self._shown(window, which, packet.varint())
        elif channel in self.messages:
            self.heard.append(['message', *self._who(list(self.messages[channel](packet.data[packet.at:])))])

    def _play_container_set_data(self, packet):
        self._shown(packet.varint(), *packet.unpack('hh'))

    def _shown(self, window, which, number):
        if window == self.menu:
            self.numbers_shown[which] = number

    def _play_container_close(self, _):
        self.menu, self.carried = 0, None

    def _item(self, packet):
        """A stack as [item, count], then the data of its own when it has any."""
        count = packet.varint()
        return self._stack(packet, packet.varint(), count) if count > 0 else None

    def _template(self, packet):
        return self._stack(packet, packet.varint(), packet.varint())

    NUMBERS = 'damage', 'repair_cost', 'max_damage', 'max_stack_size', 'enchantable', 'rarity', 'map_id', 'base_color', 'ominous_bottle_amplifier'
    NOTHING_MORE = 'unbreakable', 'glider', 'creative_slot_lock', 'intangible_projectile'

    own_data = None  # [its name, what the item in it is called when saved]: the one kind of data that the mod adds to items, when it is an item

    def _data(self, packet, kind):
        """The value of one component, or an error when its form isn't known here."""
        if kind in self.NUMBERS:
            return packet.varint()
        if kind in self.NOTHING_MORE:
            return True
        if kind in ('custom_name', 'item_name'):
            return styled(packet.nbt())
        if kind == 'lore':
            return [styled(packet.nbt()) for _ in range(packet.varint())]
        if kind == 'custom_data':
            return packet.nbt()
        if kind in ('item_model', 'tooltip_style'):
            return packet.string()
        if kind == 'enchantment_glint_override':
            return packet.unpack('?')
        if kind == 'dyed_color':
            return packet.unpack('i')
        if kind in ('enchantments', 'stored_enchantments'):
            found = {}
            for _ in range(packet.varint()):
                number, level = packet.varint(), packet.varint()
                found[self.enchantments[number] if number < len(self.enchantments) else f'number {number}'] = level
            return found
        if kind == 'tooltip_display':
            whole = self.brand != 'horizon' or packet.unpack('?')  # 26.4 says first whether long lines are split
            hidden = packet.unpack('?')
            return [*([] if whole else ['long lines stay whole']), hidden, sorted(self.component_names.get(packet.varint(), 'of a mod') for _ in range(packet.varint()))]
        if kind == 'of a mod' and self.own_data:
            return self._own(packet)
        if kind == 'bundle_contents':
            return [self._template(packet) for _ in range(packet.varint())]
        if kind == 'container':
            return [self._template(packet) if packet.unpack('?') else None for _ in range(packet.varint())]
        raise KeyError(kind)

    def _own(self, packet):
        """Which item, and how many, the mod's own data of an item holds. Java sends an item, and Horizon the saved form of it."""
        if self.brand != 'horizon':
            return (self._item(packet) or [None, 0])[:2]
        inside = packet.nbt()[self.own_data[1]]
        return [inside['id'] if inside['id'] in self.item_names.values() else 'of a mod', inside.get('count', 1)]

    def _stack(self, packet, item, count):
        self.seen.add(self.item_names.get(item, 'of a mod'))
        added, removed = packet.varint(), packet.varint()
        own = {}
        for _ in range(added):
            number = packet.varint()
            kind = self.component_names.get(number, 'of a mod').removeprefix('minecraft:')
            try:
                own[kind] = self._data(packet, kind)
            except KeyError:
                raise UnreadItem([self.item_names.get(item, 'of a mod'), count, {**own, kind: 'not read'}]) from None
        own |= {'no ' + self.component_names.get(packet.varint(), 'of a mod').removeprefix('minecraft:'): True for _ in range(removed)}
        return [self.item_names.get(item, 'of a mod'), count, *([own] if own else [])]

    def _play_container_set_content(self, packet):
        number, state = packet.varint(), packet.varint()
        if number != self.menu:
            return
        self.menu_state = state
        count = packet.varint()
        try:
            for slot in range(count):
                self.slots[slot] = self._item(packet)
            self.carried = self._item(packet)
        except UnreadItem as error:  # how long unknown data is can't be told, so the rest can't be found
            self.slots |= {slot: error.args[0]} | dict.fromkeys(range(slot + 1, count), 'not read')

    def _play_container_set_slot(self, packet):
        number, state, slot = packet.varint(), packet.varint(), packet.unpack('h')
        if number == self.menu:
            self.menu_state = state
            try:
                self.slots[slot] = self._item(packet)
            except UnreadItem as error:
                self.slots[slot] = error.args[0]

    def _play_set_cursor_item(self, packet):
        try:
            self.carried = self._item(packet)
        except UnreadItem as error:
            self.carried = error.args[0]

    def seen_menu(self):
        """The menu on its screen: what it is and what is in it, or nothing."""
        if not self.menu or not self.menus:
            return None
        return self.menus[-1] | {'slots': {str(k): v for k, v in sorted((self._counted(k), v) for k, v in self.slots.items()) if v},
                                 'carried': self.carried}

    def seen_numbers(self):
        """The numbers behind its screen, such as how far a fire has burnt, or nothing without one."""
        return {str(k): v for k, v in sorted(self.numbers_shown.items())} if self.menu else None

    def _counted(self, slot, back=False):
        """The slot as a script counts it. `back` is the other way: as the game counts it."""
        first = self.hotbar_first
        if first is None or not self.menus or self.menus[-1]['kind'] != 'of a mod' or not first <= slot < first + 36:
            return slot
        return first + (slot - first + (9 if back else 27)) % 36

    # -- what a script tells it to do

    def wait(self, ready, what, seconds=30):
        with self.changed:
            if not self.changed.wait_for(lambda: self.error or ready(), seconds):
                raise BotError(f'{self.name}: no {what} within {seconds} s')
        if self.error:
            raise BotError(f'{self.name}: {self.error}')

    @property
    def open(self):
        return not (self.closed or self.error)

    def ask(self):
        """Asks for its statistics. The game answers in turn, so by then it did all that was sent before."""
        self.asked += 1
        self.send('client_command', varint(1))

    def wait_answered(self):
        self.wait(lambda: self.answered >= self.asked, 'answer')

    def join(self):
        self.wait(lambda: self.state == 'play' and self.position, 'place in the world', 180)
        self.send('player_loaded')
        return self

    def stand(self, dx=0.0, dy=0.0, dz=0.0, ground=True):
        """Says where it is, after moving a little, or a lot in one move."""
        self.on_ground = ground
        self.position = tuple(a + b for a, b in zip(self.position, (dx, dy, dz)))
        self.send('move_player_pos_rot', struct.pack('>3d2f?', *self.position, *self.rotation, self.on_ground))
        self.send('client_tick_end')  # a second move within one of the player's ticks isn't allowed

    def walk(self, dx, dz):
        """In steps as long as a walking player's."""
        count = max(1, round(max(abs(dx), abs(dz)) / 0.2))
        for _ in range(count):
            self.stand(dx / count, 0.0, dz / count)
            time.sleep(0.01)

    def drive(self, x, y, z):
        """Says that what it rides is there now, in one move."""
        self.send('move_vehicle', struct.pack('>3d2f?', x, y, z, *self.rotation, True))
        self.send('client_tick_end')

    def glide(self):
        """Opens its elytra, which only works in the air."""
        self.send('player_command', varint(0) + varint(6) + varint(0))

    def sneak(self, on):
        """Presses the key to sneak, or lets go of it."""
        self.send('player_input', bytes([0x20 if on else 0]))
        self.send('client_tick_end')

    def look(self, yaw, pitch):
        self.rotation = (yaw, pitch)
        self.stand(ground=self.on_ground)

    def pick(self, x, y, z, whole=False):
        """The middle mouse button on a block, with Ctrl (`whole`) or without."""
        place = (x & 0x3ffffff) << 38 | (z & 0x3ffffff) << 12 | y & 0xfff
        self.send('pick_item_from_block', struct.pack('>Q', place) + bytes([whole]))

    def hold(self, slot):
        self.send('set_carried_item', struct.pack('>h', slot))

    def use(self, hand=0):
        self.sequence += 1
        self.send('use_item', varint(hand) + varint(self.sequence) + struct.pack('>2f', *self.rotation))

    def dig(self, x, y, z, side=1, stop=False):
        """Starts to dig a block, or says that it's through."""
        self.sequence += 1
        place = (x & 0x3ffffff) << 38 | (z & 0x3ffffff) << 12 | y & 0xfff
        self.send('player_action', varint(self.dropping - 1 if stop else 0) + struct.pack('>Q', place) + bytes([side]) + varint(self.sequence))
        return place

    def use_on(self, x, y, z, side=1, hand=0):
        self.sequence += 1
        place = (x & 0x3ffffff) << 38 | (z & 0x3ffffff) << 12 | y & 0xfff
        self.send('use_item_on', varint(hand) + struct.pack('>Q', place) + varint(side)
                  + struct.pack('>3f', 0.5, 1.0, 0.5) + b'\0\0' + varint(self.sequence))

    MODES = {'click': 0, 'shift': 1, 'swap': 2, 'clone': 3, 'throw': 4, 'drag': 5, 'gather': 6}

    def click(self, slot, button=0, mode='click'):
        """It says that nothing changed and its pointer is empty, so the server answers with whatever
        that is wrong about."""
        self.carried, slot = None, self._counted(slot, back=True)
        self.send('container_click', varint(self.menu) + varint(self.menu_state)
                  + struct.pack('>hb', slot, button) + varint(self.MODES[mode]) + varint(0) + b'\0')

    def button(self, number):
        self.send('container_button_click', varint(self.menu) + varint(number))

    def rename(self, text):
        self.send('rename_item', string(text))

    def close_menu(self):
        self.send('container_close', varint(self.menu))
        self.menu, self.carried = 0, None

    def drop(self, whole=False):
        self.send('player_action', varint(self.dropping + (not whole)) + bytes(8) + b'\0' + varint(0))

    def command(self, text):
        self.send('chat_command', string(text.removeprefix('/')))

    @staticmethod
    def _now():
        return struct.pack('>2q', int(time.time() * 1000), 42)

    def talk(self, text, signed=False):
        self.send('chat', string(text) + self._now() + (b'\1' + NO_SIGNATURE if signed else b'\0') + SEEN_NOTHING)

    def signed_command(self, text, *parts):
        """A command that says something, as the real game sends it. `parts` are its parts with a signature: 0 or more names, such as message."""
        signatures = b''.join(string(part) + NO_SIGNATURE for part in parts)
        self.send('chat_command_signed', string(text.removeprefix('/')) + self._now() + varint(len(parts)) + signatures + SEEN_NOTHING)

    def tell_key(self):
        """Tells the server its chat key, as a game with a real account does."""
        self.send('chat_session_update', b'\5' * 16 + struct.pack('>q', int(time.time() * 1000) + 10**7)
                  + varint(len(CHAT_KEY)) + CHAT_KEY + varint(len(NO_SIGNATURE)) + NO_SIGNATURE)

    def respawn(self):
        self.position = None
        self.send('client_command', varint(0))
        self.wait(lambda: self.position, 'new life')
        self.send('player_loaded')

    def leave(self):
        self.closed = True
        try:
            self.socket.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
        self.socket.close()
        self.thread.join(5)
