"""Observe the MP music bus with temporary digital silence and with no library."""

from contextlib import contextmanager
import json
import math
from pathlib import Path
from tempfile import TemporaryDirectory
import wave

from audio_mix import MASTER, _set_percent
from menu import Menu
from modes import Match


MUSIC = "Music"
ALIASES = ("mus_load", "mus_spawn", "mus_underscore", "mus_suspense",
           "mus_time_running_out", "mus_victory")


@contextmanager
def silent_library():
    """A single two-second PCM buffer shared by all aliases, outside game assets."""
    with TemporaryDirectory(prefix="mp-silent-cues-") as temp:
        root = Path(temp).resolve()
        with wave.open(str(root / "silence.wav"), "wb") as source:
            source.setparams((1, 2, 8000, 0, "NONE", "not compressed"))
            source.writeframes(bytes(2 * 8000 * 2))
        (root / "cues.json").write_text(json.dumps(dict.fromkeys(ALIASES, "silence.wav")),
                                        encoding="utf-8")
        yield root


def _live(game, alias, gain):
    def ready(state):
        row = state["music"]
        return (row["selected"] == alias and row["playing"] and row["gain"] is not None
                and math.isclose(row["gain"], gain, abs_tol=.001) and not row["outgoing"])

    try:
        return game.wait(ready, timeout=12)["music"]
    except TimeoutError as error:
        raise AssertionError(f"No settled {alias} gain {gain}, latest {game.last.get('music')}") from error


def _controls(game, checks):
    menu = Menu(game, "Playing")
    menu.back("Match Menu")
    menu.choose("Options")
    menu.choose("Audio")
    original = {key: int(menu.value(key)[:-1]) for key in (MASTER, MUSIC)}
    try:
        _set_percent(menu, MASTER, 100)
        _set_percent(menu, MUSIC, 70)
        checks["bed"] = start = _live(game, "mus_underscore", .70)
        for label, amount, name in ((MASTER, 80, "master"), (MUSIC, 50, "music"),
                                    (MUSIC, 0, "mute"), (MUSIC, 70, "unmute")):
            _set_percent(menu, label, amount)
            level = math.prod(int(menu.value(k)[:-1]) / 100 for k in (MASTER, MUSIC))
            checks[name] = current = _live(game, "mus_underscore", level)
            assert current["started"] == start["started"], "Changing gain restarted the music"
    finally:
        for label, amount in original.items():
            _set_percent(menu, label, amount)
        menu.back("Options")
        menu.back("Match Menu")
        menu.choose("Resume")
    gain = math.prod(amount / 100 for amount in original.values())
    checks["restored"] = _live(game, "mus_underscore", gain)
    return gain


def _history(samples):
    """Require real started sinks. An alias request alone cannot establish playback."""
    assert any(not s["ready"] for s in samples), "BRP first observed an already-ready game"
    assert any(s["music"]["selected"] == "mus_load" and not s["ready"]
               and s["music"]["requested"] == "mus_load_mp_nuketown_2020"
               and s["music"]["playing"] for s in samples), "Loading sink not observed before ready"
    playing = [s["music"] for s in samples if s["music"]["playing"]]
    heard = []
    for row in playing:
        if not heard or row["selected"] != heard[-1]:
            heard.append(row["selected"])
    assert heard == list(ALIASES), f"Observed live cue order {heard}"
    fades = [s["music"]["outgoing"] for s in samples if s["music"]["outgoing"]]
    assert any(0 < gain < .699 for _, gain in fades), "No outgoing gain ramp observed"
    assert any(0 < row["gain"] < .699 for row in playing
               if row["selected"] != "mus_underscore"), "No incoming gain ramp observed"
    return {"observed": heard, "outgoing_fade_samples": len(fades)}


def _silent(samples):
    assert samples, "Missing music telemetry"
    for sample in samples:
        row = sample["music"]
        assert row["available"] == row["started"] == row["failures"] == 0, row
        assert not any((row["selected"], row["playing"], row["gain"], row["outgoing"])), row


def validate(game, enabled):
    """Visible paused Nuketown TDM, isolated profile and explicit library override."""
    path = Path(game.env["ORIGINS_MP_MUSIC_DIR"])
    assert game.env["LOCALAPPDATA"] == str(game.profile)
    assert path.is_dir() == enabled and not game.env.get("ORIGINS_MP_BACKGROUND")
    report = {"source": "synthetic PCM silence" if enabled else "missing library",
              "assists": ["fixed steps", "BRP duels and placement", "isolated app preferences"],
              "unverified": ["recorded game music", "audible output", "hardware volume"],
              "samples": game.music_samples, "checks": {}}
    checks = report["checks"]
    try:
        match = Match(game, "tdm")
        assert match.state["map"] == "mp_nuketown_2020" and match.player(match.a)["local"]
        assert match.rules["settings"]["score_limit"] == (10 if enabled else 1)
        assert match.state.get("music"), "Build lacks the music sink probe"
        if enabled:
            assert match.state["music"]["available"] == len(ALIASES)
            gain = _controls(game, checks)
            for _ in range(9):
                match.duel(match.a, match.b)
            assert match.rules["scores"][match.team] == 9 and match.rules["remaining"] > 30.
            checks["pressure"] = _live(game, "mus_suspense", gain)
            match.park()
            match.step(match.rules["remaining"] - 24.)
            assert 23.8 < match.rules["remaining"] < 24.2
            checks["countdown"] = _live(game, "mus_time_running_out", gain)
        match.duel(match.a, match.b)
        match.win(match.a)
        if enabled:
            checks["win"] = victory = _live(game, "mus_victory", gain)
            ended = game.wait(lambda s: s["music"]["selected"] is None
                              and not s["music"]["outgoing"], timeout=8)
            checks["finished"] = final = game.wait(lambda s: s["frame"] >= ended["frame"] + 12)["music"]
            assert final["started"] == victory["started"] == len(ALIASES) and not final["playing"]
            assert not final["selected"] and final["failures"] == 0
            checks.update(_history(game.music_samples))
        else:
            ended = game.wait(lambda s: (s["music"]["requested"] or "").startswith("mus_victory"))
            checks["finished"] = ended["music"]
            _silent(game.music_samples)
    finally:
        game.save("music", report)
    return {"source": report["source"], "checks": len(checks),
            "file": "music.json", "unverified": report["unverified"]}
