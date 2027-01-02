#!/usr/bin/env python3
"""Fetches everything a twin run needs onto a Linux computer and writes its setup file.

    setup.py FOLDER --horizon-files DIR --horizon TAG --original scripts/MOD/original.toml \\
             --port ../../mods/MOD --accept-minecraft-eula

Safe to run again: what is there already is kept. To move to another Horizon build, run it with the
new files and the new TAG; each build gets a folder of its own. README.md has the details.
"""
import argparse
import hashlib
import http.client
import json
import os
import shutil
import subprocess
import sys
import tarfile
import time
import tomllib
import urllib.parse
import urllib.request
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'launcher-build'))
import together  # noqa: E402

MANIFEST = 'https://piston-meta.mojang.com/mc/game/version_manifest_v2.json'
OBJECTS = 'https://resources.download.minecraft.net'
NEOFORGE = 'https://maven.neoforged.net/releases/net/neoforged/neoforge/{0}/neoforge-{0}-installer.jar'
JDK = 'https://api.adoptium.net/v3/binary/latest/25/ga/linux/x64/jdk/hotspot/normal/eclipse'


def asked(request, timeout):
    """What a site answers. Thousands of files, so now and then a line breaks."""
    for wait in (3, 10, None):
        try:
            return urllib.request.urlopen(request, timeout=timeout).read()
        except (OSError, http.client.HTTPException) as error:
            if not wait or getattr(error, 'code', 500) < 500:
                raise
            time.sleep(wait)


def fetch(url, path, check=None):
    """Downloads once. `check` is (algorithm, hex digest)."""
    path = Path(path)

    def sound(data):
        return check is None or hashlib.new(check[0], data).hexdigest() == check[1]

    if path.exists() and sound(path.read_bytes()):
        return path
    request = urllib.request.Request(url, headers={'User-Agent': 'twin-run'})
    data = asked(request, 300)
    if not sound(data):
        raise SystemExit(f'{url} is not the file it should be')
    path.parent.mkdir(parents=True, exist_ok=True)
    part = path.with_name(path.name + '.part')
    part.write_bytes(data)
    part.replace(path)
    return path


def file_name(original):
    return urllib.parse.unquote(original['url'].rsplit('/', 1)[1])


def original_jar(original, folder, kept=None):
    """The original mod's file, in `folder`. `kept` is our own copy of the originals: it is used first, because a mod can
    disappear from the internet, and a file that isn't in it yet is put there."""
    name, check = file_name(original), ('sha512', original['sha512'])
    ours = kept and Path(kept) / name
    there = bool(ours and ours.exists())
    jar = fetch(ours.resolve().as_uri() if there else original['url'], Path(folder) / name, check)
    if ours and not there:
        fetch(jar.resolve().as_uri(), ours, check)
    return jar


def helper_jar(folder, java, neoforge, made, originals=()):
    """The NeoForge half of a test mod of our own, such as tools/test-machines, as a jar. Made again each time: it takes seconds. It can call
    the code of `originals`, the mods it is played beside."""
    source, classes, jar = folder / 'neoforge', made / f'{folder.name}-classes', made / f'{folder.name}.jar'
    shutil.rmtree(classes, ignore_errors=True)
    call(java.with_name('javac'), '-proc:none', '-nowarn', '-d', classes, '-cp', ':'.join(map(str, [*sorted(neoforge.glob('libraries/**/*.jar')), *originals])),
         *sorted(source.rglob('*.java')))
    with zipfile.ZipFile(jar, 'w') as new:
        for path in sorted(p for p in classes.rglob('*') if p.is_file()):
            new.write(path, path.relative_to(classes))
        for path in sorted(p for p in source.rglob('*') if p.is_file() and p.suffix != '.java'):
            new.write(path, 'META-INF/neoforge.mods.toml' if path.name == 'neoforge.mods.toml' else path.relative_to(source))
    return jar


def beside(original, mod):
    """[(its folder in our own copy of the originals, what original.toml says of it)]: the original first, then what it can't start without."""
    return [(mod, original), *((one['mod'], one) for one in original.get('beside', []))]


def call(*argv, env=None, cwd=None):
    print('+', *argv, flush=True)
    subprocess.run([str(a) for a in argv], check=True, env=env, cwd=cwd)


