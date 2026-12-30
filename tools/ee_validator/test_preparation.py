import unittest
from unittest.mock import Mock, patch

from preparation import ValidationFailure, craft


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
