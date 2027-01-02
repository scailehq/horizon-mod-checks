"""Starts a throwaway Java or Horizon server and gives both the same controls."""
import itertools
import json
import os
import random
import re
import secrets
import shutil
import signal
import socket
import subprocess
import tempfile
import time
import tomllib
import zipfile
from pathlib import Path

import snbt
import switches
from rcon import Lines, Rcon, RconError

PROPERTIES = {
    'online-mode': 'false', 'level-seed': '424242', 'level-type': 'minecraft:flat',
    'generate-structures': 'false', 'gamemode': 'creative', 'difficulty': 'normal',
    'view-distance': '4', 'simulation-distance': '4', 'spawn-protection': '0',
    'pause-when-empty-seconds': '-1', 'spawn-monsters': 'false', 'max-tick-time': '-1',
    'server-ip': '127.0.0.1', 'enable-rcon': 'true', 'broadcast-rcon-to-ops': 'false',
    'sync-chunk-writes': 'false', 'max-players': '100', 'function-permission-level': '4',
}
ENTITY = re.compile(r'has the following entity data: ')
BLOCK = re.compile(r'has the following block data: ')
STORAGE = re.compile(r'has the following contents: ')


DONE = 'twin:done'  # the storage where the game itself writes which commands worked
STOPPING = 60  # seconds a server gets to stop. Both games need two at most
ENDED = 'ended.txt'  # in a server's folder: how it ended, when that wasn't well


def tells(path, text):
    """A file of a script's data pack. A function answers 1 at its end, or nobody could tell whether it ran that far."""
    return f'{text.rstrip()}\nreturn 1\n' if re.fullmatch(r'data/[^/]+/functions?/.+\.mcfunction', path) else text


# How Horizon shares its work: one thread, `parallel_tick` inside each tick, or a thread for every
# group of players far from the others.
THREADS = {'off': '', 'parallel': 'engine.parallel_tick=true', 'regions': '[regions]\nenabled = true'}


class ServerError(RuntimeError):
    pass


RUNNING = set()  # the servers' processes, for `kill_all`


def kill_all():
    """Ends every server at once, for when the run itself is told to stop."""
    for process in list(RUNNING):
        kill(process.pid)


def end_together():
    """From now on, a run that is told to stop ends its servers first."""
    def stop(*_):
        kill_all()
        os._exit(143)

    signal.signal(signal.SIGTERM, stop)
    signal.signal(signal.SIGINT, stop)


def children():
    """{process: the ones it started that still run, or whose end it hasn't read yet}"""
    found = {}
    for stat in Path('/proc').glob('[0-9]*/stat'):
        try:
            found.setdefault(int(stat.read_text().rpartition(')')[2].split()[1]), []).append(int(stat.parent.name))
        except (OSError, ValueError):  # it ended meanwhile
            pass
    return found


def kill(first):
    """Ends a process and everything it started. Horizon's server starts the game in a group of its own, so
    ending only the server's group would leave the game running for ever."""
    parents, left = children(), [first]
    while left:
        pid = left.pop()
        left += parents.get(pid, [])
        try:
            os.kill(pid, signal.SIGKILL)
        except ProcessLookupError:
            pass


PORTS = itertools.count(random.randrange(15000, 28000))


def free_port():
    """One this program never gives twice, and below those the system hands to players' connections,
    which could otherwise take it before the server does."""
    for port in PORTS:
        with socket.socket() as s:
            try:
                s.bind(('127.0.0.1', port))
                return port
            except OSError:
                continue


