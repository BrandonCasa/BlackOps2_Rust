import math
import unittest
from unittest.mock import Mock, patch

from preparation import ValidationFailure, craft, dig_mound, preparation, stage_near


class PreparationTiming(unittest.TestCase):
    def test_checkpoint_waits_use_simulation_ticks_but_the_record_uses_real_time(self):
        for step in ("opportunity_rejections", "pack_a_punch", "capture", "collect_part", "stage_near",
                     "use_target", "craft", "collect_crystal", "wind_parts", "fire_and_ice_parts"):
            self.enterContext(patch(f"preparation.{step}"))
        sites = {f"generator.generator_{location}": dict(state="Active")
                 for location in ("tank_trench", "mid_trench", "nml_right", "nml_left", "church")}
        pieces = {f"part.elemental_staff_{element}.{piece}": dict(state="owned")
                  for element in ("fire", "air", "lightning", "water")
                  for piece in ("upper_staff", "middle_staff", "lower_staff")}
        for speed in (1, 4, 20, 50):
            with self.subTest(speed=speed):
                client = Mock()
                client.state.return_value = dict(speed=speed, generators=dict(sites=sites), parts=dict(pieces=pieces),
                                                 player=dict(weapon="weapon.c96_zm"),
                                                 targets=[dict(target=dict(kind="gramophone", value=0))])
                preparation(client)
                self.assertEqual([c.args[0] for c in client.input.call_args_list], [120, 180])
                self.assertEqual([c.kwargs for c in client.wait.call_args_list],
                                 [dict(seconds=12, realtime=True), dict(seconds=25)])


class SnowDig(unittest.TestCase):
    mound = dict(entity=14, zone="zone.village_3", position=[0, 0, 0], target=dict(kind="mound"))
    feet = [1.4, 0, 0]

    def frame(self, *, yaw=math.pi / 2, grounded=True, shovel=True, weather="snow",
              target=14, accepted=50, rejection=None, removed=False, event=14):
        player = dict(eye=[1.4, 1.62, 0], feet=self.feet, yaw=yaw, pitch=-math.atan2(1.112, 1.4),
                      grounded=grounded, shovel=shovel)
        evidence = dict(events=[dict(kind="interaction", data=dict(target=event, accepted=accepted))])
        return dict(player=player, weather=dict(kind=weather), evidence=evidence,
                    interaction=dict(target=target, accepted=accepted, rejection=rejection),
                    targets=[] if removed else [self.mound])

    def session(self, *frames):
        client = Mock()
        floor = dict(landed=0, clear=True, playable=True, view_clear=True, feet=self.feet, staging_feet=self.feet)
        client.rpc.return_value = dict(results=[floor])
        client.send.return_value = dict(phase="executed")
        client.state.side_effect = frames
        return client

    def test_turn_only_as_far_as_needed_and_press_immediately_on_grounded_focus(self):
        for yaw, ticks in ((math.pi / 2, 12), (0, 63), (-math.pi / 2, 123), (math.tau + math.pi / 2, 12)):
            with self.subTest(yaw=yaw):
                client = self.session(self.frame(), self.frame(yaw=yaw), self.frame(),
                                      self.frame(target=None, accepted=51, removed=True))
                dig_mound(client, self.mound)
                turn, use, release = client.input.call_args_list
                self.assertEqual(turn.args, (ticks,))
                self.assertEqual(turn.kwargs["aim"], [0, 0.508, 0])
                self.assertEqual(use.args, (12, ("interact",)))
                self.assertEqual(use.kwargs["aim"], turn.kwargs["aim"])
                self.assertEqual(release.args, (1,))

    def test_no_use_without_support_exact_focus_shovel_and_snow(self):
        for frame in (self.frame(grounded=False), self.frame(target=None), self.frame(target=9),
                      self.frame(shovel=False), self.frame(weather="rain"), self.frame(rejection="Busy")):
            with self.subTest(frame=frame):
                client = self.session(self.frame(), self.frame(), frame)
                with self.assertRaises(ValidationFailure):
                    dig_mound(client, self.mound)
                self.assertEqual(len(client.input.call_args_list), 1)

    def test_reacquire_after_lost_focus_only_while_mound_is_still_present(self):
        blocked = [self.frame(), self.frame(), self.frame(), self.frame(target=None)]
        client = self.session(*blocked, *blocked, *blocked[:3], self.frame(target=None, accepted=51, removed=True))
        dig_mound(client, self.mound)
        self.assertEqual(client.send.call_count, 3)
        client = self.session(*(blocked * 3))
        with self.assertRaisesRegex(ValidationFailure, "was not dug"):
            dig_mound(client, self.mound)

    def test_other_acceptance_missing_removal_and_rejection_never_pass_or_retry(self):
        for frame in (self.frame(accepted=51, removed=True, event=15), self.frame(accepted=51),
                      self.frame(target=None, removed=True), self.frame(target=None, rejection="Busy"),
                      self.frame(), self.frame(accepted=52, removed=True)):
            with self.subTest(frame=frame):
                client = self.session(self.frame(), self.frame(), self.frame(), frame)
                with self.assertRaisesRegex(ValidationFailure, "was not dug"):
                    dig_mound(client, self.mound)
                self.assertEqual(client.send.call_count, 1)


