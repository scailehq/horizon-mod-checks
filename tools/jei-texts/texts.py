#!/usr/bin/env python3
"""Are the texts that JEI-H brings itself the ones a player of the original sees?

    texts.py --setup SETUP.toml --engine HORIZON_ENGINE_WITH_THE_MOD --out FOLDER

JEI shows the names of tags. In Java NeoForge brings those, and Horizon has none, so ours has them itself. Each text of ours that the original's
own file doesn't have must be in NeoForge's file, with the same words. And of the tags that JEI has pages for, none may be left out.
"""
import argparse
import json
import sys
import tomllib
import zipfile
from pathlib import Path

OURS = Path(__file__).resolve().parents[2] / 'mods/jei/assets/jei/lang/en_us.json'
KINDS = ('tag.item.', 'tag.block.', 'tag.fluid.')


def texts(jar):
    """Every English text in a jar."""
    with zipfile.ZipFile(jar) as inside:
        return {key: text for name in inside.namelist() if name.startswith('assets/') and name.endswith('/lang/en_us.json')
                for key, text in json.loads(inside.read(name)).items()}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--setup', type=Path, required=True)
    parser.add_argument('--engine')
    parser.add_argument('--out', type=Path)
    java = tomllib.loads(parser.parse_args().setup.read_text())['java']
    found = sorted(Path(java['home']).glob('libraries/net/neoforged/neoforge/*/neoforge-*-universal.jar'))
    if len(found) != 1:
        print(f"{len(found)} files of NeoForge in {java['home']}, so nothing was compared")
        return 2
    neoforge, original, ours = texts(found[0]), texts(java['mods'][0]), json.loads(OURS.read_text())
    extra = {key: text for key, text in ours.items() if key not in original}
    wrong = [f'{key}: ours {text!r}, NeoForge {neoforge.get(key)!r}' for key, text in extra.items() if neoforge.get(key) != text]
    wrong += [f'{key}: NeoForge has it, ours not' for key in neoforge if key.startswith(KINDS) and key not in ours]
    print('\n'.join(wrong + [f'{len(extra)} texts of tags compared with NeoForge, {len(wrong)} different']))
    return bool(wrong) or not extra


if __name__ == '__main__':
    sys.exit(main())
