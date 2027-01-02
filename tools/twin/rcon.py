"""A small client for Minecraft's remote console, which the Java and Horizon servers both speak, and for Horizon's own control
line, which takes hundreds of questions at once."""
import json
import socket
import struct
import threading


class RconError(RuntimeError):
    pass


class Rcon:
    LOGIN, COMMAND, END = 3, 2, 200

    def __init__(self, port, password, timeout=60):
        self.socket = socket.create_connection(('127.0.0.1', port), timeout)
        self.socket.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.next, self.one_at_a_time = 1, threading.Lock()
        self._send(1, self.LOGIN, password)
        if self._receive()[0] != 1:
            raise RconError('the server refused the remote console password')

    def _send(self, number, kind, text):
        body = struct.pack('<ii', number, kind) + text.encode() + b'\0\0'
        self.socket.sendall(struct.pack('<i', len(body)) + body)

    def _read(self, count):
        data = b''
        while len(data) < count:
            part = self.socket.recv(count - len(data))
            if not part:
                raise RconError('the server closed the remote console')
            data += part
        return data

    def _receive(self):
        size = struct.unpack('<i', self._read(4))[0]
        data = self._read(size)
        number, kind = struct.unpack('<ii', data[:8])
        return number, kind, data[8:-2]

    def run(self, command):
        """The command's whole answer. Long answers come in pieces, so a second packet that the
        server can only answer afterwards marks the end."""
        with self.one_at_a_time:
            return self._run(command)

    def _run(self, command):
        self.next += 2
        number, end = self.next, self.next + 1
        self._send(number, self.COMMAND, command)
        first = self._receive()
        if first[0] != number:
            raise RconError(f'answer {first[0]} to command {number}')
        self._send(end, self.END, '')
        parts = [first[2]]
        while True:
            answer = self._receive()
            if answer[0] == end:
                return b''.join(parts).decode('utf-8', 'replace')
            parts.append(answer[2])

    def close(self):
        self.socket.close()


class Lines:
    """Many lines to the game behind a Horizon server, the same way in that its own remote console uses. Each line gets one answer a
    tick, so many questions go on a line each, and all are answered in a moment."""
    MOST = 200  # it hardly gets faster after that
    TRIES = 40

    def __init__(self, port, token):
        self.where, self.token, self.open = port, token, []
        self.single, self.one_at_a_time = None, threading.Lock()

    def _line(self):
        line = socket.create_connection(('127.0.0.1', self.where), 60)
        line.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        stream = line.makefile('rwb')
        line.close()  # the stream keeps it open
        stream.write(f'auth {self.token}\n'.encode())
        stream.flush()
        if not self._answer(stream).get('ok'):
            raise RconError('Horizon refused a control line')
        return stream

    @staticmethod
    def _answer(stream):
        said = stream.readline()
        if not said:
            raise RconError('Horizon closed a control line')
        return json.loads(said)

    def run(self, command):
        """One command after another, each on the same line, with its whole answer. The remote console does the very same with a command, but each
        answer of it waits 40 ms for nothing: Horizon sends it in two small pieces, and the second one only when somebody said that the first arrived."""
        if '\n' in command:
            raise RconError(f'a line break in {command!r}')
        with self.one_at_a_time:
            self.single = self.single or self._line()
            self.single.write(f'rcon {command.removeprefix("/")}\n'.encode())
            self.single.flush()
            said = self._answer(self.single)
        return ''.join(said['output']) if 'output' in said else str(said.get('error', said))

    def ask(self, commands):
        """{command: its whole answer}. Which one the game does first isn't sure, so they may only ask, and change nothing."""
        while len(self.open) < min(self.MOST, len(commands)):  # one after another: only a few may be logging in at once
            self.open.append(self._line())
        out, left, tries = {}, list(dict.fromkeys(commands)), 0
        while left:
            now, left = left[:len(self.open)], left[len(self.open):]
            for stream, command in zip(self.open, now):
                if '\n' in command:
                    raise RconError(f'a line break in {command!r}')
                stream.write(f'rcon {command.removeprefix("/")}\n'.encode())
                stream.flush()
            for stream, command in zip(self.open, now):
                said = self._answer(stream)
                if 'output' in said:
                    out[command] = ''.join(said['output'])
                    continue
                tries += 1
                if tries > self.TRIES:
                    raise RconError(f'Horizon gave no answer to {command!r}: {said}')
                left.append(command)
        return out

    def close(self):
        for stream in [*self.open, *([self.single] if self.single else [])]:
            try:
                stream.close()
            except OSError:
                pass
        self.open, self.single = [], None