class Server:
    """One running server in a folder of its own. Subclasses say how to start it."""
    engine = '?'

    def __init__(self, folder, setup, start_timeout=300):
        self.folder, self.setup, self.start_timeout = Path(folder), setup, start_timeout
        self.password = secrets.token_hex(16)
        self.regions = setup.get('threads') == 'regions'
        self.process = self.rcon = self.now = self.lines = None

    # -- starting and stopping

    def __enter__(self):
        if self.folder.exists():
            raise ServerError(f'{self.folder} exists: every run needs a fresh world')
        self.folder.mkdir(parents=True)
        try:
            self.prepare()
            self.launch()
        except BaseException:
            self.stop()
            raise
        return self

    def __exit__(self, *_):
        self.stop()

    def properties(self):
        self.port = free_port()
        self.rcon_port = free_port()
        return PROPERTIES | {'server-port': str(self.port), 'rcon.port': str(self.rcon_port),
                             'rcon.password': self.password} | self.setup.get('properties', {})

    def write_files(self, files):
        for name, text in files.items():
            path = self.folder / name
            path.parent.mkdir(parents=True, exist_ok=True)
            part = path.with_name(path.name + '.part')
            part.write_text(text)
            os.replace(part, path)

    def write_packs(self):
        for name, files in self.setup.get('packs', {}).items():
            self.write_files({f'world/datapacks/{name}/{k}': tells(k, v) for k, v in files.items()})

    def spawn(self, argv, env=None):
        self.log = (self.folder / 'twin-server.log').open('ab')
        self.process = subprocess.Popen([str(a) for a in argv], cwd=self.folder, env=env,
                                        stdin=subprocess.DEVNULL, stdout=self.log,
                                        stderr=subprocess.STDOUT, start_new_session=True)
        RUNNING.add(self.process)

    def log_text(self):
        path = self.folder / 'twin-server.log'
        return path.read_text(errors='replace') if path.exists() else ''

    def connect(self):
        deadline = time.time() + self.start_timeout
        while time.time() < deadline:
            if self.process.poll() is not None:
                raise ServerError(f'the {self.engine} server stopped while starting:\n'
                                  + self.log_text()[-3000:])
            try:
                rcon = Rcon(self.rcon_port, self.password)
                if 'game time is' in rcon.run('time query gametime').lower():
                    self.rcon = rcon
                    return
                rcon.close()
            except (OSError, RconError):
                pass
            if 'Unable to initialise RCON' in self.log_text():
                break
            time.sleep(0.25)
        raise ServerError(f'the {self.engine} server did not answer in {self.start_timeout} s:\n'
                          + self.log_text()[-3000:])

    def stop(self):
        """Ends the server as its owner would, and writes down when it doesn't end well."""
        asked, before = False, self.process and self.process.poll()
        if self.lines:
            self.lines.close()
            self.lines = None
        if self.rcon:
            try:
                self.rcon.run('stop')
                asked = True
            except (OSError, RconError):
                pass
            self.rcon.close()
            self.rcon = None
        if self.process and self.process.poll() is None:
            until = time.time() + STOPPING
            self.ask_to_stop(until if asked else 0)
            try:
                self.process.wait(max(1, until - time.time()))
            except subprocess.TimeoutExpired:
                self.ended_badly(f'the server was told to stop and still ran {STOPPING} seconds later, so it had to be killed')
                asked = False
                kill(self.process.pid)
                self.process.wait()
        if self.process in RUNNING and (code := before or asked and self.process.returncode):
            self.ended_badly(f'the server {"broke down" if before else "ended with an error when it was told to stop"}, exit code {code}')
        RUNNING.discard(self.process)
        if getattr(self, 'log', None):
            self.log.close()

    def ended_badly(self, how):
        with (self.folder / ENDED).open('a') as file:
            file.write(f'{how}\n')

    def ask_to_stop(self, until):
        """Anything a server needs besides the `stop` command, which it got when there is time left for it."""

    # -- the same controls for both games

    def run(self, command):
        return self.rcon.run(command)

    def ask(self, commands):
        """{command: its answer}, for questions that change nothing."""
        return {command: self.run(command) for command in dict.fromkeys(commands)}

    def game_time(self):
        answer = self.run('time query gametime')
        numbers = re.findall(r'\d+', answer)
        if not numbers:
            raise ServerError(f'no game time in {answer!r}')
        return int(numbers[-1])

    def freeze(self, rate=1000):
        answer = self.run('tick freeze')
        if 'frozen' not in answer.lower():
            raise ServerError(f'the game did not freeze: {answer!r}')
        self.run(f'tick rate {rate}')  # only makes the frozen server answer faster
        self.rate = rate

    def step(self):
        """Exactly one game tick."""
        before = self.now if self.now is not None else self.game_time()
        answer = self.run('tick step 1')
        if 'step' not in answer.lower():
            raise ServerError(f'the game did not step: {answer!r}')
        deadline = time.time() + 30
        while (now := self.game_time()) == before:
            if time.time() > deadline:
                raise ServerError('a tick never finished')
        if now != before + 1:
            raise ServerError(f'one step moved the clock by {now - before} ticks')
        self.now = now

    def turns(self, count):
        """Waits until the game went round so often: each time it takes what the players sent, does it, and tells them. Java answers commands
        between two turns, so they say nothing about it there: it gets a time in which it goes round three times as often."""
        time.sleep(0.03 * count)

    def look_again(self):
        """Nothing in Java, where who becomes an operator is one at once."""

    def data(self, answer, marker):
        """Every value printed after `marker` in one answer."""
        out, at = [], 0
        while found := marker.search(answer, at):
            value, at = snbt.parse(answer, found.end())
            out.append(value)
        return out