def about_version(root, version):
    listed = json.loads(asked(MANIFEST, 60))['versions']
    entry = next(v for v in listed if v['id'] == version)
    return json.loads(fetch(entry['url'], root / f'versions/{version}/{version}.json',
                            ('sha1', entry['sha1'])).read_text())


def reports(root, version, java):
    """What Mojang's own server says about its packets and names, for the players of bot.py, as
    (folder, number of the network protocol)."""
    folder = root / f'reports-{version}'
    server = about_version(root, version)['downloads']['server']
    jar = fetch(server['url'], folder / 'server.jar', ('sha1', server['sha1']))
    if not (folder / 'out/reports/packets.json').exists():
        call(java, '-DbundlerMainClass=net.minecraft.data.Main', '-jar', jar, '--reports', '--output',
             folder / 'out', cwd=folder)
    with zipfile.ZipFile(jar) as inside:
        return folder / 'out/reports', json.loads(inside.read('version.json'))['protocol_version']


def minecraft(root, version):
    """The client, server, libraries and assets from Mojang, laid out as its launcher does."""
    about = about_version(root, version)
    client, server, index = about['downloads']['client'], about['downloads']['server'], about['assetIndex']
    jobs = {root / f'versions/{version}/{version}.jar': (client['url'], client['sha1']),
            root / 'server.jar': (server['url'], server['sha1'])}
    for library in about['libraries']:
        if artifact := library.get('downloads', {}).get('artifact'):
            jobs[root / 'libraries' / artifact['path']] = (artifact['url'], artifact['sha1'])
    assets = json.loads(fetch(index['url'], root / f'assets/indexes/{index["id"]}.json',
                              ('sha1', index['sha1'])).read_text())
    for item in assets['objects'].values():
        name = f'{item["hash"][:2]}/{item["hash"]}'
        jobs[root / 'assets/objects' / name] = (f'{OBJECTS}/{name}', item['hash'])
    print(f'Minecraft {version}: {len(jobs)} files', flush=True)
    with ThreadPoolExecutor(64) as pool:
        list(pool.map(lambda job: fetch(job[1][0], job[0], ('sha1', job[1][1])), jobs.items()))


