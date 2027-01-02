"""Puts many mistakes in one copy of our mod, each behind a switch that a server gets when it starts. So the game is built once and not once for
each mistake, and building is most of what a mistake takes.

The whole body of the function with a mistake is there twice: `if the switch is N { with the mistake } else { as it is }`. So it's the same
mistake as when it's built alone. What isn't inside a function, such as a constant or a file with data, can't have a switch and is built alone."""
import re
from pathlib import Path

NAME = 'TWIN_MISTAKE'
# Words that say nothing about where a function begins or ends: notes, texts, and single letters (but not a lifetime such as 'a)
SKIPPED = re.compile(r'//[^\n]*|/\*.*?\*/|b?r(#*)".*?"\1|[bc]?"(?:\\.|[^"\\])*"|b?\'(?:\\[^u]|\\u\{[^}]*\}|\\x..|[^\\\'])\'', re.S)
FUNCTION = re.compile(r'((?:\b(?:const|async|unsafe)\s+)*(?:extern\s+"?\s*"?\s*)?)\bfn\s+\w+')
# A static inside the block is known wherever the body ends up, also when Horizon copies it into a crate of its own
ON = ('{{ static ON: std::sync::OnceLock<u32> = std::sync::OnceLock::new(); '
      '*ON.get_or_init(|| std::env::var("%s").ok().and_then(|n| n.parse().ok()).unwrap_or(0)) == {} }}' % NAME)


def blank(text):
    """The text with everything that only looks like code replaced by spaces, each letter still at its place."""
    return SKIPPED.sub(lambda found: re.sub(r'[^\n]', ' ', found[0]), text)


def bodies(text):
    """(begin, end) of the inside of every function that can have a switch, and of all the others with False behind them."""
    code, out = blank(text), []
    for found in FUNCTION.finditer(code):
        depth = 0
        for at in range(found.end(), len(code)):
            letter = code[at]
            if letter in '([':
                depth += 1
            elif letter in ')]':
                depth -= 1
            elif depth == 0 and letter in '{;':
                break
        else:
            continue
        if letter == ';':  # only says that there is such a function
            continue
        begin, depth = at + 1, 0
        for end in range(at, len(code)):
            depth += {'{': 1, '}': -1}.get(code[end], 0)
            if depth == 0:
                break
        head = code[found.start():at]
        # A const function can't ask, two `impl` from two branches are two types, and with a $ it's a pattern for code
        out.append((begin, end, 'const' not in found[1] and not re.search(r'->\s*impl\b', head) and '$' not in code[found.start():end]))
    return out


def around(text, item):
    """(begin, end) of the function that this mistake is in, or None."""
    at = text.find(item['find'])
    if at < 0 or text.count(item['find']) != 1:
        return None
    inside = [body for body in bodies(text) if body[0] <= at and at + len(item['find']) <= body[1]]
    begin, end, can = max(inside, default=(0, 0, False))  # the innermost one
    return (begin, end) if can else None


def can_have(source, item):
    """Whether this mistake can be one of many in one game."""
    return item['side'] == 'horizon' and not item.get('threads') and item['file'].endswith('.rs') \
        and '"wasm"' not in (manifest := (Path(source) / 'horizon-mod.toml').read_text()) and '[wasm' not in manifest \
        and around((Path(source) / item['file']).read_text(), item) is not None


def put_in(source, items):
    """Puts `items` in the copied source: the first gets switch 1. All of them can_have one."""
    spots = {}
    for number, item in enumerate(items, 1):
        text = (Path(source) / item['file']).read_text()
        begin, end = around(text, item)
        spots.setdefault(item['file'], {}).setdefault((begin, end), []).append((number, text[begin:end].replace(item['find'], item['put'])))
    for file, functions in spots.items():
        path = Path(source) / file
        text = path.read_text()
        # A function inside another one that has a mistake too would move, so the outer one keeps it as it was before, see `together`
        for (begin, end), broken in sorted(functions.items(), reverse=True):
            choices = ''.join(f'if {ON.format(number)} {{{body}}} else ' for number, body in broken)
            text = f'{text[:begin]} {choices}{{{text[begin:end]}}} {text[end:]}'
        path.write_text(text)


def together(source, items):
    """Which of these mistakes one game can hold: all that can have a switch, but never one in a function inside another one's function."""
    out, taken = [], {}
    for item in items:
        if can_have(source, item):
            spot, there = around((Path(source) / item['file']).read_text(), item), taken.setdefault(item['file'], set())
            if all(spot == other or spot[1] <= other[0] or other[1] <= spot[0] for other in there):
                there.add(spot)
                out.append(item)
    return out