class StaffWorkbench(unittest.TestCase):
    bench = dict(entity=9, position=[-1.60, -18.34, -6.79], target=dict(kind="bench", recipe="elemental_staff_water"))

    def frame(self, target=None, grounded=True, eye_x=-0.03):
        return dict(player=dict(eye=[eye_x, -17.46, -6.25], feet=[eye_x, -19.08, -6.25],
                                grounded=grounded, yaw=0, pitch=0),
                    interaction=dict(target=target))

    def test_adjacent_pedestal_accepts_a_normal_turn_without_repositioning(self):
        client = Mock()
        client.state.side_effect = [self.frame(), self.frame(target=9)]
        stage_near(client, self.bench, "staff workbench", focus=True)
        client.input.assert_called_once_with(51, aim=[-1.60, -17.99, -6.79],
                                             label="Inspect the ordinary interaction for staff workbench")
        client.send.assert_not_called()
        client.rpc.assert_not_called()

    def test_a_different_focus_still_requires_a_playable_clear_floor_and_live_target(self):
        client = Mock()
        client.state.side_effect = [self.frame(), self.frame(target=7), self.frame(), self.frame(target=9)]
        floor = dict(landed=5, clear=True, playable=True, view_clear=True,
                     feet=[-1.5, -19.08, -5.39], staging_feet=[-1.5, -19.07, -5.39])
        far = dict(floor, staging_feet=[0.2, -19.07, -6.79])
        client.rpc.return_value = dict(results=[dict(floor, clear=False), far, floor])
        client.send.return_value = dict(phase="executed")
        stage_near(client, self.bench, "staff workbench", focus=True)
        client.send.assert_called_once_with(dict(op="teleport", feet=floor["staging_feet"]),
                                            label="Stage beside staff workbench", allow_rejection=True)
        self.assertEqual([call.args[0] for call in client.input.call_args_list], [51, 51])

    def test_missing_support_or_occluded_bench_still_fails(self):
        for frames in ([self.frame(grounded=False)], [self.frame(eye_x=5)],
                       [self.frame(), self.frame(target=9, grounded=False)], [self.frame(), self.frame()]):
            with self.subTest(frames=frames):
                client = Mock()
                client.state.side_effect = frames
                client.rpc.return_value = dict(results=[dict(landed=5, clear=True, playable=True, view_clear=False,
                                                             feet=[-1.5, -19.08, -5.39])])
                with self.assertRaisesRegex(ValidationFailure, "No clear supporting floor"):
                    stage_near(client, self.bench, "staff workbench", focus=True)
                client.send.assert_not_called()


