"""A mod's own messages, for players of a script: `messages` in twin.toml says what is in one, such as "string tag tags string"."""
import functools
import json
import re
import struct

from bot import BotError, Number, Reader, string, varint


def text(words):
    """Java's own way: a smiley is two halves of three bytes each."""
    halves = words.encode('utf-16-be', 'surrogatepass')
    data = b''.join(chr(one).encode('utf-8', 'surrogatepass') for one, in struct.iter_unpack('>H', halves))
    return struct.pack('>H', len(data)) + data


def tag(value):
    """(kind, bytes) of a value from JSON as Minecraft writes it."""
    if isinstance(value, bool):
        return 1, bytes([value])
    if isinstance(value, int):
        return (3, struct.pack('>i', value)) if -2**31 <= value < 2**31 else (4, struct.pack('>q', value))
    if isinstance(value, float):
        return 6, struct.pack('>d', value)
    if isinstance(value, str):
        return 8, text(value)
    if isinstance(value, list):
        parts = [tag(one) for one in value]
        if len({kind for kind, _ in parts}) > 1:
            raise ValueError(f'a list holds one kind of thing: {value}')
        return 9, struct.pack('>Bi', parts[0][0] if parts else 0, len(parts)) + b''.join(data for _, data in parts)
    if isinstance(value, dict):
        return 10, b''.join(bytes([tag(one)[0]]) + text(key) + tag(one)[1] for key, one in value.items()) + b'\0'
    raise ValueError(f'no such thing in a tag: {value!r}')


def whole(value):
    kind, data = tag(value)
    return bytes([kind]) + data


def item(value, items):
    """An item as Java sends it. `items` has the number of each in this game. Without them it's for our mod: Horizon gives an item to a mod as text."""
    if items is None:
        return string(json.dumps(value))
    if value.get('components'):
        raise ValueError(f'only an item without data can be sent in Java\'s own form: {value}')
    return varint(value.get('count', 1)) + varint(items[value['id']]) + b'\0\0'


PLAIN = {'byte': 'B', 'bool': '?', 'int': 'i', 'long': 'q', 'float': 'f', 'double': 'd'}  # always as many bytes, whatever the number is
WRITE = {'string': string, 'number': varint, 'tag': whole, 'tags': lambda all_: varint(len(all_)) + b''.join(map(whole, all_)),
         **{kind: functools.partial(struct.pack, '>' + form) for kind, form in PLAIN.items()}}
READ = {'string': Reader.string, 'entity': lambda reader: Number(reader.varint()), 'number': Reader.varint, 'tag': Reader.nbt, 'tags': lambda reader: [reader.nbt() for _ in range(reader.varint())],
        **{kind: functools.partial(Reader.unpack, form=form) for kind, form in PLAIN.items()}}


def parts_of(layout):
    """"string ?tag [number bool]" as ["string", ("?", ["tag"]), ("[", ["number", "bool"])]."""
    words = re.findall(r'[\[\]?]|[^\s\[\]?]+', layout)

    def one():
        word = words.pop(0) if words else 'nothing'
        if word == '?':
            return word, [one()]
        if word == '[':
            inside = []
            while words and words[0] != ']':
                inside.append(one())
            if not words or not inside:
                raise ValueError(f'a list without an end, or with nothing in it: {layout!r}')
            words.pop(0)
            return word, inside
        if word not in WRITE and word not in ('item', 'entity'):
            raise ValueError(f'a message is made of {", ".join(WRITE)}, item, entity, [a list] and ?what can be missing, not {word!r}')
        return word

    out = []
    while words:
        out.append(one())
    return out


def put(part, value, items):
    if part == 'entity':
        raise ValueError('an entity can only be read, not sent to a server')
    if part == 'item':
        return item(value, items)
    if isinstance(part, str):
        return WRITE[part](value)
    kind, inside = part
    if kind == '?':
        return b'\0' if value is None else b'\1' + put(inside[0], value, items)
    rows = [[one] for one in value] if len(inside) == 1 else value
    if any(len(row) != len(inside) for row in rows):
        raise ValueError(f'each of a list has {len(inside)} parts: {value}')
    return varint(len(rows)) + b''.join(put(one, of, items) for row in rows for one, of in zip(inside, row))


def get(part, reader):
    if part == 'item':
        raise ValueError('an item can only be sent to a server, not read')
    if isinstance(part, str):
        return READ[part](reader)
    kind, inside = part
    if kind == '?':
        return get(inside[0], reader) if reader.unpack('?') else None
    rows = [[get(one, reader) for one in inside] for _ in range(reader.varint())]
    return [one for one, in rows] if len(inside) == 1 else rows


SOME = {'string': 'odd', 'tag': {}, 'tags': [{}], 'bool': True, 'item': {'id': 'minecraft:stone', 'count': 1}}


