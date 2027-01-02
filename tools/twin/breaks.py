"""Builds copies of the original or the port with one deliberate mistake in them."""
import os
import re
import shutil
import subprocess
import threading
import tomllib
import zipfile
from pathlib import Path

import shared
import switches


BUILDING = threading.Lock()  # the launcher builds one at a time anyway


class BuildError(RuntimeError):
    pass


def change(root, item):
    path = Path(root) / item['file']
    text = path.read_text()
    if text.count(item['find']) != 1:
        raise BuildError(f'{item["name"]}: the text to break is there {text.count(item["find"])} times')
    path.write_text(text.replace(item['find'], item['put']))


def command(argv, **kw):
    done = subprocess.run([str(a) for a in argv], capture_output=True, text=True, **kw)
    if done.returncode:
        raise BuildError(f'{Path(str(argv[0])).name} failed:\n{done.stdout[-3000:]}{done.stderr[-3000:]}')
    return done.stdout


def build(item, setup, folder):
    """The setup with one broken build in place of the sound one."""
    folder = Path(folder)
    folder.mkdir(parents=True)
    make = java if item['side'] == 'java' else port
    return make(item, setup, folder)


def together(items, setup, folder):
    """{mistake's name: the setup with it}, all in one game with a switch for each. None stands for that game with no mistake at all."""
    own = setup['horizon']
    made = export(own, Path(folder), lambda source: switches.put_in(source, items))
    return {name: {**setup, 'horizon': {**own, 'with_mods': made, 'mistake': number}}
            for number, name in enumerate([None, *(item['name'] for item in items)])}


def notes_only(source, folder):
    """Notes such as @Nullable come from libraries that a game doesn't have. They do nothing, so empty ones let the source compile."""
    folder.mkdir(parents=True)
    wanted = r'\b(javax\.annotation|org\.jetbrains\.annotations)\.(Nullable|Nonnull|NotNull|ParametersAreNonnullByDefault|UnknownNullability)\b'
    for package, name in {found for file in source.rglob('*.java') for found in re.findall(wanted, file.read_text(errors='replace'))}:
        file = folder / package.replace('.', '/') / f'{name}.java'
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(f'package {package};\npublic @interface {name} {{}}\n')
    # These two hold more than a name
    more = {'org.jetbrains.annotations.ApiStatus': 'public class ApiStatus {{ {} }}'.format(' '.join(
                f'public @interface {name} {{}}' for name in ('Internal', 'Experimental', 'NonExtendable', 'OverrideOnly', 'Obsolete'))),
            'org.intellij.lang.annotations.MagicConstant': 'public @interface MagicConstant { long[] intValues() default {}; long[] flags() default {}; }'}
    for name, text in more.items():
        if any(name in file.read_text(errors='replace') for file in source.rglob('*.java')):
            file = folder / (name.replace('.', '/') + '.java')
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(f'package {name.rpartition(".")[0]};\n{text}\n')
    return folder


def in_jars(jars, folder):
    """The jars that lie in other jars, such as MixinExtras in NeoForge. The game finds them there itself, the compiler doesn't."""
    folder.mkdir(parents=True)
    for jar in jars:
        with zipfile.ZipFile(jar) as held:
            for name in held.namelist():
                if name.startswith('META-INF/jarjar/') and name.endswith('.jar'):
                    (folder / Path(name).name).write_bytes(held.read(name))
    return sorted(map(str, folder.iterdir()))


def java(item, setup, folder):
    """Compiles the changed source file and swaps its classes in a copy of the original's jar."""
    own = setup['java']
    source = folder / 'source'
    shutil.copytree(own['source'], source, ignore=shutil.ignore_patterns('.git'))
    change(source, item)
    home, classes = Path(own['home']), folder / 'classes'
    jars = sorted(str(p) for p in [*home.glob('libraries/**/*.jar'), *home.glob('versions/**/*.jar')])
    jars += in_jars(home.glob('libraries/net/neoforged/neoforge/*/*.jar'), folder / 'jars in jars')
    notes = notes_only(source, folder / 'notes only')

    def compile(*roots):
        command([Path(own['java']).with_name('javac'), '-proc:none', '-nowarn', '-d', classes,
                 '-cp', ':'.join([*own['mods'], *jars]), '-sourcepath', ':'.join(map(str, roots)),
                 source / item['file']])
    try:
        compile(*(source / r for r in own['source_roots']), notes)
    except BuildError:  # other files of the mod need what only its own build opens up, such as private fields. Its finished classes do as well
        shutil.rmtree(classes, ignore_errors=True)
        compile(notes)
    jar = folder / 'broken.jar'
    fresh = {str(p.relative_to(classes)): p.read_bytes() for p in classes.rglob('*.class')}
    with zipfile.ZipFile(own['mods'][0]) as old, zipfile.ZipFile(jar, 'w') as new:
        for entry in old.infolist():
            new.writestr(entry, fresh.get(entry.filename, old.read(entry)))
    return {**setup, 'java': {**own, 'mods': [str(jar), *own['mods'][1:]]}}


def port(item, setup, folder):
    """Builds the changed port into a server of its own with Horizon's launcher. A mistake with several threads gets the
    pauses too, as in the check: they bring two regions to the same spot, and nobody has to wait for that to happen."""
    own = setup['horizon']

    def with_pauses(source):
        change(source, item)
        _, not_done = shared.put_in(source)
        if not_done:
            raise BuildError(f'{item["name"]}: no pause can be put at {", ".join(not_done)}')
    return {**setup, 'horizon': {**own, 'with_mods': export(own, folder, with_pauses if item.get('threads') else item)}}


def export(own, folder, item=None):
    """A game with the port built in, as a player's launcher builds it. `item` is a break to make first, or what else to do with the copied source."""
    mods, out = folder / 'mods', folder / 'server'
    source = mods / Path(own['source']).name
    shutil.copytree(own['source'], source, ignore=shutil.ignore_patterns('target', '.horizon'))
    for other in map(Path, own.get('beside', [])):  # what this mod can't do without, and our test machines
        name = tomllib.loads((other / 'horizon-mod.toml').read_text())['id']
        shutil.copytree(other, mods / name, ignore=shutil.ignore_patterns('target', '.horizon'))
    if callable(item):
        item(source)
    elif item:
        change(source, item)
    home = own.get('launcher_env', {}).get('HORIZON_LAUNCHER_HOME')
    with BUILDING:
        for old in Path(home).glob('native/prebuilt-build/*/stage-*') if home else ():  # see ../launcher-build/build.sh
            shutil.rmtree(old, ignore_errors=True)
        command([Path(__file__).resolve().parents[1] / 'launcher-build/launcher.sh', own['launcher'], 'native-build', mods, '--server-output', out, '--version', own['version'],
                 '--trust-native-code'], env={**os.environ, **own.get('launcher_env', {})})
        # The launcher also keeps the server of every version it ever made, 1.5 GB each.
        if home:
            shutil.rmtree(Path(home) / 'native/server-builds', ignore_errors=True)
    return str(Path(out) / 'horizon-engine')