class StaffCraft(unittest.TestCase):
    recipe = "elemental_staff_air"
    bench = dict(entity=98, position=[-4.13, -18.34, -5.55], target=dict(kind="bench", recipe=recipe))

    def frame(self, *, target=98, accepted=67, crafted=False, equipped=False, event=98, rejection=None):
        pieces = [f"part.{self.recipe}.{part}" for part in ("upper_staff", "middle_staff", "lower_staff", "gem")]
        return dict(targets=[self.bench], enemies=[],
                    player=dict(entity=1, grounded=True, feet=[-2.33, -19.08, -5.55],
                                weapon="weapon.staff_air_zm" if equipped else "weapon.staff_fire_zm"),
                    interaction=dict(accepted=accepted, target=target, rejection=rejection,
                                     prompt="Press F to take the Wind Staff" if crafted else "Hold F to craft the Wind Staff"),
                    crafting=dict(crafted=[self.recipe] if crafted else [], consumed=pieces if crafted else []),
                    parts=dict(pieces={p: dict(state="consumed") if crafted else dict(state="owned", player=1)
                                       for p in pieces}),
                    evidence=dict(events=[dict(kind="interaction", data=dict(target=event, accepted=accepted))]))

    def test_displacement_releases_then_reacquires_the_workbench_before_a_fresh_hold(self):
        client = Mock()
        displaced = self.frame(target=None)
        displaced["player"]["feet"] = [-1.54, -19.08, -5.79]
        displaced["enemies"] = [dict(life="ActorAlive", position=[-2.28, -18.18, -5.71])]
        crafted = self.frame(accepted=68, crafted=True)
        client.state.side_effect = [self.frame(target=None), displaced, crafted, crafted,
                                    self.frame(target=None, accepted=69, crafted=True, equipped=True)]
        with patch("preparation.stage_near", side_effect=[self.frame(), None, self.frame()]) as stage, \
                patch("preparation.capture") as capture:
            craft(client, self.recipe)
        self.assertEqual([call.args[2] for call in stage.call_args_list],
                         ["staff workbench", "open combat area", "staff workbench"])
        capture.assert_called_once_with(client, "pedestal-air")
        self.assertEqual(client.send.call_count, 3)
        for call, ticks in zip(client.send.call_args_list, [240, 240, 12]):
            self.assertEqual(call.args[0], [dict(op="input", ticks=ticks, held=["interact"], aim=[-4.13, -17.99, -5.55]),
                                            dict(op="input", ticks=1)])

    def test_only_interrupted_unaccepted_holds_can_retry_and_retries_are_bounded(self):
        for after in (self.frame(), self.frame(target=None, accepted=68), self.frame(target=None, rejection="Busy"),
                      self.frame(accepted=68, crafted=True, event=99), self.frame(accepted=69, crafted=True)):
            with self.subTest(after=after):
                client = Mock()
                client.state.side_effect = [self.frame(), after]
                with self.assertRaises(ValidationFailure):
                    craft(client, self.recipe)
                client.send.assert_called_once()
        client = Mock()
        client.state.side_effect = [self.frame()] + [self.frame(target=None)] * 3
        with patch("preparation.stage_near", return_value=self.frame()), self.assertRaises(ValidationFailure):
            craft(client, self.recipe)
        self.assertEqual(client.send.call_count, 3)

    def test_missing_parts_forged_completion_and_wrong_pickup_never_pass(self):
        missing = self.frame()
        missing["parts"]["pieces"].popitem()
        partial = self.frame(accepted=68, crafted=True)
        partial["crafting"]["consumed"].pop()
        crafted = self.frame(accepted=68, crafted=True)
        for frames, presses in (([missing], 0), ([self.frame(), partial], 1),
                                ([self.frame(), crafted, crafted, self.frame(accepted=69, crafted=True)], 2)):
            with self.subTest(presses=presses), patch("preparation.capture"):
                client = Mock()
                client.state.side_effect = frames
                with self.assertRaises(ValidationFailure):
                    craft(client, self.recipe)
                self.assertEqual(client.send.call_count, presses)


class DroneWorkbench(unittest.TestCase):
    drone = "equip_dieseldrone_zm"
    shield = "Zombie Shield: missing parts  [5] Switch recipe"
    ready = "Hold E to craft the Maxis Drone  [5] Switch recipe"

    def setUp(self):
        self.enterContext(patch("preparation.stage_near"))
        self.bench = dict(entity=20, position=[1, 0, 0], target=dict(kind="bench", recipe="open_table"))

    def focus(self, prompt, target=20, rejection=None):
        return dict(interaction=dict(target=target, rejection=rejection, prompt=prompt, accepted=24))

    def session(self, *selections, crafted=True, accepted=True, owned=True):
        client = Mock()
        client.state.side_effect = [
            dict(player=dict(feet=[0, 0, 0]), targets=[self.bench]),
            *selections,
            dict(crafting=dict(crafted=[self.drone] if crafted else [])),
            self.focus("Press E to take the Maxis Drone"),
            dict(interaction=dict(accepted=25 if accepted else 24),
                 buildables=dict(owned=[self.drone] if owned else [])),
        ]
        return client

    def presses(self, client):
        return [(call.args[0], call.args[1]) for call in client.input.call_args_list if len(call.args) > 1]

    def test_only_switch_from_a_table_offering_the_shield(self):
        for first in (self.ready, self.shield, "Hold E to craft the Zombie Shield  [5] Switch recipe"):
            with self.subTest(first=first):
                selections = [self.focus(first)]
                expected = []
                if first != self.ready:
                    selections.append(self.focus(self.ready))
                    expected.append((1, ("buildable",)))
                client = self.session(*selections)
                craft(client, self.drone)
                self.assertEqual(self.presses(client), expected + [(240, ("interact",)), (12, ("interact",))])

    def test_incorrect_or_unavailable_selection_cannot_start_a_hold(self):
        for focus in (self.focus(self.shield), self.focus("Maxis Drone: missing parts"),
                      self.focus(self.ready, target=21), self.focus(self.ready, rejection="Busy")):
            with self.subTest(focus=focus):
                client = self.session(self.focus(self.shield), focus)
                with self.assertRaises(ValidationFailure):
                    craft(client, self.drone)
                self.assertEqual(self.presses(client), [(1, ("buildable",))])

    def test_require_completed_recipe_accepted_pickup_and_ownership(self):
        for missing in ("crafted", "accepted", "owned"):
            with self.subTest(missing=missing):
                client = self.session(self.focus(self.ready), **{missing: False})
                with self.assertRaises(ValidationFailure):
                    craft(client, self.drone)