def some(layout, **other):
    """Something that fits in a message, as `words`. None when nothing is in it. `other` says what one kind of part is instead."""
    def one(part):
        if isinstance(part, str):
            return other.get(part, SOME.get(part, 1))
        kind, inside = part
        return one(inside[0]) if kind == '?' else [one(inside[0]) if len(inside) == 1 else [one(each) for each in inside]]
    return json.dumps([one(part) for part in parts_of(layout)]) if parts_of(layout) else None


def write(layout, words, items=None):
    """The bytes of a message. `words` is a JSON list with one value for each part, or `raw` and the bytes themselves, for a broken one."""
    if words.startswith('raw '):
        return bytes.fromhex(words[4:])
    values, parts = json.loads(words), parts_of(layout)
    if len(values) != len(parts):
        raise ValueError(f'a message has {len(parts)} parts ({layout}): {words}')
    try:
        return b''.join(put(part, value, items) for part, value in zip(parts, values))
    except (struct.error, TypeError, KeyError, AttributeError) as error:
        raise ValueError(f'{words} doesn\'t fit {layout!r}: {error!r}') from None


def in_order(value):
    """Java writes the names in a tag in any order."""
    if isinstance(value, dict):
        return {key: in_order(value[key]) for key in sorted(value)}
    return [in_order(one) for one in value] if isinstance(value, list) else value


def read(layout, data):
    """What a message says. One that isn't as the layout says is told as such, and never lost."""
    reader = Reader(data)
    try:
        out = [in_order(get(part, reader)) for part in parts_of(layout)]
    except (BotError, ValueError, struct.error) as error:
        return f'cannot be read ({error}): {data.hex()}'
    return out if reader.at == len(data) else [*out, f'{len(data) - reader.at} bytes too many']


def side(messages, name, ours):
    """(channel, layout, what always comes first) of a message in one of the two games. Mostly both are the same."""
    row = messages[name]
    if isinstance(row, str):
        return name, row, []
    if ours and 'ours_raw' in row:
        return row.get('ours_channel', name), None, []
    return (row.get('ours_channel', name), row['ours'], row.get('ours_first', [])) if ours else (name, row['java'], [])


def send(messages, name, words, ours, items):
    """(channel, bytes) of `!Anna message NAME [...]`."""
    if words.startswith('cut '):  # a whole one without its last byte
        channel, data = send(messages, name, words[4:], ours, items)
        return channel, data[:-1]
    channel, layout, first = side(messages, name, ours)
    if layout is None and not words.startswith('raw '):  # ours says the same in another way: the script has the bytes for each
        said = {json.dumps(json.loads(one)): of for one, of in messages[name]['ours_raw'].items()}
        if json.dumps(json.loads(words)) not in said:
            raise ValueError(f'{name}: `ours_raw` has no {words}')
        return channel, bytes.fromhex(said[json.dumps(json.loads(words))])
    if not words.startswith('raw '):
        words = json.dumps([*first, *json.loads(words)])
    return channel, write(layout, words, None if ours else items)


def readers(messages, ours):
    """{channel: what turns its bytes into (name, what it says)}. Several of Java's channels can be one of ours, with a number in front."""
    by_channel = {}
    for name in messages:
        channel, layout, first = side(messages, name, ours)
        if layout is None:  # only sent
            continue
        by_channel.setdefault(channel, []).append((name, layout, first))

    def heard(channel, rows, data):
        for name, layout, first in rows:
            said = read(layout, data)
            if not first or said[:len(first)] == first:
                return name, said[len(first):] if first else said
        return channel, f'none of its messages: {data.hex()}'
    return {channel: functools.partial(heard, channel, rows) for channel, rows in by_channel.items()}


def check(messages):
    channels = {}
    for name, row in messages.items():
        if not isinstance(row, str) and set(row) - {'ours_channel'} != {'java', 'ours_raw'} and (
                set(row) - {'java', 'ours', 'ours_channel', 'ours_first'} or not {'java', 'ours'} <= set(row)):
            raise ValueError(f'{name}: say what is in it in `java` and in `ours`, and when needed `ours_channel` and `ours_first`. Or `ours_raw` in place of `ours`')
        for ours in (False, True):
            channel, layout, first = side(messages, name, ours)
            if layout is None:
                continue
            try:
                parts = parts_of(layout)
            except ValueError as error:
                raise ValueError(f'{name}: {error}') from None
            if any(not isinstance(part, str) for part in parts[:len(first)]) or len(parts) < len(first):
                raise ValueError(f'{name}: `ours` begins with what `ours_first` says')
            channels.setdefault((ours, channel), []).append(first)
    for (_, channel), firsts in channels.items():
        if len(firsts) > 1 and any(not one or firsts.count(one) > 1 for one in firsts):
            raise ValueError(f'{channel}: several messages on one channel need different `ours_first`')
