"""Verify the local pawn's movement voices between paused BRP checkpoints."""

import math
import re


ALIASES = {
    "step": r"fly_step_(?:walk|run|sprint)_plr_[a-z]+",
    "jump": r"fly_step_(?:walk|run)_plr_[a-z]+",
    "land": r"fly_land_plr_[a-z]+",
    "mantle": r"fly_gear_mantle_plr",
    "dive_launch": r"fly_dtp_launch_plr",
    "dive_land": r"fly_dtp_land_plr_(?:concrete|default|dirt|grass|gravel|metal|mud|wood)",
}


def _recent(state):
    audio = (state.get("arsenal") or {}).get("movement_audio")
    assert audio is not None, "Rebuild with dev-tools movement_audio telemetry"
    assert audio["available"], ("Movement sound bank unavailable. Use --asset-root with the exported "
                                "audio.json and sound/ files containing fly_step_run_plr_default.")
    return audio["recent"]


class MovementAudio:
    def __init__(self, game, slot, name):
        assert not game.env.get("ORIGINS_MP_BACKGROUND") and not {"--dedicated", "--headless"}.intersection(
            game.args), "Movement audio checks need a visible graphical match"
        self.game, self.slot, self.name = game, slot, name
        recent = _recent(game.state())
        self.after = recent[-1]["seq"] if recent else 0
        self.evidence = {"after": self.after, "events": []}

    def expect(self, kind=None, *, optional_land=False):
        """Wait for audio decoding and sink attachment without advancing the match."""
        label = f"{self.name} player {self.slot} after seq {self.after} expected {kind or 'no action'}"
        local = []

        def ready(state):
            assert state["paused"], label
            recent = _recent(state)
            assert (recent[-1]["seq"] if recent else 0) >= self.after, f"{label}, movement trace reset"
            fresh = [e for e in recent if e["seq"] > self.after]
            for seq, event in enumerate(fresh, self.after + 1):
                assert event["seq"] == seq, f"{label}, movement trace lost or repeated events: {fresh}"
            local[:] = [e for e in fresh if e["id"] == self.slot and e["local"] is True]
            actions = [e["kind"] for e in local if e["kind"] != "step"]
            if kind == "step":
                assert not actions, (label, local)
                if not local:
                    return False
                assert all(e["alias"].startswith("fly_step_sprint_plr_") for e in local), (label, local)
            elif kind:
                if not actions:
                    return False
                assert actions == [kind], (label, local)
            else:
                assert not actions or (optional_land and actions == ["land"]), (label, local)
            for event in local:
                assert re.fullmatch(ALIASES[event["kind"]], event["alias"]), (label, event)
                gain = event["gain"]
                assert type(gain) in (int, float) and math.isfinite(gain) and gain > 0., (label, event)
            return all(e["started"] is True for e in local)

        try:
            state = self.game.wait(ready, timeout=8.)
        except TimeoutError as error:
            raise AssertionError(f"{label}. Check the exported movement bank, effects volume "
                                 f"and playback device. Local events: {local}") from error
        self.evidence["events"].extend(local)
        recent = _recent(state)
        if recent:
            self.after = recent[-1]["seq"]
