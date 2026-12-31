"""Verify the rendered multiplayer HUD at the same paused ticks as its BRP state."""
from functools import lru_cache
import math
from pathlib import Path
import re
import time
from xml.etree import ElementTree

from combat import command, kit, pose, single_shot
from menu import Menu
from modes import Match


ROOT = Path(__file__).resolve().parents[2]
DIGITS = ROOT / "gameplay/multiplayer/ui/digits.svg"
FACE = ROOT / "src/input/fonts/Rajdhani-SemiBold.ttf"
# The four counters are anchored to their 1280x720 HUD plates.
COUNTERS = {
    "magazine": (1113, 613, 47, 1, 3),
    "reserve": (1135, 626, 33, 0, 4),
    "ours": (217, 613, 40, 0.5, 4),
    "rival": (214, 656, 29, 0.5, 5),
}
GRID = [(x, y) for y in range(4, 37, 2) for x in range(4, 25, 2)]
TEXT = {
    "clock": (46, 587, 72, 23, 21),
    "health": (70, 661, 102, 23, 18),
    "reload": (1023, 589, 194, 22, 18),
    "weapon": (1023, 589, 194, 22, 18),
    "menu_title": (86, 68, 570, 56, 46),
}


def _edges(path):
    """Read the straight segments of a single numeral, including any holes."""
    tokens = iter(re.findall(r"[A-Za-z]|-?(?:\d*\.)?\d+", path))
    x = y = 0.
    for op in tokens:
        old = (x, y)
        if op in ("M", "L"):
            x, y = float(next(tokens)), float(next(tokens))
            if op == "M":
                start = x, y
                continue
        elif op == "H":
            x = float(next(tokens))
        elif op == "V":
            y = float(next(tokens))
        elif op == "Z":
            x, y = start
        else:
            raise ValueError(f"Unsupported numeral path instruction {op}")
        yield old[0], old[1], x, y


@lru_cache(maxsize=1)
def _templates():
    # Compare occupancy at interior points of the supplied strip. The SVG's
    # even-odd fill rule leaves holes in 0, 6, 8 and 9.
    group = ElementTree.parse(DIGITS).find(".//{*}g[@id='figures']")
    dx, dy, angle = map(float, re.findall(r"-?\d+(?:\.\d+)?", group.attrib["transform"]))
    slope = math.tan(math.radians(angle))
    result = []
    for path in group.findall("{*}path"):
        edges = list(_edges(path.attrib["d"]))
        bits = 0
        for bit, (u, v) in enumerate(GRID):
            y = v - dy
            x = u - dx - slope * y
            crossings = sum((b > y) != (d > y) and x < a + (c-a) * (y-b) / (d-b)
                            for a, b, c, d in edges)
            bits |= (crossings % 2) << bit
        result.append(bits)
    if len(result) != 10:
        raise ValueError("Expected ten numeral cells in the multiplayer HUD strip")
    return result


def _ink(rgb):
    r, g, b = rgb[:3]
    if min(r, g, b) > 130 and max(r, g, b) - min(r, g, b) < 75:
        return "white"
    if g > 100 and b > 135 and r < 85:
        return "cyan"
    if r > 125 and g < 80 and b < 75:
        return "red"
    if r > 150 and 28 < g < 160 and b < 65:
        return "orange"


def _overlap(a, b):
    return 2 * (a & b).bit_count() / max(1, a.bit_count() + b.bit_count())


@lru_cache(maxsize=12)
def _font(size):
    from PIL import ImageFont
    return ImageFont.truetype(str(FACE), size)


@lru_cache(maxsize=8192)
def _text_mask(value, size, stride):
    mask = _font(size).getmask(value, mode="L")
    width, height = mask.size
    bits = 0
    for y in reversed(range(height)):
        row = sum((mask[y * width + x] >= 112) << x for x in range(width))
        bits = (bits << stride) | row
    return bits, width, height


def _clock(seconds):
    return f"{seconds // 60}:{seconds % 60:02}"


