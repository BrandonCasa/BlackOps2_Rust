"""Offline film comparison checks. No game or external asset dependency."""
from copy import deepcopy
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import Mock, patch

from client import ValidationFailure

if find_spec("PIL"):
    from PIL import Image, ImageDraw
    import bloom


@unittest.skipUnless(find_spec("PIL"), "Pillow is required for film comparisons")
class BloomTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)

    def frames(self, name, edit=None):
        frames = []
        for label, enabled in bloom.STEPS:
            path = self.folder / f"{name}-{label}.png"
            image = Image.new("L", (960, 540), 18)
            draw = ImageDraw.Draw(image)
            draw.rectangle((24, 21, 209, 34), fill=255)
            if name in ("strip", "edge"):
                x0, x1 = (390, 571) if name == "strip" else (731, 959)
                if enabled:
                    for r, value in ((42, 22), (26, 37), (11, 73)):
                        draw.rectangle((x0 - r, 270 - r, x1 + r, 270 + r), fill=value)
                draw.rectangle((x0, 268, x1, 272), fill=253)
            else:
                core = 7 if name == "tracer" else 32
                if enabled:
                    for r, value in ((core + 42, 22), (core + 26, 32), (core + 11, 78)):
                        draw.ellipse((507 - r, 291 - r, 507 + r, 291 + r), fill=value)
                draw.ellipse((507 - core, 291 - core, 507 + core, 291 + core), fill=250)
            if edit:
                edit(draw, label, enabled)
            image.save(path)
            frames.append(dict(enabled=enabled, tick=51, path=path))
        return frames

    def report(self):
        return dict(map="tranzit", cases={k: dict(metrics=bloom.compare(self.frames(k), k))
                                          for k in ("strip", "edge", "tracer", "flash")})

    def test_off_image_anchors_the_source_and_profiles_are_ordered(self):
        report = self.report()
        bloom.verify(report)
        point = report["cases"]["tracer"]["metrics"]
        self.assertEqual(point["source"], [507, 291])
        self.assertEqual(report["cases"]["strip"]["metrics"]["source"], [390, 270, 572])
        self.assertEqual(report["cases"]["edge"]["metrics"]["source"][-1], 960)
        a, b, c = point["profile"]
        self.assertGreater(a["gain"], b["gain"])
        self.assertGreater(b["gain"], c["gain"])
        self.assertEqual(a["noise"], 0)

    def test_reject_missing_disabled_source_or_wrong_capture_sequence(self):
        frames = self.frames("tracer")
        for change in (dict(tick=52), dict(enabled=True), dict(path=frames[0]["path"])):
            with patch.dict(frames[1], change), self.assertRaises(ValidationFailure):
                bloom.compare(frames, "tracer")
        Image.new("L", (960, 540), 18).save(frames[1]["path"])
        with self.assertRaises(ValidationFailure):
            bloom.compare(frames, "tracer")

    def test_falloff_requires_more_than_a_bright_center_and_dark_periphery(self):
        rings = [dict(gain=n, noise=.08) for n in (10., 4., 1.)]
        bloom._falloff(rings, "steady")
        for change in (dict(gain=15.), dict(gain=.2), dict(noise=6.)):
            with patch.dict(rings[1], change), self.assertRaises(ValidationFailure):
                bloom._falloff(rings, "inner ghost, dark ring or unstable material")

    def test_fft_signal_requires_fresh_work_and_room_for_linear_convolution(self):
        frames = self.frames("tracer")
        self.assertIsNone(bloom._grid(frames))
        for frame, count in zip(frames, (10, 12, 30)):
            frame["film"] = dict(enabled=frame["enabled"], frames=count, kernel_size=129,
                                 extent=[683, 384], fft_size=[1024, 512])
        self.assertEqual(bloom._grid(frames)["fft_size"], [1024, 512])
        for delta in (dict(frames=12), dict(enabled=False), dict(kernel_size=128)):
            with patch.dict(frames[-1]["film"], delta), self.assertRaises(ValidationFailure):
                bloom._grid(frames)
        for frame in frames:
            frame["film"]["extent"] = [960, 480]
        with self.assertRaisesRegex(ValidationFailure, "padding"):
            bloom._grid(frames)

    def test_reject_noise_wrap_distant_ghost_directional_streak_and_changed_title(self):
        baseline = self.report()
        for name, edit in (
            ("tracer", lambda d, label, on: label == "restored" and d.rectangle((465, 258, 555, 317), fill=17)),
            ("edge", lambda d, label, on: on and d.rectangle((0, 244, 35, 290), fill=120)),
            ("edge", lambda d, label, on: on and d.rectangle((0, 267, 11, 269), fill=65)),
            ("tracer", lambda d, label, on: on and d.rectangle((80, 160, 132, 240), fill=120)),
            ("tracer", lambda d, label, on: on and d.rectangle((516, 288, 628, 294), fill=242)),
            ("tracer", lambda d, label, on: on and d.line((543, 291, 581, 291), fill=95)),
            ("strip", lambda d, label, on: not on and d.rectangle((20, 18, 160, 37), fill=0)),
        ):
            report = deepcopy(baseline)
            frames = self.frames(name, edit)
            report["cases"][name]["metrics"] = bloom.compare(frames, name)
            with self.subTest(name=name), self.assertRaises(ValidationFailure):
                bloom.verify(report)

    def test_other_maps_also_reject_an_unlit_tracer_flat_glow_streak_and_distant_copy(self):
        baseline = self.report()
        for label in ("strip", "edge"):
            del baseline["cases"][label]
        for name in ("dierise", "buried", "origins"):
            baseline["map"] = name
            tracer = baseline["cases"]["tracer"]["metrics"]
            flash = baseline["cases"]["flash"]["metrics"]
            tracer.update(distant_peak=15, distant_mean=2.2)
            bloom.verify(baseline)
            for node, edit in ((tracer["profile"][0], dict(gain=0.)),
                               (flash["profile"][2], dict(gain=flash["profile"][0]["gain"])),
                               (tracer, dict(streak_excess=20.)), (tracer, dict(distant_peak=24)),
                               (flash, dict(distant_mean=4.))):
                with self.subTest(map=name, edit=edit), patch.dict(node, edit), self.assertRaises(ValidationFailure):
                    bloom.verify(baseline)

    def test_pause_session_tick_and_camera_must_match(self):
        state = dict(game_state="Paused", camera=[1., .1], session=2, control=dict(tick=45),
                     player=dict(eye=[1., 1.6, 0.], feet=[1., 0., 0.], pitch=1., yaw=0., weapon="test"))
        bloom._frozen(state, state)
        for change in (dict(session=3), dict(game_state="Playing"), dict(camera=[]), dict(control=dict(tick=46)),
                       dict(player=dict(state["player"], pitch=1.2))):
            with self.subTest(change=change), self.assertRaises(ValidationFailure):
                bloom._frozen(dict(state, **change), state)

    def test_flicker_selection_uses_only_direct_source_and_stops_at_first_lit_frame(self):
        dark = self.folder / "off-phase.png"
        Image.new("L", (960, 540), 80).save(dark)
        lit = self.frames("strip")[1]["path"]
        state = dict(control=dict(tick=10))
        report = dict(lamp_steps=0)
        advance = lambda client, tick, aim, fire: dict(control=dict(tick=tick + 1))
        with patch("bloom._sample", side_effect=[dict(path=dark), dict(path=lit)]) as probe, \
                patch("bloom._step", side_effect=advance) as step:
            chosen = bloom._lit_phase(Mock(), state, "strip", bloom.STRIP, report, Mock())
        self.assertEqual(chosen["control"]["tick"], 17)
        self.assertEqual(report["lamp_steps"], 7)
        self.assertEqual([f["active"] for f in report["lamp_probes"]["strip"]], [False, True])
        self.assertTrue(all(c.args[-1] is False for c in probe.call_args_list + step.call_args_list))
        with patch("bloom._sample", return_value=dict(path=dark)), patch("bloom._step", side_effect=advance), \
                self.assertRaisesRegex(ValidationFailure, "No bright phase"):
            bloom._lit_phase(Mock(), state, "edge", bloom.EDGE, report, Mock())
        self.assertEqual(len(report["lamp_probes"]["edge"]), 10)

    def test_failure_restores_bloom_and_resumes(self):
        client = Mock()
        paused = dict(player=dict(grounded=True, feet=bloom.DEPOT))
        client.state.return_value = paused
        with patch("bloom._paused", return_value=paused), patch("bloom._lit_phase", return_value=paused), \
                patch("bloom._take", side_effect=ValidationFailure("capture failed")), \
                self.assertRaisesRegex(ValidationFailure, "capture failed"):
            bloom._depot(client, {}, Mock())
        self.assertEqual([c.args[0] for c in client.send.call_args_list[-2:]], [
            dict(op="render_feature", feature="film_bloom", enabled=True), dict(op="resume")])

    def test_failure_restores_both_flash_and_film_after_frozen_rifle_shot(self):
        client = Mock()
        state = dict(player=dict(eye=[0., 1., 0.]), firing=dict(magazine=20, ready=True))
        client.wait.return_value = client.state.return_value = state
        frozen = dict(control=dict(tick=9), firing=dict(magazine=18, ready=True))
        shot = dict(control=dict(tick=10), firing=dict(magazine=17), muzzle={})
        with patch("bloom._paused", return_value=frozen), patch("bloom._step", return_value=shot), \
                patch("bloom._origin", side_effect=ValidationFailure("missing tracer")), \
                self.assertRaisesRegex(ValidationFailure, "missing tracer"):
            bloom._rifle(client, dict(map="origins"), Mock())
        self.assertEqual([c.args[0] for c in client.send.call_args_list[-3:]], [
            dict(op="render_feature", feature="muzzle_effects", enabled=True),
            dict(op="render_feature", feature="film_bloom", enabled=True), dict(op="resume")])
