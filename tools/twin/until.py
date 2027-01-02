"""Waits until something is done, and never for a fixed time: that is too short on a busy computer, and then a healthy mod looks wrong, or too
long on a quick one. test_until.py counts the fixed waits there still are, so a new check can't bring one more."""
import time

LOOK = 0.02  # seconds between two looks, at first. They get longer, so that a long wait doesn't ask thousands of times


class NotDone(RuntimeError):
    """It took longer than the longest time."""


def until(done, what, longest=30, look=LOOK):
    """What `done()` says as soon as that is something. `what` is being waited for, in words, for who reads that it never came."""
    end = time.monotonic() + longest
    while not (said := done()):
        if time.monotonic() > end:
            raise NotDone(f'{what}: not within {longest} seconds')
        time.sleep(look)
        look = min(look * 1.2, max(look, 0.5))
    return said


def at_rest(read, what, longest=30, look=0.2, times=2):
    """What `read()` says when it said the same so many times in a row."""
    said = []

    def same():
        said.append(read())
        return len(said) >= times and all(one == said[-1] for one in said[-times:])
    until(same, what, longest, look)
    return said[-1]