class Frame:
    def __init__(self, image):
        width, height = image.size
        self.scale = min(width / 1280, height / 720)
        self.left = (width - 1280 * self.scale) / 2
        self.top = (height - 720 * self.scale) / 2
        self.pixels = image.load()

    def position(self, x, y):
        return int(self.left + x * self.scale), int(self.top + y * self.scale)

    def _digit(self, x, y, height):
        strokes = {"white":0, "cyan":0, "red":0}
        for bit, (u, v) in enumerate(GRID):
            pos = self.position(x + u * height / 40, y + v * height / 40)
            color = _ink(self.pixels[pos])
            if color in strokes:
                strokes[color] |= 1 << bit
        color = max(strokes, key=lambda c: strokes[c].bit_count())
        scores = sorted(((_overlap(strokes[color], mask), i) for i, mask in enumerate(_templates())),
                        reverse=True)
        return scores[0][1], color, scores[0][0], scores[0][0] - scores[1][0]

    def counter(self, field):
        anchor, top, height, align, maximum = COUNTERS[field]
        # Search all plausible visible lengths, independently of the BRP
        # count. A stale leading digit must not pass as the shorter suffix.
        for count in range(maximum, 0, -1):
            start = anchor - (0.52 * count * align + 0.09) * height
            # Child layout rounds to device pixels. Use the strongest fit within
            # one physical pixel instead of assuming fractional glyph origins.
            digits = [max((self._digit(start + i * height * 0.52 + dx / self.scale,
                                       top + dy / self.scale, height)
                           for dy in (-1, 0, 1) for dx in (-1, 0, 1)), key=lambda d: d[2])
                      for i in range(count)]
            if min(d[2] for d in digits) >= 0.80 and len({d[1] for d in digits}) == 1:
                return dict(value="".join(str(d[0]) for d in digits), color=digits[0][1],
                            score=round(min(d[2] for d in digits), 3),
                            margin=round(min(d[3] for d in digits), 3))
        return dict(value=None)

    def clock(self):
        # The timer is proportional text. Segment by empty columns before
        # matching the digits so fractional character advances can't accumulate.
        left, top = self.position(52, 589.5)
        right, bottom = self.position(112, 606)
        runs = []
        for x in range(left, right):
            ys = [y for y in range(top, bottom) if _ink(self.pixels[x, y]) == "white"]
            if not ys:
                continue
            if not runs or runs[-1][-1][0] + 1 != x:
                runs.append([])
            runs[-1].append((x, ys))
        size = round(TEXT["clock"][-1] * self.scale)
        stride = 2 * size
        result = []
        for run in runs:
            ymin = min(min(ys) for _, ys in run)
            ymax = max(max(ys) for _, ys in run)
            if ymax - ymin < size * 0.38:
                continue
            actual = sum(1 << ((y - ymin + 3) * stride + x - run[0][0] + 5)
                         for x, ys in run for y in ys)
            scores = []
            for char in "0123456789:":
                mask, width, _ = _text_mask(char, size, stride)
                start = 5 + (len(run) - width) // 2
                best = max(_overlap(actual, mask << (dy * stride + start + dx))
                           for dx in (-1, 0, 1) for dy in (2, 3, 4))
                scores.append((best, char))
            scores.sort(reverse=True)
            result.append((scores[0][1], scores[0][0], scores[0][0] - scores[1][0]))
        text = "".join(c[0] for c in result)
        score = min((c[1] for c in result), default=0)
        valid = re.fullmatch(r"[0-9]+:[0-5][0-9]", text) and score >= 0.65
        return dict(value=text if valid else None, score=round(score, 3),
                    margin=round(min((c[2] for c in result), default=0), 3))

    def text(self, field, choices, *, bounds=None):
        x, y, w, h, size = bounds or TEXT[field]
        left, top = self.position(x, y)
        right, bottom = self.position(x + w, y + h)
        width, height = right - left, bottom - top
        stride = width + 16
        actual = 0
        for i in range(left + 2, right):
            for j in range(top + 3, bottom - 1):
                rgb = self.pixels[i, j][:3]
                if field == "health":
                    visible = _ink(rgb) in ("red", "cyan")
                elif field == "reload":
                    visible = rgb[0] > 130 and 24 < rgb[1] < 150 and rgb[2] < 65
                elif field == "local_stat":
                    visible = max(rgb) < 95
                else:
                    visible = _ink(rgb) == "white"
                if visible:
                    actual |= 1 << ((j - top + 6) * stride + i - left + 6)
        if not actual:
            return dict(value=None, score=0)
        scores = []
        pixel_size = max(1, math.floor(size * self.scale + 0.5))
        for word in choices:
            best = 0.
            for font_size in (pixel_size, pixel_size - 1):
                mask, tw, th = _text_mask(word, font_size, stride)
                if field in ("reload", "weapon"):
                    ox = 6 + width - tw
                elif field == "menu_title":
                    ox = 6
                else:
                    ox = 6 + (width - tw) // 2
                oy = 6 + (height - th) // 2
                for dy in range(-5, 2):
                    shift = ox + (oy + dy) * stride
                    for dx in range(-2, 3):
                        best = max(best, _overlap(actual, mask << (shift + dx)))
            scores.append((best, word))
        scores.sort(reverse=True)
        best, text = scores[0]
        return dict(value=text if best >= 0.65 else None, score=round(best, 3),
                    margin=round(best - scores[1][0], 3) if len(scores) > 1 else None)


