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
                             dict.fromkeys(music.ALIASES, "silence.wav"))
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

    def test_music_suite_runs_two_visible_isolated_profiles_without_inheriting_user_music(self):
        seen = []

        def observe(game, enabled):
            directory = Path(game.env["ORIGINS_MP_MUSIC_DIR"])
            self.assertEqual(directory.is_dir(), enabled)
            self.assertNotIn("ORIGINS_MP_BACKGROUND", game.env)
            self.assertEqual(game.env["LOCALAPPDATA"], str(game.profile))
            self.assertEqual(game.env["ORIGINS_MP_PAUSE"], "1")
            self.assertNotIn("--headless", game.args)
            self.assertEqual(game.args[game.args.index("--score-limit") + 1], "10" if enabled else "1")
            seen.append((directory, game.profile, enabled))
            return {}

        with TemporaryDirectory() as tmp, redirect_stdout(StringIO()), \
                patch.dict("os.environ", ORIGINS_MP_MUSIC_DIR="user-library"), \
                patch("runner.subprocess.Popen") as launch, patch.object(Game, "wait"), \
                patch.object(Game, "state", return_value={}), patch("music.validate", side_effect=observe):
            launch.return_value.returncode = 0
            self.assertEqual(main(["--exe", __file__, "--log-dir", tmp, "--suite", "music"]), 0)
            self.assertEqual([row[2] for row in seen], [True, False])
            self.assertNotEqual(seen[0][1], seen[1][1])
            self.assertFalse(seen[0][0].exists())
