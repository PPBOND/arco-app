"""Takes the logos of the agents from Lobe Icons and from the registry of the Agent Client Protocol.

    python3 logos.py <@lobehub/icons-static-svg package folder> <agentclientprotocol/registry folder>

Makepad fills a path wherever its winding number is not zero, and draws it in one color. The logos
are drawn for the even-odd rule, some of them in several parts, so each becomes one path whose
holes run against the outline around them. `src/kit/agent_mark.rs` has the colors. As in
`import.py`, a path starts with a point in both corners of its square and so keeps its place on it.

Needs fontTools (pip install fonttools==4.60.1).
"""

import re
import sys
from pathlib import Path

from fontTools.pens.recordingPen import RecordingPen
from fontTools.svgLib.path import parse_path

HERE = Path(__file__).resolve().parent
SQUARE = 24.0

# Arco's id of an agent: the file, and how much of the square the longer side of the logo takes. A
# solid block looks larger than a star of the same size, so it takes less.
LOBE = {
    "amp": ("amp", 21.5), "antigravity": ("antigravity", 22), "claude": ("claude", 23), "cline": ("cline", 21.5),
    "codebuddy": ("codebuddy", 22), "codex": ("openai", 23), "copilot": ("githubcopilot", 23), "cursor": ("cursor", 22),
    "deepseek": ("deepseek", 23), "devin": ("devin", 22), "gemini": ("gemini", 22), "goose": ("goose", 22.5),
    "grok": ("grok", 22), "kilo": ("kilocode", 19.5), "kimi": ("kimi", 20), "kiro": ("kiro", 21.5),
    "opencode": ("opencode", 20), "pi": ("pi", 18.5), "qwen-code": ("qwen", 22), "vibe": ("mistral", 22),
}
REGISTRY = {"auggie": ("auggie", 21), "droid": ("factory-droid", 23)}


def outlines(text):
    """The parts of an icon on a square of 1: each its outlines, a start and lines and curves."""
    assert not re.search(r"<(mask|clipPath|g|use|circle|rect|polygon|ellipse|linearGradient)\b|transform=|stroke=", text)
    left, top, width, height = map(float, re.search(r'viewBox="([^"]+)"', text)[1].split())
    assert (left, top) == (0, 0) and width == height, "not a square"
    parts = []
    for path in re.findall(r'<path[^>]* d="([^"]+)"', text):
        pen = RecordingPen()
        parse_path(path, pen)
        at, found = None, []
        for step, points in pen.value:
            points = [(x / width, y / width) for x, y in points]
            if step == "moveTo":
                found.append((points[0], []))
            elif step == "lineTo":
                found[-1][1].append((points[0],))
            elif step == "curveTo":
                assert len(points) == 3
                found[-1][1].append(tuple(points))
            elif step == "qCurveTo":
                assert len(points) == 2
                control, end = points
                blend = lambda a, b: (a[0] + (b[0] - a[0]) * 2 / 3, a[1] + (b[1] - a[1]) * 2 / 3)
                found[-1][1].append((blend(at, control), blend(end, control), end))
            else:
                assert step in ("closePath", "endPath"), step
            at = points[-1] if points else at
        parts.append([outline for outline in found if outline[1]])
    return parts


def polygon(outline):
    start, steps = outline
    points = [start]
    for step in steps:
        if len(step) == 1:
            points.append(step[0])
            continue
        (x0, y0), ((x1, y1), (x2, y2), (x3, y3)) = points[-1], step
        for part in range(1, 17):
            t = part / 16
            a, b, c, d = (1 - t) ** 3, 3 * t * (1 - t) ** 2, 3 * t * t * (1 - t), t**3
            points.append((a * x0 + b * x1 + c * x2 + d * x3, a * y0 + b * y1 + c * y2 + d * y3))
    return points


def crossings(points, y):
    """Where the polygon crosses the line at `y`, each with the way it goes there."""
    for (x0, y0), (x1, y1) in zip(points, points[1:] + points[:1]):
        if (y0 <= y) != (y1 <= y):
            yield x0 + (y - y0) * (x1 - x0) / (y1 - y0), 1 if y1 > y0 else -1


def area(points):
    return sum(x0 * y1 - x1 * y0 for (x0, y0), (x1, y1) in zip(points, points[1:] + points[:1])) / 2


