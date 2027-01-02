"""Runs a function in a program of its own, and gives back what it says.

One Python program never does more than one thing at a time. A world with fifty players keeps it busy all the time, so five worlds in one
program took five times as long, while the computer stood half idle. With a program for each world they really play side by side."""
import ctypes
import itertools
import multiprocessing
import os
import pickle
import random
import signal

import servers

SPAWNING = multiprocessing.get_context('fork')  # the function and what it uses needn't be packed up
PORTS = itertools.count(random.randrange(300))  # each program looks for free ports in a stretch of its own
DEATH = 1  # PR_SET_PDEATHSIG


def run(function, *args, **kwargs):
    """function(...) in a program of its own. What goes wrong there goes wrong here too."""
    here, there = SPAWNING.Pipe(duplex=False)
    first = 15000 + next(PORTS) % 300 * 40

    def child():
        ctypes.CDLL(None).prctl(DEATH, signal.SIGTERM)  # never goes on alone
        here.close()
        servers.RUNNING.clear()  # those are the others'
        servers.end_together()
        servers.PORTS = itertools.count(first)
        try:
            said = True, function(*args, **kwargs)
        except BaseException as error:  # noqa: BLE001 - told to whoever asked
            said = False, error
        try:
            packed = pickle.dumps(said)
            pickle.loads(packed)  # some errors can be packed up, but not unpacked
        except Exception:  # noqa: BLE001
            packed = pickle.dumps((False, RuntimeError(f'{type(said[1]).__name__}: {said[1]}')))
        there.send_bytes(packed)
        there.close()
        servers.kill_all()
        os._exit(0)
    process = SPAWNING.Process(target=child)
    process.start()
    there.close()
    servers.RUNNING.add(process)
    try:
        good, said = pickle.loads(here.recv_bytes())
    except EOFError:
        process.join()
        raise servers.ServerError(f'the program that played this world ended with {process.exitcode}') from None
    finally:
        here.close()
        process.join()
        servers.RUNNING.discard(process)
    if good:
        return said
    raise said
