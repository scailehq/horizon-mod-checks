#!/usr/bin/env python3
"""Lists everything the original has, and says what the mod's PORT.md doesn't name, so nothing of it gets overlooked.

    everything.py MOD --setup SETUP.toml [--all]

It reads the original's source and its jar: every class, setting, command, event it listens to, method of the game it changes, message
between player and server, and every data and asset file that ours lacks. Each has to be named in PORT.md, as a word of its own: beside
the row that covers it, or with the reason why it isn't needed. `folder/*` in PORT.md names all classes in that folder, and `data/*` or
`assets/MOD/textures/*` all files there. A setting, command or key also counts when our own code has the very same name. --all lists what is named too. Ends with 1 when something isn't named, or nothing is found.

It can't say whether a row is right, only that somebody looked. unseen.py says whether a test ever ran a line.
"""
import argparse
import re
import sys
import tomllib
import zipfile
from collections import Counter
from fnmatch import fnmatchcase
from pathlib import Path

MODS = Path(__file__).resolve().parents[2] / 'mods'
SETTING = r'\.\s*(?:define(?:InRange|InList|Enum|List|ListAllowEmpty)?|add(?:Boolean|Integer|Long|Float|Double|String|Enum|List|EnumList))\(\s*(?:List\.of\(|Arrays\.asList\()?\s*"([^"]+)"'
FOUND = {'setting': SETTING, 'command': r'(?<!Component\.)\bliteral\(\s*"([^"]+)"', 'event': r'@SubscribeEvent[^{;]*?\(\s*(?:final\s+)?([\w.]+)',
         'event, by addListener': r'addListener\([^;]*?(\w+)::(\w+)', 'event, by Fabric': r'(\w+)\.EVENT\.register|\b(\w+)\.\w+\.register\(',
         'message': r'(?:implements|,)\s*CustomPacketPayload\b()', 'key': r'new KeyMapping\(\s*"([^"]+)"'}
CHANGED = r'@(?:Inject|Redirect|ModifyVariable|ModifyArg|ModifyArgs|ModifyConstant|Overwrite|WrapOperation|WrapMethod|WrapWithCondition|ModifyReturnValue|ModifyExpressionValue)\s*\((.*?)\)\s*(?:@|public|private|protected|static|\w+\s+\w+\s*\()'


def code_only(text):
    """Java without its comments; texts stay."""
    return re.sub(r'"(?:\\.|[^"\\\n])*"|//[^\n]*|/\*.*?\*/', lambda m: m[0] if m[0][0] == '"' else ' ', text, flags=re.S)


def of_source(roots):
    """[(kind, name, file)] of what the original's source shows."""
    out = []
    for root in roots:
        for file in sorted(root.rglob('*.java')):
            if file.stem in ('package-info', 'module-info'):
                continue
            path, text = file.relative_to(root).as_posix(), code_only(file.read_text(errors='replace'))
            out.append(('class', file.stem, path))
            for kind, words in FOUND.items():
                for found in re.finditer(words, text):
                    name = next((g for g in reversed(found.groups()) if g), file.stem)
                    out.append((kind, name, path))
            if '@Mixin' in text:
                for found in re.finditer(CHANGED, text, re.S):
                    for name in re.findall(r'method\s*=\s*\{?\s*((?:"[^"]+"\s*(?:,|\+)?\s*)+)', found[1]):
                        out += [('method it changes', re.split(r'[(;]', one)[0], path) for one in re.findall(r'"([^"]+)"', name)]
    return list(dict.fromkeys(out))


def of_jar(jar, ours):
    """What the original's file brings as data and assets and ours doesn't, by name. The newer game moved nothing that a mod names."""
    have = {p.relative_to(ours).as_posix() for kind in ('data', 'assets') for p in (ours / kind).rglob('*')} if ours.exists() else set()
    with zipfile.ZipFile(jar) as file:
        return [('file', Path(n).name, n) for n in sorted(file.namelist()) if re.match(r'(data|assets)/[^/]+/.*\.\w+$', n) and n not in have]


def named(kind, name, path, port, code):
    """Whether PORT.md says something about it, or our code has the same word for what a player types or reads."""
    if kind in ('setting', 'command', 'key') and f'"{name}"' in code:
        return True
    for glob in set(re.findall(r'[\w./{}-]*\*[\w./*-]*', port)):
        if '/' in glob and fnmatchcase(path, glob if kind == 'file' and glob.startswith(('data', 'assets')) else f'*/{glob}*'):
            return True
    last = name.split('.')[-1]
    whole = path if kind == 'file' else name
    folders = [str(p) for p in Path(path).parents if len(p.parts) > 2] if kind == 'file' else []
    return any(re.search(rf'(?<![\w]){re.escape(word)}(?![\w])', port) for word in dict.fromkeys((whole, name, Path(name).stem if kind == 'file' else last, *folders)))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('mod')
    parser.add_argument('--setup', type=Path, required=True)
    parser.add_argument('--all', action='store_true')
    args = parser.parse_args()
    java, ours = tomllib.loads(args.setup.read_text())['java'], MODS / args.mod
    everything = [*of_source([Path(java['source']) / root for root in java['source_roots']]), *of_jar(java['mods'][0], ours)]
    port = (ours / 'PORT.md').read_text()
    code = '\n'.join(p.read_text() for p in sorted((ours / 'src').rglob('*.rs')))
    missing = [one for one in everything if not named(*one, port, code)]
    folders = Counter((one[0], one in missing, str(Path(one[2]).parent)) for one in everything if one[0] == 'file')
    for one in everything if args.all else missing:
        many = folders.pop((one[0], one in missing, str(Path(one[2]).parent)), 0) if one[0] == 'file' else 1
        if many:
            print(f'{"MISSING" if one in missing else "named  "} {one[0]}: {one[1]}  ({one[2]})' + (f' and {many - 1} more in that folder' if many > 1 else ''))
    print(f'{len(everything)} things in the original, {len(missing)} not named in PORT.md')
    return bool(missing or not everything)


if __name__ == '__main__':
    sys.exit(main())
