"""Silent fixture, sink history and isolated runner checks. No process or audio device."""
import json
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
import wave

import music
from runner import Game, main


class MusicTests(unittest.TestCase):
    def test_synthetic_fixture_contains_only_silence_and_is_removed(self):
        with music.silent_library() as path:
            self.assertEqual(json.loads((path / "cues.json").read_bytes()),
                             dict.fromkeys(music.LIBRARY, "silence.wav"))
            self.assertFalse((path / "missing").exists())
            with wave.open(str(path / "silence.wav"), "rb") as source:
                self.assertEqual(source.getnframes(), 16000)
                self.assertFalse(any(source.readframes(source.getnframes())))
        self.assertFalse(path.exists())

    def test_missing_library_requires_no_live_pending_or_failed_voices(self):
        row = dict(available=0, started=0, failures=0, selected=None, playing=False,
                   gain=None, outgoing=None)
        music._silent([{"music": row}])
        for key in row:
            with self.subTest(key=key), self.assertRaises(AssertionError):
                music._silent([{"music": dict(row, **{key: 1})}])
        with self.assertRaises(AssertionError):
            music._silent([])

    def test_history_needs_loading_and_started_sinks_in_order_and_live_fades(self):
        rows = [{"ready": i > 0, "music": dict(selected=alias, playing=True, gain=.32,
                                              requested="mus_load_mp_nuketown_2020" if not i else alias,
                                              outgoing=["mus_load", .18] if i == 1 else None)}
                for i, alias in enumerate(music.ALIASES)]
        self.assertEqual(music._history(rows)["observed"], list(music.ALIASES))
        rows[0]["ready"] = True
        with self.assertRaisesRegex(AssertionError, "already-ready"):
            music._history(rows)
        rows[0]["ready"] = False
        rows[0]["music"]["playing"] = False
        with self.assertRaisesRegex(AssertionError, "before ready"):
            music._history(rows)
        rows[0]["music"]["playing"] = True
        rows[1]["music"]["playing"] = False
        with self.assertRaisesRegex(AssertionError, "order"):
            music._history(rows)
        rows[1]["music"].update(playing=True, outgoing=None)
        with self.assertRaisesRegex(AssertionError, "outgoing"):
            music._history(rows)

    def test_passive_receipts_require_order_no_drops_monotonic_clocks_and_no_denials(self):
        rows = [dict(index=i, real=i, simulation=i, music={"failures": 0}) for i in range(3)]
        samples = [{"music": {"receipts": rows}}]
        self.assertEqual(music._receipts(samples), rows)
        for key, value in (("index", 7), ("real", -1), ("simulation", 4), ("music", {"failures": 1})):
            saved = rows[1][key]
            rows[1][key] = value
            with self.subTest(key=key), self.assertRaises(AssertionError):
                music._receipts(samples)
            rows[1][key] = saved
        with self.assertRaisesRegex(AssertionError, "Missing passive"):
            music._receipts([])

    def test_two_rounds_use_started_sinks_and_the_five_second_simulation_clock(self):
        cues = ["Loading", "Play", "Play", "Countdown", "Halftime", "Play", "Play"]
        rows = [dict(ready=i > 0, real=i * 3., simulation=(0, 0, 0, 10, 12, 17, 17)[i],
                     game=1, round=(0, 1, 1, 1, 1, 2, 2)[i], cue=cues[i],
                     phase="Intermission" if i == 4 else "Playing",
                     music=dict(selected=alias, playing=True, gain=.32, started=i+1,
                                requested="mus_load_mp_nuketown_2020" if not i else alias,
                                outgoing=["mus_load", .18] if i == 1 else None))
                for i, alias in enumerate(music.ROUND_CUES)]
        self.assertEqual(music._handoff(rows)["intermission_seconds"], 5)
        for key, value in (("phase", "Intermission"), ("simulation", 16), ("round", 1),
                           ("game", 2), ("cue", "Halftime")):
            saved = rows[5][key]
            rows[5][key] = value
            with self.subTest(key=key), self.assertRaises(AssertionError):
                music._handoff(rows)
            rows[5][key] = saved
        rows[5]["music"]["started"] = 7
        with self.assertRaisesRegex(AssertionError, "Skipped"):
            music._handoff(rows)

    def test_music_suite_runs_three_visible_isolated_profiles_without_inheriting_user_music(self):
        seen = []

        def observe(game, enabled):
            directory = Path(game.env["ORIGINS_MP_MUSIC_DIR"])
            self.assertEqual(directory.is_dir(), enabled)
            self.assertNotIn("ORIGINS_MP_BACKGROUND", game.env)
            self.assertEqual(game.env["LOCALAPPDATA"], str(game.profile))
            self.assertEqual(game.env["ORIGINS_MP_PAUSE"], "1")
            self.assertEqual(game.env["ORIGINS_MP_MUSIC_TRACE"], "1")
            self.assertNotIn("--headless", game.args)
            self.assertEqual(game.args[game.args.index("--mode") + 1], ("tdm", "tdm", "dom")[len(seen)])
            self.assertEqual(game.args[game.args.index("--score-limit") + 1], ("10", "1", "200")[len(seen)])
            seen.append((directory, game.profile, enabled))
            return {}

        with TemporaryDirectory() as tmp, redirect_stdout(StringIO()), \
                patch.dict("os.environ", ORIGINS_MP_MUSIC_DIR="user-library"), \
                patch("runner.subprocess.Popen") as launch, patch.object(Game, "wait"), \
                patch.object(Game, "state", return_value={}), patch("music.validate", side_effect=observe):
            launch.return_value.returncode = 0
            self.assertEqual(main(["--exe", __file__, "--log-dir", tmp, "--suite", "music"]), 0)
            self.assertEqual([row[2] for row in seen], [True, False, True])
            self.assertEqual(len({row[1] for row in seen}), 3)
            self.assertFalse(seen[0][0].exists())