def turned(outline):
    start, steps = outline
    ends = [start] + [step[-1] for step in steps]
    return ends[-1], [(*reversed(step[:-1]), ends[index]) for index, step in reversed(list(enumerate(steps)))]


def one_way(shapes):
    """The outlines of a part with every hole against the outline around it."""
    polygons = [polygon(shape) for shape in shapes]
    result = []
    for index, (shape, points) in enumerate(zip(shapes, polygons)):
        # A point close behind the outline's left side, so that it is not in one of its holes.
        ys = sorted(y for _, y in points)
        y = (ys[0] + ys[-1]) / 2 + (ys[-1] - ys[0]) * 0.0137
        xs = sorted(x for x, _ in crossings(points, y))
        x = xs[0] + min(1e-4, (xs[1] - xs[0]) / 2)
        around = sum(sum(1 for cross, _ in crossings(other, y) if cross < x) % 2
                     for place, other in enumerate(polygons) if place != index)
        wanted = 1 if around % 2 == 0 else -1
        result.append(shape if (area(points) > 0) == (wanted > 0) else turned(shape))
    return result


def compare(parts, shapes):
    """Each part by the even-odd rule, and all outlines together by the non-zero rule, have to fill
    the same: checked along 211 lines across the icon."""
    parts, shapes = [[polygon(one) for one in part] for part in parts], [polygon(one) for one in shapes]
    for line in range(211):
        y = (line + 0.5) / 211 + 1e-5
        marks = [(x, part, 0) for part, ones in enumerate(parts) for one in ones for x, _ in crossings(one, y)]
        marks += [(x, None, way) for one in shapes for x, way in crossings(one, y)]
        odd, winding, last = set(), 0, None
        for x, part, way in sorted(marks, key=lambda mark: mark[0]):
            if last is not None and x - last > 1e-6:
                assert bool(odd) == (winding != 0), f"filled differently at {last:.3f}, {y:.3f}"
            winding, last = winding + way, x
            if part is not None:
                odd ^= {part}


def on_square(start, step):
    """A curve in pieces whose control points stay on the square: Makepad measures an icon by them."""
    if len(step) == 1 or all(0 <= value <= SQUARE for point in step for value in point):
        return [step]
    middle = lambda a, b: ((a[0] + b[0]) / 2, (a[1] + b[1]) / 2)
    one, two, end = step
    a, b, c = middle(start, one), middle(one, two), middle(two, end)
    d, e = middle(a, b), middle(b, c)
    half = middle(d, e)
    return on_square(start, (a, d, half)) + on_square(half, (e, c, end))


def write(name, text, size):
    source = outlines(text)
    shapes = [outline for part in source for outline in one_way(part)]
    compare(source, shapes)
    points = [point for shape in shapes for point in polygon(shape)]
    (left, right), (top, bottom) = ((min(values), max(values)) for values in zip(*points))
    scale = size / max(right - left, bottom - top)
    center = ((left + right) / 2, (top + bottom) / 2)
    place = lambda point: tuple(SQUARE / 2 + (value - middle) * scale for value, middle in zip(point, center))
    number = lambda value: f"{value:.3f}".rstrip("0").rstrip(".")
    numbers = lambda points: " ".join(number(value) for point in points for value in point)
    path = []
    for start, steps in shapes:
        at = place(start)
        path.append(f"M {numbers([at])}")
        for step in steps:
            for piece in on_square(at, tuple(map(place, step))):
                path.append(("L " if len(piece) == 1 else "C ") + numbers(piece))
                at = piece[-1]
        path.append("Z")
    body = " ".join(path)
    (HERE / f"logo-{name}.svg").write_text(
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M 0 0 M 24 24 {body}"/></svg>\n',
        encoding="utf8", newline="\n")
    return len(body)


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    lobe, registry = map(Path, sys.argv[1:])
    files = {name: (lobe / "icons" / f"{file}.svg", size) for name, (file, size) in LOBE.items()}
    files |= {name: (registry / file / "icon.svg", size) for name, (file, size) in REGISTRY.items()}
    for name, (file, size) in sorted(files.items()):
        print(f"{name:12} {write(name, file.read_text(encoding='utf8'), size):6} bytes")


if __name__ == "__main__":
    main()