def unpack(archive, folder):
    """Unpacks into a folder of its own, once."""
    if not folder.exists():
        part = folder.with_name(folder.name + '.part')
        shutil.rmtree(part, ignore_errors=True)
        with tarfile.open(archive) as tar:
            tar.extractall(part, filter='tar')
        part.rename(folder)
    inside = list(folder.iterdir())
    return inside[0] if len(inside) == 1 and inside[0].is_dir() else folder


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('folder', type=Path)
    parser.add_argument('--horizon-files', type=Path, required=True,
                        help='the saved copy: a folder for TAG, one for its SDK and one for the launcher')
    parser.add_argument('--horizon', required=True, metavar='TAG')
    parser.add_argument('--original', type=Path, required=True)
    parser.add_argument('--port', type=Path, required=True,
                        help="the port's folder when it is native, or its finished .hmod file when it isn't")
    parser.add_argument('--minecraft', default='26.4.1', help="Horizon's Minecraft version")
    parser.add_argument('--accept-minecraft-eula', action='store_true', required=True,
                        help='every server a run starts needs https://aka.ms/MinecraftEULA accepted by its owner')
    args = parser.parse_args()
    root, saved = args.folder.resolve(), args.horizon_files.resolve()
    original, packed = tomllib.loads(args.original.read_text()), args.port.suffix == '.hmod'
    root.mkdir(parents=True, exist_ok=True)

    theirs = '.'.join(original['neoforge'].split('.')[:3])
    for version in (theirs, args.minecraft):  # first, because more than one job below reads these
        about_version(root / 'mc', version)
    neoforge = root / f'neoforge-{original["neoforge"]}'
    source = root / 'originals' / args.original.resolve().parent.name
    kept = saved.parent / 'originals'

    def install(java, env):
        if not next(neoforge.glob('libraries/net/neoforged/neoforge/*/unix_args.txt'), None):
            installer = fetch(NEOFORGE.format(original['neoforge']), root / 'neoforge-installer.jar')
            neoforge.mkdir(exist_ok=True)
            call(java, '-jar', installer, '--installServer', neoforge, env=env, cwd=neoforge)  # it writes its log where it's started

    def read_original():
        jars = [original_jar(one, root / 'mods', kept / mod if kept.is_dir() else None) for mod, one in beside(original, args.original.resolve().parent.name)]
        if not source.exists():
            call('git', 'clone', '-q', original['repository'], source)
        call('git', '-C', source, 'checkout', '-q', original['commit'])
        return jars

    # None of these needs another one, only that Java is there
    with ThreadPoolExecutor() as pool:
        files, read = pool.submit(minecraft, root / 'mc', args.minecraft), pool.submit(read_original)
        java = unpack(fetch(JDK, root / 'jdk.tar.gz'), root / 'jdk') / 'bin/java'
        env = {**os.environ, 'JAVA_HOME': str(java.parent.parent)}
        installed = pool.submit(install, java, env)
        said = [pool.submit(reports, root / 'mc', version, java) for version in dict.fromkeys((theirs, args.minecraft))]
        for job in (files, installed):
            job.result()
        jars = read.result()
        (java_reports, java_protocol), (horizon_reports, horizon_protocol) = said[0].result(), said[-1].result()

    home = root / 'launcher-home'
    folders = {'HORIZON_SDK_BASE': str(saved), 'XDG_DATA_HOME': str(home / 'data'),
               'XDG_CONFIG_HOME': str(home / 'config'), 'HORIZON_LAUNCHER_HOME': str(home / 'hl')}
    launcher_env = {**env, **folders}
    found = sorted(saved.glob(f'{os.environ.get("LAUNCHER_BUILD", "launcher-*")}/horizon-launcher-linux-x86_64.tar.gz'))
    if len(found) != 1:
        raise SystemExit(f'{len(found)} launchers in {saved}: say which one with LAUNCHER_BUILD, see tools/workshop/env.sh')
    archive, = found
    launcher = next(p for p in [unpack(archive, root / archive.parent.name)]
                    for p in p.rglob('horizon-launcher') if p.is_file())
    build = home / 'hl/versions' / args.horizon
    if not build.exists():
        plain = unpack(saved / args.horizon / 'horizon-linux-x86_64.tar.gz', root / f'game-{args.horizon}')
        shutil.copytree(plain, build)
        (build / '.installed').touch()
    resources = build / '.local/horizon-client' / args.minecraft
    if not (resources / 'horizon-resources.json').exists():
        call(launcher, 'prepare', '--minecraft', root / 'mc', '--version', args.horizon, env=launcher_env)

    # A test mod of ours that is played beside this one, in both games
    helper = Path(__file__).resolve().parents[2] / original['helper'] if 'helper' in original else None
    jars += [helper_jar(helper, java, neoforge, root / 'mods', jars)] if helper else []

    # Our mods that every game with this one needs too. checks.py has the same list for the sound game, see Mod.beside
    port = args.port.resolve()
    needed = [] if packed else [str(folder) for folder in together.around(port.name, [port.parent]).values() if folder]
    needed += [str(helper / "horizon")] if helper and not packed else []

    setup = root / f'{args.original.resolve().parent.name}-{args.horizon}.toml'
    text = json.dumps  # JSON strings and lists of strings are TOML too
    setup.write_text('\n'.join([
        '[java]', f'java = {text(str(java))}', f'home = {text(str(neoforge))}', f'mods = {text([str(jar) for jar in jars])}',
        f'source = {text(str(source))}', f'source_roots = {text(original["source_roots"])}',
        f'reports = {text(str(java_reports))}', f'protocol = {java_protocol}', '',
        '[horizon]', f'program = {text(str(build / "horizon-server"))}',
        f'plain = {text(str(build / "horizon-client"))}', f'resources = {text(str(resources))}',
        *([] if packed else [f'source = {text(str(args.port.resolve()))}']), f'launcher = {text(str(launcher))}',
        *([f'beside = {text(needed)}'] if needed else []), f'version = {text(args.horizon)}', f'reports = {text(str(horizon_reports))}',
        f'protocol = {horizon_protocol}', *([f'mods = {text([str(args.port.resolve())])}'] if packed else []),
        '', '[horizon.launcher_env]',
        *(f'{k} = {text(v)}' for k, v in {**folders, "JAVA_HOME": env["JAVA_HOME"]}.items()), '']))
    print(f'Ready: {setup}')


if __name__ == '__main__':
    main()
