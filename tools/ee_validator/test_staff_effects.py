import unittest

from client import ValidationFailure
import staff_effects as s


def emitter(i, name, socket=None, *, target=8, age=100, following=None):
    return dict(id=i, name=name, socket=socket, target=target, scale=[1, 1, 1], stopped=False,
                particles=12, draws=11, max_width=0.4, elapsed_ms=age, following=following)


class StaffEffects(unittest.TestCase):
    def test_fire_requires_both_real_socket_draws_and_world_scale(self):
        row = dict(target=8, element="fire", level=0)
        fx = [emitter(i, name, socket) for i, (socket, name) in enumerate(s.JOINTS["fire"].items())]
        frame = dict(status=dict(burning=3, surface=[0.6, 0]), emitters=fx)
        self.assertEqual(s._reaction(frame, row), ("burning", 0, 1))
        for key, value in [("target", 4), ("draws", 0), ("particles", 0), ("socket", "j_wrist_ri")]:
            old, fx[1][key] = fx[1][key], value
            self.assertIsNone(s._reaction(frame, row))
            fx[1][key] = old
        fx[0]["scale"] = [0.0254] * 3
        with self.assertRaisesRegex(ValidationFailure, "incorrect scale"):
            s._reaction(frame, row)

    def test_sustained_frames_need_time_progress_on_the_same_emitter(self):
        first = dict(tick=4, emitters=[emitter(3, "fx")])
        second = dict(tick=8, emitters=[emitter(3, "fx", age=150)])
        self.assertTrue(s._advanced(first, second, [3]))
        self.assertFalse(s._advanced(first, dict(second, tick=5), [3]))
        self.assertFalse(s._advanced(first, dict(first, tick=9), [3]))
        self.assertFalse(s._advanced(first, dict(second, emitters=[emitter(4, "fx", age=200)]), [3]))

    def test_vortex_is_bound_to_target_shooter_and_current_field(self):
        row = dict(target=8, element="wind", owner=2, source="weapon.staff_air_upgraded2_zm", level=2)
        fx = emitter(44, s.STAFF + s.FIELDS["wind"], target=None, following=42)
        field = dict(id=42, owner=2, weapon=row["source"])
        state = dict(control=dict(tick=5), enemies=[], ragdolls=[], staff_effects=dict(
            targets=[dict(target=8, wind=42)], fields=[field], emitters=[fx]))
        frame = s._frame(state, row, set())
        self.assertEqual(s._reaction(frame, row), ("vortex", 44))
        self.assertTrue(s._field(frame, row))
        self.assertIsNone(s._reaction(s._frame(state, row, {44}), row))
        field["owner"] = 9
        self.assertIsNone(s._reaction(s._frame(state, row, set()), row))
        field["owner"] = 2
        fx["following"] = 21
        self.assertFalse(s._field(s._frame(state, row, set()), row))

    def test_hidden_disintegration_is_separate_from_sustained_flames(self):
        row = dict(target=8, element="fire", level=2)
        frame = dict(visible=False, status=dict(disintegrated=True), emitters=[
            emitter(2, s.STAFF + "fire_ug_impact_exp_sm", target=None)])
        self.assertEqual(s._reaction(frame, row), ("disintegrated", 2))
        self.assertIsNone(s._reaction(dict(frame, visible=True), row))
        self.assertIsNone(s._reaction(dict(frame, emitters=[]), row))
