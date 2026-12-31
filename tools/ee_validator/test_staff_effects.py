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
            emitter(2, s.ASH)])
        self.assertEqual(s._reaction(frame, row), ("disintegrated", 2))
        self.assertIsNone(s._reaction(dict(frame, visible=True), row))
        self.assertIsNone(s._reaction(dict(frame, emitters=[]), row))
        for other in (emitter(3, s.STAFF + "fire_ug_impact_exp_sm", target=None),
                      emitter(4, s.ASH, target=9), dict(emitter(5, s.ASH), draws=0)):
            self.assertIsNone(s._reaction(dict(frame, emitters=[other]), row))

    def test_overlapping_fire_fields_have_independent_voice_and_detonation_lifetimes(self):
        proof = s.FireProof(dict(level=2, target=8, samples={}))
        fields = [dict(id=i, position=[i, 0, 0], loop_voice=60+i, remaining=5) for i in (2, 3)]
        voices = [dict(id=60+i, source=i, alias=s.FIRE_LOOP, accepted=True, looping=True) for i in (2, 3)]
        frame = dict(tick=42, fields=fields, fire_voices=voices,
                     status=dict(disintegrated=True), emitters=[emitter(7, s.ASH)])
        proof.observe(frame)
        proof.observe(frame)
        self.assertEqual(proof.peak, 2)
        bursts = [dict(emitter(40+i, s.STAFF + "fire_ug_impact_exp", target=None),
                       position=[i, 0.0254, 0]) for i in (2, 3)]
        final = dict(tick=348, fields=[], fire_voices=[], status={}, emitters=bursts)
        proof.observe(final)
        proof.verify(final)
        self.assertEqual(proof.bursts, {42: 2, 43: 3})
        self.assertFalse(proof.drained(dict(final, fire_voices=voices[:1])))
        self.assertFalse(proof.drained(dict(final, fire_voices=[
            dict(voices[0], id=91, alias="wpn_firestaff_proj_loop")])))
        self.assertFalse(proof.drained(dict(final, emitters=[emitter(5, s.STAFF + s.FIELDS["fire"])])))
        with self.assertRaisesRegex(ValidationFailure, "extra loop"):
            proof.observe(dict(frame, fire_voices=voices+[dict(voices[0], id=77)]))
        with self.assertRaisesRegex(ValidationFailure, "restarted its loop"):
            proof.observe(dict(frame, fields=[dict(fields[0], loop_voice=99)]))
        with self.assertRaisesRegex(ValidationFailure, "restarted the victim"):
            proof.observe(dict(frame, emitters=[emitter(9, s.ASH)]))

    def test_fire_rejects_repeated_or_instant_bursts_and_unaccepted_voices(self):
        fields = [dict(id=i, position=[i, 0, 0], loop_voice=60+i, remaining=5) for i in (1, 2)]
        proof = s.FireProof(dict(level=2, target=8, samples={}))
        frame = dict(tick=3, fields=fields, fire_voices=[], status={}, emitters=[])
        proof.observe(frame)
        burst = dict(emitter(51, s.STAFF + "fire_ug_impact_exp", target=None), position=[1, 0, 0])
        with self.assertRaisesRegex(ValidationFailure, "expected 5s"):
            proof.observe(dict(frame, emitters=[burst]))
        with self.assertRaisesRegex(ValidationFailure, "twice"):
            proof.observe(dict(frame, tick=309, emitters=[burst, dict(burst, id=52)]))
        with self.assertRaisesRegex(ValidationFailure, "accepted loops"):
            proof.verify(frame)

    def test_a_burst_with_no_visible_geometry_cannot_pass_cleanup(self):
        proof = s.FireProof(dict(level=2, target=8, samples={}))
        fields = [dict(id=i, position=[i, 0, 0], loop_voice=60+i, remaining=5) for i in (1, 2)]
        voices = [dict(id=60+i, source=i, alias=s.FIRE_LOOP, accepted=True, looping=True) for i in (1, 2)]
        proof.observe(dict(tick=0, fields=fields, fire_voices=voices, status={}, emitters=[]))
        bursts = [dict(emitter(40+i, s.STAFF + "fire_ug_impact_exp", target=None),
                       position=[i, 0, 0], draws=2-i) for i in (1, 2)]
        frame = dict(tick=306, fields=[], fire_voices=[], status={}, emitters=bursts)
        proof.observe(frame)
        self.assertFalse(proof.drained(frame))
        with self.assertRaisesRegex(ValidationFailure, "delayed detonation"):
            proof.verify(frame)

    def test_basic_fire_cannot_create_a_charged_field_or_erase_the_target(self):
        proof = s.FireProof(dict(level=0, target=8, samples={}))
        empty = dict(tick=3, fields=[], fire_voices=[], status={}, emitters=[])
        proof.observe(empty)
        proof.verify(empty)
        proof.observe(dict(empty, status=dict(disintegrated=True), emitters=[emitter(7, s.ASH)]))
        with self.assertRaisesRegex(ValidationFailure, "Disintegration"):
            proof.verify(empty)

    def test_natural_ash_probe_stops_on_success_failure_or_attempt_limit(self):
        for outcome, at, expected in [("verified", 2, 0), ("verified", 6, 2),
                                      ("failed", 5, 1), ("inconclusive", 0, s.ASH_RETRIES)]:
            with self.subTest(outcome=outcome, at=at):
                rows = [dict(element="fire", level=i, name=f"fire-{i}", status="blocked",
                             primary="base" if i == 0 else "upgraded", error="Not reached")
                        for i in range(4)]
                rows.append(dict(element="ice", level=1, name="ice-1", status="blocked"))
                trials = []
                for index, case in enumerate(s._shots(rows, trials), 1):
                    if case["element"] == "ice":
                        case["status"] = "passed"
                        continue
                    if index > 4:
                        self.assertEqual(case["level"], 1)
                        self.assertEqual(case["primary"], "upgraded")
                        self.assertNotIn("release_tick", case)
                        self.assertNotIn("fire_proof", case)
                    case.update(release_tick=index, status="failed" if index == at and outcome == "failed"
                                else "passed", fire_proof=dict(disintegrated=index == at and outcome == "verified"))
                result = s._ash_result(rows, trials)
                self.assertEqual(result["status"], outcome)
                self.assertEqual(result["extra_attempts"], expected)
                self.assertEqual(result["shots"], 3 + expected)
                self.assertEqual(result["burning"], 3 + expected - int(bool(at)))
                self.assertEqual(result["failed"], int(outcome == "failed"))
                self.assertEqual(rows[-1]["status"], "passed")

    def test_late_layer_requires_same_source_socket_and_field(self):
        row = dict(level=2, element="lightning", target=8, samples={})
        torso = emitter(7, s.JOINTS["lightning"]["j_spineupper"], "j_spineupper")
        field = emitter(8, s.STAFF + s.FIELDS["lightning"], target=None, following=6)
        first = dict(emitters=[torso, field], status=dict(electrical=1), fields=[dict(id=6)])
        row["samples"]["sustained"] = first
        self.assertFalse(s._mature(row, first))
        later = dict(first, emitters=[dict(torso, elapsed_ms=560), field])
        self.assertTrue(s._mature(row, later))
        self.assertFalse(s._mature(row, dict(later, fields=[dict(id=28)])))
        self.assertFalse(s._mature(row, dict(later, emitters=[dict(torso, elapsed_ms=600, id=27), field])))
        vortex = emitter(17, s.STAFF + s.FIELDS["wind"], target=None, following=6)
        row["element"] = "wind"
        first.update(emitters=[vortex], status=dict(wind=6))
        self.assertFalse(s._mature(row, dict(first, emitters=[dict(vortex, elapsed_ms=810)])))
        self.assertTrue(s._mature(row, dict(first, emitters=[dict(vortex, elapsed_ms=1020)])))

    def test_medium_lane_requires_playable_support_and_clear_torso(self):
        from unittest.mock import patch
        player = dict(eye=[2, 1.5, 0], feet=[2, 0, 0], yaw=0)
        floor = dict(feet=[2, 0.05, -6.5], landed=9, clear=True, playable=True, view_clear=True)
        with patch.object(s.staff_flight, "_probes") as probes:
            probes.return_value = [dict(floor, landed=None), dict(floor, playable=False)]
            self.assertIsNone(s.staff_flight.supported_lane(None, player))
            rays = [dict(view_clear=True) for _ in range(9)]
            probes.side_effect = [[floor], rays]
            lane = s.staff_flight.supported_lane(None, player)
            self.assertEqual(lane["support"], 9)
            self.assertAlmostEqual(lane["distance_m"], 6.5, places=3)
            rays[4]["view_clear"] = False
            probes.side_effect = [[floor], rays]
            self.assertIsNone(s.staff_flight.supported_lane(None, player))

    def test_medium_flight_requires_a_real_bolt_last_tick_capture_and_contact(self):
        for element, speed in (("wind", 38.1), ("lightning", 19.05)):
            with self.subTest(element=element):
                last = 10 if element == "wind" else 37
                frames = [dict(tick=i, eye=[0, 1, 0], aim=[6.5, 1, 0], field=None, electrical=0,
                               bolt=dict(id=7, position=[speed*i/60, 1, 0]) if speed*i/60 < 6.3 else None,
                               bolt_gap_m=6.5-speed*i/60) for i in range(1, last+1)]
                field = dict(id=5, position=[6.1, 1, 0])
                if element == "lightning":
                    frames[-2]["field"] = field
                    frames[-1]["electrical"] = 1.1
                frames[-1].update(field=field, field_gap_m=0.4, bolt=None)
                frames[-2]["capture"] = dict(path="test.png")
                live = [f for f in frames if f["bolt"]]
                live[-1]["capture"] = dict(path="last.png")
                row = dict(element=element, trajectory=frames, captures={})
                s.staff_flight._verify(row, speed)
                self.assertEqual(row["contact"]["pre_tick"], last-1)
                self.assertEqual(row["captures"]["pre_impact"]["path"], "last.png")
                self.assertAlmostEqual(row["contact"]["speed_mps"], speed)
                frames[-2].pop("capture")
                with self.assertRaisesRegex(ValidationFailure, "immediately before"):
                    s.staff_flight._verify(row, speed)
                frames.pop(1)
                with self.assertRaisesRegex(ValidationFailure, "fixed-tick"):
                    s.staff_flight._verify(row, speed)

    def test_controlled_wind_release_resumes_even_if_the_actor_is_lost(self):
        from unittest.mock import Mock, patch
        player = dict(eye=[0, 1.5, 0], feet=[0, 0, 0])
        target = dict(entity=8, position=[6.5, 1.1, 0], aim=[6.5, 1.5, 0])
        commands = [dict(op="input", ticks=t) for t in (12, 30, 1)]
        before = dict(player=player, staff_effects=dict(bolts=[]))
        speed = 38.1
        payload = dict(mechanics=dict(projectile_speed=speed))
        for lost in (False, True):
            row = dict(initial=target, target=8, name="wind", element="wind", owner=4, source="air", captures={})
            client = Mock(session=11)
            tick = 0

            def send(action, **kwargs):
                nonlocal tick
                if isinstance(action, list):
                    self.assertEqual(action, commands[1:])
                    self.assertFalse(kwargs["wait"])
                    return dict(request=dict(id=3))
                if action["op"] == "step":
                    tick += 1

            def wait(predicate, **kwargs):
                active = 31 <= tick < 41
                bolts = [dict(id=15, position=[(tick-31)*speed/60, 1.5, 0])] if active else []
                fields = [dict(id=16, owner=4, weapon="air", position=[6.2, 1.5, 0])] if tick == 41 else []
                state = dict(session=11, player=player, physics_seconds=tick/60,
                             control=dict(owned=True, tick=100+tick), enemies=[] if lost else [target],
                             game_state="Playing" if client.send.call_args.args[0]["op"] == "resume" else "Paused",
                             staff_effects=dict(fields=fields, bolts=bolts, targets=[dict(target=8, electrical=0)]))
                self.assertTrue(predicate(state))
                return state

            client.send.side_effect = send
            client.wait.side_effect = wait
            client.receipt.return_value = dict(phase="executed", executed_tick=131)
            with patch.object(s.staff_flight, "_probes", return_value=[dict(view_clear=True)]*3), \
                    patch.object(s.staff_flight, "capture", side_effect=lambda c, name: name):
                if lost:
                    with self.assertRaisesRegex(ValidationFailure, "victim"):
                        s.staff_flight.shoot(client, row, commands, before, payload)
                else:
                    s.staff_flight.shoot(client, row, commands, before, payload)
                    client.receipt.assert_called_once_with(3)
                    self.assertEqual(row["captures"]["pre_impact"], "wind-tick-140")
                    self.assertEqual(row["contact"]["tick"], 141)
            self.assertEqual(client.send.call_args.args[0]["op"], "resume")