class JavaServer(Server):
    """NeoForge with the original mods. `home` is an installed NeoForge server."""
    engine = 'Java'
    # A run lasts seconds, so less compiling beats faster code.
    QUICK = ('-XX:TieredStopAtLevel=1', '-XX:+UseSerialGC')

    def prepare(self):
        home = Path(self.setup['home'])
        for name in ('libraries', 'versions'):
            if (home / name).exists():
                (self.folder / name).symlink_to(home / name)
        mods = self.folder / 'mods'
        mods.mkdir()
        for jar in self.setup.get('mods', []):
            shutil.copy2(jar, mods)
        self.write_files({
            'server.properties': ''.join(f'{k}={v}\n' for k, v in self.properties().items()),
            'eula.txt': 'eula=true\n'})
        self.write_files(self.setup.get('files', {}))
        self.write_packs()

    def launch(self):
        args = next(Path(self.setup['home']).glob(
            'libraries/net/neoforged/neoforge/*/unix_args.txt'))
        self.spawn([self.setup['java'], '-Xmx2G', *self.QUICK, '-Duser.language=en',
                    f'@{args}', 'nogui'])
        self.connect()


class HorizonServer(Server):
    """The Horizon server with our ports. `program` is horizon-server, `engine_path` the game built
    with the native mods (or the plain game)."""
    engine = 'Horizon'

    def prepare(self):
        setup, properties = self.setup, self.properties()
        command = [setup['program'], '--dir', self.folder, 'init', '--eula', '--yes', '--offline',
                   '--no-whitelist', '--world', 'world', '--seed', properties['level-seed'],
                   '--level-type', properties['level-type']]
        done = subprocess.run([str(c) for c in command], capture_output=True, text=True,
                              env=self.environment())
        if done.returncode:
            raise ServerError(f'horizon-server init failed:\n{done.stdout}{done.stderr}')
        config = {'server.port': properties['server-port'], 'server.bind': '127.0.0.1',
                  'server.max_players': properties['max-players'],
                  'server.view_distance': '4', 'server.simulation_distance': '4',
                  'world.game_mode': 'creative', 'world.difficulty': 'normal',
                  'world.generate_structures': properties['generate-structures'], 'backups.every': '0',
                  'engine.path': str(setup['engine_path']),
                  'engine.resources': str(setup['resources']),
                  'engine.restart_on_crash': 'false', 'panel.bind': ''}
        if 'generator-settings' in properties:
            config['world.generator_settings'] = properties['generator-settings']
        self.horizon('config', 'set', *(f'{k}={v}' for k, v in config.items()))
        self.extra_properties(properties)
        self.share_work(setup.get('threads', 'off'))
        self.add_mods(setup.get('mods', []))
        self.write_files(setup.get('files', {}))
        self.write_packs()

    def talk(self):
        if not self.lines:
            said = json.loads((self.folder / '.horizon/engine.json').read_text())
            self.lines = Lines(said['port'], said['token'])
        return self.lines

    def run(self, command):
        return self.talk().run(command)

    def look_again(self):
        """With regions, a new operator can be forgotten when their land goes to another thread in that moment. Any change to who may come in
        makes Horizon read the list again, so an address that nobody has is shut out and let in."""
        if self.regions:
            self.turns(2)
            self.run('ban-ip 192.0.2.1')
            self.run('pardon-ip 192.0.2.1')

    def turns(self, count):
        """A command takes a turn of its own here, so this is known and not guessed. With a running clock a turn lasts as long as a tick."""
        for _ in range(count):
            self.run('time query gametime')

    def ask(self, commands):
        """Many at once, see Lines."""
        commands = list(dict.fromkeys(commands))
        return self.talk().ask(commands) if len(commands) > 1 else super().ask(commands)

    def share_work(self, threads):
        if threads == 'parallel':
            self.horizon('config', 'set', THREADS[threads])
        elif threads == 'regions':
            path = self.folder / 'server.toml'
            text = path.read_text()
            if re.search(r'(?m)^\[regions\]', text):
                raise ServerError('server.toml already has [regions]')
            path.write_text(f'{text}\n{THREADS[threads]}\n')

    def add_mods(self, mods):
        """The ones that aren't native, as they are handed out, each turned on."""
        names = [tomllib.loads(zipfile.ZipFile(mod).read('horizon-mod.toml').decode())['id'] for mod in mods]
        if mods:
            (self.folder / 'horizon-mods').mkdir()
            (self.folder / 'horizon-mods.txt').write_text(''.join(f'mod.{name}:true\n' for name in names))
        for mod in mods:
            shutil.copy2(mod, self.folder / 'horizon-mods')
        # Translating a WebAssembly mod for this processor takes half a minute, so it's kept.
        for kept in self.translated().glob('*.cwasm') if mods else ():
            (self.folder / '.horizon-cache/wasm').mkdir(mode=0o700, parents=True, exist_ok=True)
            shutil.copy2(kept, self.folder / '.horizon-cache/wasm')

    def translated(self):
        return Path(tempfile.gettempdir()) / 'twin-translated' / Path(self.setup['program']).parent.name

    def stop(self):
        super().stop()
        for made in (self.folder / '.horizon-cache/wasm').glob('*.cwasm'):
            kept = self.translated() / made.name  # its name says which mod and which build it is for
            if not kept.exists():
                kept.parent.mkdir(parents=True, exist_ok=True)
                part = kept.with_name(f'{kept.name}.{os.getpid()}.{self.port}')
                shutil.copy2(made, part)
                part.replace(kept)

    def extra_properties(self, properties):
        known = ('server-port', 'server-ip', 'level-seed', 'level-type', 'online-mode',
                 'view-distance', 'simulation-distance', 'gamemode', 'difficulty',
                 'generate-structures', 'max-players', 'generator-settings')
        lines = [f'{json.dumps(k)} = {json.dumps(v)}' for k, v in properties.items() if k not in known]
        path = self.folder / 'server.toml'
        text = path.read_text()
        head = '\n'.join(lines) + '\n'
        if re.search(r'(?m)^\[properties\]\s*$', text):
            text = re.sub(r'(?m)^\[properties\]\s*$', lambda _: '[properties]\n' + head, text, count=1)
        else:
            text += '\n[properties]\n' + head
        path.write_text(text)

    def environment(self):
        """Folders of its own, so nothing touches a player's Horizon."""
        home = self.folder.with_name(self.folder.name + '-home')
        names = ('HORIZON_HOME', 'HORIZON_LAUNCHER_HOME', 'XDG_DATA_HOME', 'XDG_CONFIG_HOME')
        env = {k: v for k, v in os.environ.items() if not k.startswith('HORIZON_')}
        for name in names:
            (home / name.lower()).mkdir(parents=True, exist_ok=True)
            env[name] = str(home / name.lower())
        if 'mistake' in self.setup:  # which of the mistakes in this game is there, see switches.py
            env[switches.NAME] = str(self.setup['mistake'])
        return env

    def horizon(self, *args):
        done = subprocess.run([str(self.setup['program']), '--dir', str(self.folder), *args],
                              capture_output=True, text=True, env=self.environment())
        if done.returncode:
            raise ServerError(f'horizon-server {args[0]} failed:\n{done.stdout}{done.stderr}')
        return done.stdout

    def ask_to_stop(self, until):
        # horizon-server stays up after its game stops, until it is interrupted. Interrupted while the game still stops, it takes
        # a crash for a good end. So first the game ends, and after a crash horizon-server ends by itself with an error.
        while time.time() < until and self.process.pid in children():
            time.sleep(0.05)
        try:
            self.process.wait(0.5 if until else 0)
        except subprocess.TimeoutExpired:
            self.process.send_signal(signal.SIGINT)

    def launch(self):
        self.spawn([self.setup['program'], '--dir', self.folder, 'run'], self.environment())
        self.connect()
