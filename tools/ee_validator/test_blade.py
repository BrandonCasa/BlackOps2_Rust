import unittest
from unittest.mock import Mock, patch

from blade import _compare, _difference, _rigid_lods, _sample, _speed, _verify
from client import Client, ValidationFailure


class BladeEvidence(unittest.TestCase):
    def test_brp_speed_roundtrips_as_integer_without_truncating_fractions(self):
        for value in (1, 1., 50, 50.):
            self.assertIs(type(_speed(dict(speed=value))), int)
            self.assertEqual(_speed(dict(speed=value)), value)
        for value in (0, .75, 2.5, 51., True):
            with self.subTest(value), self.assertRaises(ValidationFailure):
                _speed(dict(speed=value))

    def test_floating_ticks_are_rejected_before_sending_or_allocating_command_ids(self):
        client = Client()
        first = client.next_id
        with patch.object(client, "rpc") as rpc:
            for value in (1., 50., .1, True):
                with self.subTest(value), self.assertRaisesRegex(ValidationFailure, "integer"):
                    client.input(value)
            with self.assertRaisesRegex(ValidationFailure, "integer"):
                client.send([dict(op="input", ticks=2), dict(op="input", ticks=2.0)], wait=False)
            rpc.assert_not_called()
        self.assertEqual(client.next_id, first)

    def setUp(self):
        self.row = dict(weapon="weapon.knife_ballistic_bowie_zm", integrated=True)
        self.rig = dict(weapon=self.row["weapon"], visible=True, integrated=True, meshes=2,
                        draws=2, shown_draws=2, scale=.0254, view=[.21, -.12, -.38], shift=0.)
        self.frame = dict(visible_blades=1, rig=self.rig)

    def test_socket_name_is_not_proof_of_an_integrated_blade(self):
        def surface(joint, count):
            return dict(vertexCount=count, rigidLists=[dict(boneOffset=64 * joint, vertCount=count)])

        model = dict(boneNames=["tag_weapon", "tag_clip"], lods=[
            dict(surfaces=[surface(0, 12), surface(0, 6)]),
            dict(surfaces=[surface(0, 4), surface(1, 3)]),
        ])
        self.assertEqual(_rigid_lods(model), [
            dict(vertices=18, rigid={"tag_weapon": 18}),
            dict(vertices=7, rigid={"tag_weapon": 4, "tag_clip": 3}),
        ])

    def test_differences_require_the_blade_to_reappear(self):
        from PIL import Image

        hidden = Image.new("RGB", (40, 20))
        shown = hidden.copy()
        shown.paste((80, 125, 20), (8, 4, 18, 14))
        restored = shown.copy()
        restored.paste((255, 0, 0), (25, 10, 30, 18))
        result = _difference(shown, hidden, restored)
        self.assertEqual(result["bounds"], (8, 4, 18, 14))
        self.assertEqual(result["pixels"], 96)
        self.assertEqual(_difference(shown, hidden, hidden)["pixels"], 0)
        label = shown.copy()
        label.paste((200, 200, 200), (0, 0, 18, 3))
        self.assertEqual(_difference(shown, label, shown)["pixels"], 0)
        with self.assertRaises(ValidationFailure):
            _difference(shown, hidden, hidden.crop((0, 0, 10, 10)))

    def test_paused_switch_uses_a_wall_clock_budget(self):
        client = Client()
        accepted = dict(request=dict(session=client.session, id=client.next_id), phase="accepted")
        with patch.object(client, "rpc", return_value=accepted), patch.object(client, "wait") as wait:
            client.send(dict(op="render_feature", feature="ballistic_blade", enabled=False))
        self.assertTrue(wait.call_args.kwargs["realtime"])

    def test_interrupted_comparison_restores_the_blade_and_resumes(self):
        client = Mock()
        self.row.update(comparisons={}, captures={})
        self.frame.update(tick=12)
        client.wait.return_value = dict(muzzle={}, camera={}, renderer=dict(mode="original"))
        with patch("blade._sample", return_value=self.frame), \
                patch("blade.capture", side_effect=ValidationFailure("No image")), \
                self.assertRaisesRegex(ValidationFailure, "No image"):
            _compare(client, self.row, "bowie", "idle", lambda frame: True)
        self.assertEqual([call.args[0] for call in client.send.call_args_list[-2:]], [
            dict(op="render_feature", feature="ballistic_blade", enabled=True), dict(op="resume")])
        self.assertTrue(all(call.kwargs["realtime"] for call in client.wait.call_args_list))

    def test_idle_requires_the_socket_and_bound_native_geometry(self):
        _verify(self.frame, self.row, "idle", True)
        for field, bad in (("draws", 0), ("shown_draws", 0), ("scale", .0254 ** 2),
                           ("view", [0., 0., 3.]), ("integrated", False), ("shift", 14.)):
            with self.subTest(field), self.assertRaises(ValidationFailure):
                _verify(dict(self.frame, rig={**self.rig, field: bad}), self.row, "idle", True)

    def test_integrated_geometry_must_collapse_when_empty(self):
        self.frame["visible_blades"] = 0
        self.rig["visible"] = False
        with self.assertRaises(ValidationFailure):
            _verify(self.frame, self.row, "shot", False)
        self.rig["scale"] = 0
        _verify(self.frame, self.row, "shot", False)

    def test_seated_blade_checks_the_actual_offhand_and_projectile_length(self):
        self.row.update(tip=7., exposed=.1778)
        self.rig.update(world=[0, 0, 0], muzzle=[0, 0, 0], offhand_view=[-.2, -.1, -.4],
                        axis=[.0254, 0., 0.])
        _verify(self.frame, self.row, "idle", True)
        for field, bad in (("offhand_view", None), ("offhand_view", [0., 0., 2.]),
                           ("muzzle", [.1, 0., 0.]), ("axis", [.0006, 0., 0.])):
            with self.subTest(field), self.assertRaises(ValidationFailure):
                _verify(dict(self.frame, rig={**self.rig, field: bad}), self.row, "idle", True)

    def test_separate_blade_must_hide_native_surfaces(self):
        self.frame["visible_blades"] = 0
        self.row["integrated"] = self.rig["integrated"] = self.rig["visible"] = False
        with self.assertRaises(ValidationFailure):
            _verify(self.frame, self.row, "shot", False)
        self.rig["shown_draws"] = 0
        _verify(self.frame, self.row, "shot", False)

    def test_stowed_knife_observes_its_own_ammunition(self):
        state = dict(loaded_blades=[self.rig], control=dict(tick=10),
                     firing=dict(weapon="weapon.m1911_zm", magazine=8, ready=True,
                                 shots=1, ads=0, action="Ready"),
                     player=dict(inventory=[dict(id=self.row["weapon"], magazine=0)],
                                 feet=[0, 0, 0], velocity=[0, 0, 0]))
        self.assertEqual(_sample(state, self.row["weapon"])["magazine"], 0)
        state["loaded_blades"] *= 2
        self.assertIsNone(_sample(state, self.row["weapon"]))
