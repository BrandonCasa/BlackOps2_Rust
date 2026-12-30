"""Play one linked Victis branch, retaining each map's own save and BRP evidence."""
import argparse
import datetime
import json
from pathlib import Path
import shutil
import subprocess
import sys

from client import GAMEPLAY_SPEEDS


REPO = Path(__file__).resolve().parents[2]
VISITS = (
    ("tranzit", "finale", "tranzit", [True, False, False], [False, False, False], 1),
    ("dierise", "finale", "dierise", [True, True, False], [False, True, False], 2),
    ("buried", "finale", "buried", [True, True, True], [False, True, True], 3),
    ("tranzit", "foundation", None, [True, True, True], [True, True, True], 3),
    ("buried", "foundation", None, [True, True, True], [False, False, False], 0),
)


def verify(visit, side, result, save):
    level, until, card, tables, swipes, count = visit
    if (result["status"] != "passed" or result.get("exit_code") != 0 or result.get("shutdown_error")
            or result["map"] != level or result["side"] != side or result["skipped"]
            or result["start_at"] != "foundation" or result["requested_milestone"] != until
            or result.get("pauses")):
        raise ValueError(f"{level} did not finish cleanly")
    stages = result["increments"]
    expected = ["foundation"] if until == "foundation" else ["foundation", "preparation", "upgrades", "finale"]
    if list(stages) != expected:
        raise ValueError(f"Unexpected {level} milestones {list(stages)}")
    previous = 0
    interactions = 0
    for name, step in stages.items():
        if (step["session"] != result["session"] or step["start_tick"] < previous
                or step["end_tick"] <= step["start_tick"] or not step["evidence"]
                or step["interactions"] < interactions):
            raise ValueError(f"Interrupted {level} session during {name}")
        previous = step["end_tick"]
        interactions = step["interactions"]
    if not interactions:
        raise ValueError(f"No accepted interactions in {level}")
    values = dict(card=card, tables=tables, swipes=swipes, towers=[side] * count + [None] * (3 - count))
    for name, value in values.items():
        if save[name] != value:
            raise ValueError(f"{level} saved {name}={save[name]}, expected {value}")
    if count == 0:
        end = stages["foundation"]["evidence"]["endgame"]
        if not end["linked"] or end["ending"]["activated"] != side or not end["ending"]["rewarded"]:
            raise ValueError(f"{side} final reward is missing")
    return dict(map=level, until=until, session=result["session"], ticks=previous,
                interactions=interactions, **values)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--side", choices=("maxis", "richtofen"), required=True)
    parser.add_argument("--exe", type=Path, default=REPO / "target/debug/origins.exe")
    parser.add_argument("--assets", type=Path, default=REPO / "target/assets")
    parser.add_argument("--port", type=int, default=15702)
    parser.add_argument("--speed", type=int, choices=GAMEPLAY_SPEEDS, default=5, metavar="1..50")
    display = parser.add_mutually_exclusive_group()
    display.add_argument("--windowed", action="store_true")
    display.add_argument("--background", action="store_true")
    parser.add_argument("--report", type=Path)
    parser.add_argument("--renderer", choices=("original", "balanced", "quality", "ultra"))
    args = parser.parse_args()
    stamp = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    root = (args.report or REPO / "reports/ee-validator" / f"{args.side}-{stamp}").resolve()
    root.mkdir(parents=True, exist_ok=False)
    results = dict(status="running", side=args.side, visits=[])
    previous = None
    for index, visit in enumerate(VISITS, 1):
        level, until = visit[:2]
        label = f"{index:02d}-{level}"
        report = root / label
        profile = root / f"{label}.json"
        command = [sys.executable, "-u", str(Path(__file__).with_name("run.py").resolve()),
                   "--map", level, "--side", args.side, "--until", until, "--quit",
                   "--port", str(args.port), "--speed", str(args.speed),
                   "--exe", str(args.exe.resolve()), "--assets", str(args.assets.resolve()),
                   "--report", str(report), "--profile", str(profile)]
        if args.windowed:
            command.append("--windowed")
        elif args.background:
            command.append("--background")
        if args.renderer:
            command.extend(["--renderer", args.renderer])
        try:
            if previous:
                # The next visit starts with the exact bytes written by the last game.
                shutil.copyfile(previous, profile)
            subprocess.run(command, cwd=REPO, check=True)
            summary = json.loads((report / "summary.json").read_bytes())
            outcome = verify(visit, args.side, summary, json.loads(profile.read_bytes()))
            results["visits"].append(outcome)
            previous = profile
            if index == len(VISITS):
                results["status"] = "passed"
        except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
            results.update(status="failed", visit=label, error=str(error))
            print(f"{label} failed. See {root / 'campaign.json'}. {error}", file=sys.stderr)
            return 1
        finally:
            (root / "campaign.json").write_text(json.dumps(results, indent=2), encoding="utf-8")
    print(f"Completed the {args.side} campaign. See {root / 'campaign.json'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