def _expected(state):
    player, = [p for p in state["players"] if p["local"]]
    if state["menu"]["page"] != "Playing":
        return {name:None for name in COUNTERS}
    rules = state["rules"]
    scores = rules["scores"][:rules["settings"]["team_count"]]
    ours = scores.pop(player["team"])
    rival = max(scores)
    alive = player["health"] > 0
    expected = dict(ours=str(ours), rival=str(rival), clock=_clock(math.ceil(rules["remaining"])),
                    health=f"{player['health']} HP" if alive else "SPECTATING",
                    magazine=None, reserve=None)
    if alive:
        expected["magazine"] = str(player["magazine"] + (player.get("left_magazine") or 0))
        expected["reserve"] = str(player["reserve"])
        if "Reloading" in player["action"]:
            expected["reload"] = "RELOADING"
    return expected


def inspect_frame(path, state):
    """Read the framebuffer before comparing any glyphs with the server state."""
    from PIL import Image
    with Image.open(path) as image:
        frame = Frame(image)
        observed = {name:frame.counter(name) for name in COUNTERS}
        observed["clock"] = frame.clock()
        observed["health"] = frame.text("health", [f"{n} HP" for n in range(1, 101)] + ["SPECTATING"])
        observed["reload"] = frame.text("reload", ["RELOADING"])
    expected = _expected(state)
    errors = [f"{name} expected {value!r}, read {observed[name]['value']!r}"
              for name, value in expected.items() if observed[name]["value"] != value]
    if expected["ours"] is not None:
        ours, rival = int(expected["ours"]), int(expected["rival"])
        colors = dict(ours="cyan" if ours > rival else "red" if ours < rival else "white",
                      rival="white", magazine="red" if expected["magazine"] == "0" else "white",
                      reserve="white")
        for name, color in colors.items():
            if observed[name]["value"] is not None and observed[name]["color"] != color:
                errors.append(f"{name} expected {color} tint, read {observed[name]['color']}")
        if "reload" not in expected and observed["reload"]["value"]:
            errors.append("Stale RELOADING label")
    return dict(expected=expected, observed=observed, errors=errors)


def _capture(match, evidence, label):
    game = match.game
    before = game.state()
    if not before["paused"]:
        raise AssertionError("HUD comparison requires a paused simulation")
    # Updates use a real-time 50 ms cadence even while FixedUpdate is paused.
    # Include multiple extracted and presented frames before the readback.
    deadline = time.monotonic() + 0.15
    state = game.wait(lambda s: s["frame"] >= before["frame"] + 4 and time.monotonic() >= deadline)
    game.save(label, state)
    path = game.screenshot(label)
    after = game.state()
    if not state["paused"] or not after["paused"] or before["tick"] != state["tick"] or state["tick"] != after["tick"]:
        raise AssertionError(f"Simulation advanced during {label} HUD readback")
    match.state = after
    result = inspect_frame(path, state)
    result.update(label=label, tick=state["tick"], frames=[state["frame"], after["frame"]],
                  image=path.name, state=label + ".json")
    evidence["checks"].append(result)
    game.save("hud", evidence)


