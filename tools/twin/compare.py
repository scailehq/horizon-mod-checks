"""Compares what two games answered, tick by tick, and names the first difference."""
import math
from fnmatch import fnmatchcase

MISSING = '(nothing)'


def differences(left, right, path='', tolerance=0.0):
    """Every place two readings differ, as (path, left value, right value)."""
    if isinstance(left, dict) and isinstance(right, dict):
        if set(left) - {'said'} == set(right) - {'said'} == {'about', 'within'}:  # a number that is a bit different each time, in Java too. `said` is for people
            return [] if abs(left['about'] - right['about']) <= left['within'] else [(path, left['about'], right['about'])]
        out = []
        for key in sorted(set(left) | set(right), key=str):
            here = f'{path}.{key}' if path else str(key)
            if key not in left:
                out.append((here, MISSING, right[key]))
            elif key not in right:
                out.append((here, left[key], MISSING))
            else:
                out += differences(left[key], right[key], here, tolerance)
        return out
    if isinstance(left, list) and isinstance(right, list):
        out = []
        for i in range(max(len(left), len(right))):
            here = f'{path}[{i}]'
            if i >= len(left):
                out.append((here, MISSING, right[i]))
            elif i >= len(right):
                out.append((here, left[i], MISSING))
            else:
                out += differences(left[i], right[i], here, tolerance)
        return out
    if _same(left, right, tolerance):
        return []
    return [(path, left, right)]


def _same(left, right, tolerance):
    numbers = (int, float)
    if isinstance(left, numbers) and isinstance(right, numbers):
        if left == right or (left != left and right != right):
            return True
        return (isinstance(left, float) or isinstance(right, float)) and math.isclose(
            left, right, rel_tol=0.0, abs_tol=tolerance)
    return type(left) is type(right) and left == right


def matches(path, patterns):
    """Whether a path such as `item.a.Pos[1]` fits a pattern such as `item.*.Pos*`."""
    plain = path.replace('[', '/').replace(']', '')
    return any(fnmatchcase(plain, p.replace('[', '/').replace(']', '')) for p in patterns)


def compare(left, right, ignore=(), tolerance=0.0):
    """Compares two runs of one case.

    A run is a list of readings, one per tick. The answer holds the first tick that differs, its
    differences, every path that ever differed, and the differences left at the last tick."""
    result = {'ticks': max(len(left), len(right)), 'first': None, 'at_first': [], 'paths': [],
              'at_end': [], 'skipped': []}
    paths, skipped = {}, set()
    for tick in range(max(len(left), len(right))):
        a = left[tick] if tick < len(left) else MISSING
        b = right[tick] if tick < len(right) else MISSING
        found = []
        for item in differences(a, b, tolerance=tolerance):
            if matches(item[0], ignore):
                skipped.add(item[0])
            else:
                found.append(item)
                paths.setdefault(item[0], tick)
        if found and result['first'] is None:
            result['first'], result['at_first'] = tick, found
        result['at_end'] = found
    result['paths'] = sorted(paths.items(), key=lambda p: (p[1], p[0]))
    result['skipped'] = sorted(skipped)
    return result
