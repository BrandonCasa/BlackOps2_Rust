"""Isolated checks for the BRP evidence reader. No game or audio device required."""

import unittest
from types import SimpleNamespace
from unittest.mock import Mock

from audio_mix import CLOSE, DISTANT, LOOPS, _Probe, _crossover, _find, _recent, _set_percent, _verify


def voice(seq=1, alias=CLOSE, **changes):
    row = dict(seq=seq, owner=8, alias=alias, local=False, looping=True, range=[45., 45.],
               distance=3., base_gain=.2, attenuation=1., master=.5, effects=.5,
               first_sink_gain=.2, sink_gain=.05, gain=.1, samples=3, ended=False)
    return dict(row, **changes)


def frame(*events):
    return dict(paused=True, tick=7, frame=9, arsenal=dict(mix=dict(recent=list(events))))


def pair(distance, close, far):
    return {
        CLOSE: voice(distance=distance, attenuation=close, gain=.1 * close, sink_gain=.05 * close),
        DISTANT: voice(2, DISTANT, distance=distance, attenuation=far, gain=.1 * far,
                       sink_gain=.05 * far, first_sink_gain=0., range=[45., 305.]),
    }


class MixTests(unittest.TestCase):
    def test_actor_and_sequence_scope_prevent_reusing_old_or_unrelated_shots(self):
        events = frame(voice(1), voice(2, owner=3), voice(3), voice(4, alias="other"))
        self.assertEqual(_find(events, 8, LOOPS, 1), {CLOSE: voice(3)})
        with self.assertRaisesRegex(AssertionError, "Duplicated"):
            _find(events, 8, LOOPS, 0)

    def test_missing_telemetry_overrun_and_reset_fail_explicitly(self):
        with self.assertRaisesRegex(AssertionError, "Rebuild"):
            _recent(dict(paused=True, arsenal={}))
        for state, after in [(frame(), 1), (frame(voice(8)), 2), (frame(voice(1)), 5)]:
            with self.subTest(after=after), self.assertRaisesRegex(AssertionError, "reset|overrun"):
                _find(state, 8, LOOPS, after)

    def test_read_back_sink_must_follow_master_and_effects_exactly_once(self):
        def verify(**changes):
            _verify(voice(**changes), local=False, master=.5, effects=.5)
        verify()
        for change in [dict(samples=0), dict(first_sink_gain=None), dict(sink_gain=None),
                       dict(sink_gain=.1), dict(sink_gain=.025), dict(sink_gain=float("nan")),
                       dict(effects=.2), dict(distance=-1.), dict(attenuation=2.), dict(local=True)]:
            with self.subTest(change=change), self.assertRaises(AssertionError):
                verify(**change)
        muted = voice(sink_gain=0., gain=0., effects=0.)
        _verify(muted, local=False, master=.5, effects=0.)

    def test_silent_one_shots_do_not_prove_output_or_local_routing(self):
        shot = voice(alias="test", local=True, looping=False, distance=0.)
        _verify(shot, local=True, master=.5, effects=.5)
        for change in [dict(first_sink_gain=0.), dict(distance=1.), dict(looping=True)]:
            with self.assertRaises(AssertionError):
                _verify(dict(shot, **change), local=True, master=.5, effects=.5)

    def test_same_sustained_pair_must_cross_over_and_end_then_stay_ended(self):
        initial = pair(3., 1., 0.)
        _crossover(initial, initial, 3.)
        _crossover(pair(30., .7, .36), initial, 30., expected="blended")
        _crossover(pair(55., 0., .8), initial, 55., expected="far")
        for distance, current in [(3., initial), (55., pair(55., 1., .8)), (55., pair(25., 0., .8))]:
            with self.assertRaises(AssertionError):
                _crossover(current, initial, distance, expected="far")
        restarted = pair(3., 1., 0.)
        restarted[CLOSE]["seq"] = 10
        with self.assertRaises(AssertionError):
            _crossover(restarted, initial, 3.)
        with self.assertRaises(AssertionError):
            _crossover(initial, initial, 3., ended=True)
        _crossover({k: dict(e, ended=True) for k, e in initial.items()}, initial, 3., ended=True)

    def test_pending_decode_is_not_a_pass_or_a_permanent_failure(self):
        game = Mock()
        report = {"checks": []}
        probe = _Probe(SimpleNamespace(game=game, a=0, state={"frame": 6}), report)
        probe.master = probe.effects = .5
        pending = frame(voice(samples=0, first_sink_gain=None, sink_gain=None))

        def wait(predicate, timeout):
            self.assertLessEqual(timeout, 8.)
            self.assertFalse(predicate(pending))
            self.assertTrue(predicate(frame(voice())))
            return frame(voice())

        game.wait.side_effect = wait
        self.assertEqual(probe.read("live", 8, (CLOSE,), 0), {CLOSE: voice()})
        self.assertEqual(len(report["checks"]), 1)
        game.wait.side_effect = TimeoutError
        with self.assertRaisesRegex(AssertionError, "missing sink evidence"):
            probe.read("blocked", 8, (CLOSE,), 0)
        self.assertEqual(report["missing"]["label"], "blocked")

    def test_menu_volume_steps_are_bounded_and_reversible(self):
        menu = Mock()
        level = [100]
        menu.value.side_effect = lambda label: f"{level[0]}%"
        menu.send.side_effect = lambda step: level.__setitem__(0, level[0] + (5 if step == "right" else -5))
        _set_percent(menu, "test", 0)
        _set_percent(menu, "test", 100)
        self.assertEqual(menu.send.call_count, 40)
        self.assertEqual(level, [100])
        with self.assertRaises(AssertionError):
            _set_percent(menu, "test", 7)
