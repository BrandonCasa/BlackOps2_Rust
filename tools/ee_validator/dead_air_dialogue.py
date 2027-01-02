"""Check audible player dialogue using the live native mixer, at normal speed."""
import json
import math

from dead_air_armory import power_on
from dead_air_survival import _craft
from range_tests import _require

CAST = ("mara", "ellis", "kit", "june")


def _verify(peaks, actor, cues):
    for cue in cues:
        alias = f"vox_{actor}_{cue}"
        peak = peaks.get(alias, 0.)
        _require(math.isfinite(peak) and peak > 1e-5, f"No rendered audio for {alias}: {peaks}")
    other = [name for name in peaks if name.startswith("vox_")
             and not name.startswith(f"vox_{actor}_")]
    _require(not other, f"Wrong character playing for {actor}: {other}")


def validate(client):
    state = client.state()
    _require(state["map"] == "deadair" and state["speed"] == 1, "Use Dead Air at 1x")
    slot = state["cast"]["slot"]
    _require(isinstance(slot, int) and 0 <= slot < len(CAST), f"Invalid cast slot {slot}")
    actor = CAST[slot]
    report = dict(session=client.session, character=state["cast"]["character"], slot=slot,
                  assisted=["god mode", "teleports", "frozen round and enemies"], events=[])
    client.send(dict(op="assist", god=True, points=0, ammo=False, doors=False))

    def wait_for(cue):
        alias = f"vox_{actor}_{cue}"
        snapshot = client.wait(
            lambda s: s["soundtrack"]["peaks"].get(alias, 0.) > 1e-5, seconds=15)
        _verify(snapshot["soundtrack"]["peaks"], actor, [cue])
        report["events"].append(dict(cue=cue, mixer=snapshot["soundtrack"]))

    try:
        wait_for("board")
        report["power"] = power_on(client)
        wait_for("power")
        report["workshop"] = _craft(client, "shaker")
        wait_for("workshop")
        peaks = client.state()["soundtrack"]["peaks"]
        _verify(peaks, actor, ("board", "power", "workshop"))
        for name in ("station_dial", "station_lock"):
            _require(peaks.get(name, 0.) > 1e-5, f"Silent relay cue {name}")
        report["peaks"] = peaks
    finally:
        last = client.state()
        report["last"] = last["soundtrack"]
        if "power" in report or report["events"]:
            client.send(dict(op="range", targets=[], close=True), label="Close sound check")
        (client.report / "dead-air-dialogue.json").write_text(json.dumps(report, indent=2), encoding="utf8")
    return report