def validate(game):
    """Paused, graphical Nuketown TDM. Use real combat and the match menu's own commands."""
    match = Match(game, "tdm")
    a, b = match.a, match.b
    assert match.player(a)["local"] and match.state["map"] == "mp_nuketown_2020"
    assert not match.rules["settings"]["hardcore"] and match.rules["settings"]["time_limit"]
    evidence = dict(assisted=["BRP player placement", "fixed steps", "scripted controls", "class selection"],
                    unverified=["physical keyboard and controller routing", "solo HUD"], checks=[])

    def capture(label):
        _capture(match, evidence, label)

    pose(match, a)
    initial = command(match, a, 1.)
    assert initial["weapon"] == "mp7_mp" and initial["action"] == "Ready"
    capture("full")
    shot = command(match, a, 1 / match.hz, pitch=0.65, fire=True)
    assert shot["magazine"] == initial["magazine"] - 1
    command(match, a, 0.25)
    capture("fired")
    start = command(match, a, 0.1, reload=True)
    assert "Reloading" in start["action"] and start["magazine"] == shot["magazine"]
    capture("reloading")
    full = command(match, a, 3.)
    assert full["magazine"] == initial["magazine"] and full["reserve"] == initial["reserve"] - 1
    capture("refilled")

    # Never advance more ticks than rounds remaining. This samples the actual
    # empty magazine before an automatic reload can refill it.
    game.control(a, pitch=0.65, fire=True)
    deadline = match.ticks + 8 * match.hz
    while match.player(a)["magazine"] and match.ticks < deadline and not match.finished:
        match.step(match.player(a)["magazine"] / match.hz)
    game.control(a)
    assert match.player(a)["magazine"] == 0
    capture("empty")
    command(match, a, 0.2, reload=True)
    restored = command(match, a, 3.5)
    assert restored["magazine"] == full["magazine"] and restored["reserve"] == full["reserve"] - full["magazine"]
    capture("empty-reloaded")

    game.select_class(b, kit())
    match.duel(a, b, "fire")
    assert match.rules["scores"][match.team] == 1
    capture("kill")
    match.respawn(b)
    match.park()
    pose(match, b)
    pose(match, a, [8., -0.60, 1.5])
    single_shot(match, b, a)
    command(match, b, 0.3)
    assert 0 < match.player(a)["health"] < initial["health"]
    capture("wounded")
    match.duel(b, a)
    assert match.player(a)["health"] == 0 and match.rules["scores"][match.player(b)["team"]] == 1
    capture("spectating")
    match.respawn(a)
    match.park()
    assert match.player(a)["health"] == initial["health"]
    capture("respawned")

    menu = Menu(game, "Playing")
    frozen = match.state["tick"]
    rounds = match.player(a)["magazine"]
    menu.send("back")
    assert menu.ui["page"] == "Match Menu"
    capture("menu-open")
    menu.choose("Resume")
    assert menu.ui["page"] == "Playing"
    capture("menu-resumed")
    assert match.state["tick"] == frozen and match.player(a)["magazine"] == rounds
    game.pause(False)
    game.wait(lambda s: s["tick"] >= frozen + match.hz + 3)
    game.pause(True)
    capture("clock-resumed")
    assert match.player(a)["magazine"] == rounds
    errors = [f"{sample['label']} {error}" for sample in evidence["checks"] for error in sample["errors"]]
    if errors:
        raise AssertionError("HUD framebuffer mismatches: " + ", ".join(errors))
    return dict(checks=len(evidence["checks"]), report=str(game.directory / "hud.json"),
                unverified=evidence["unverified"])
