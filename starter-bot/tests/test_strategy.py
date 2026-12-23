"""Checks the bot's decisions. Run with:  python -m unittest"""
import copy
import json
import unittest
from pathlib import Path
from unittest import mock

from starter_bot import strategy
from starter_bot.settings import Settings, SettingsError, load_settings, parse_settings
from starter_bot.world import Rules, World

FOLDER = Path(__file__).resolve().parent.parent
SERVER_EXAMPLES = FOLDER.parent / "docs" / "examples"
EXAMPLE = json.loads((FOLDER / "examples" / "state.json").read_text(encoding="utf-8"))


def example(**you):
    state = copy.deepcopy(EXAMPLE)
    state["you"].update(you)
    return state


def decide(state, **settings):
    return strategy.decide(World(state), Settings(**settings))


def of_type(actions, kind):
    return [a for a in actions if a["type"] == kind]


def survey_everything(state):
    for planet in state["planets"]:
        if planet.get("surveyed") is False:
            planet.update(surveyed=True, owner=None, **{"yield": 4})


def next_to_rival(strength, garrison):
    """Our fleet is in S9 beside a rival planet."""
    state = example()
    survey_everything(state)
    state["systems"][1].update(charted=True, view="live", lanes=[{"to": "S2", "ticks": 2}])
    state["planets"].append({"id": "P9", "system": "S9", "owner": "team_01", "yield": 14,
                             "population": 980, "garrison": garrison})
    state["fleets"][0].update(system="S9", strength=strength)
    return state


class Opening(unittest.TestCase):
    def test_surveys_and_colonizes_at_home(self):
        actions = decide(example())
        self.assertIn({"type": "survey", "fleet": "F5", "planet": "P6"}, actions)
        self.assertIn({"type": "colonize", "fleet": "F3", "planet": "P7"}, actions)

    def test_no_mission_until_home_is_surveyed(self):
        self.assertFalse(of_type(decide(example(), risk=1.0), "launch_mission"))

    def test_risk_decides_when_missions_start(self):
        state = example()
        survey_everything(state)
        self.assertTrue(of_type(decide(state, risk=1.0), "launch_mission"))
        self.assertFalse(of_type(decide(state, risk=0.0), "launch_mission"))

    def test_never_spends_more_than_it_has(self):
        for credits in range(0, 1000, 37):
            state = example(credits=credits)
            spent = sum({"invest": a.get("amount", 0), "colonize": 150, "launch_mission": 100,
                         "build": a.get("quantity", 0) * (5 if a.get("unit") == "warship" else 40),
                         }.get(a["type"], 0) for a in decide(state))
            self.assertLessEqual(spent, credits)


class Fighting(unittest.TestCase):
    def test_aggression_decides_which_fights_to_take(self):
        state = next_to_rival(strength=632, garrison=300)      # we are 1.7 times stronger
        self.assertTrue(of_type(decide(state, aggression=0.9), "attack"))
        self.assertFalse(of_type(decide(state, aggression=0.1), "attack"))

    def test_never_attacks_a_stronger_planet(self):
        state = next_to_rival(strength=632, garrison=600)
        self.assertFalse(of_type(decide(state, aggression=1.0), "attack"))

    def test_counts_rival_fleets_beside_a_planet(self):
        state = next_to_rival(strength=632, garrison=100)
        self.assertTrue(of_type(decide(state), "attack"))
        # The server doesn't give rival fleets an id.
        state["rival_fleets"] = [{"owner": "team_01", "kind": "war", "strength": 900, "system": "S9"}]
        with self.assertNoLogs("bot"):
            self.assertFalse(of_type(decide(state), "attack"))

    def test_fleets_on_a_journey_are_left_alone(self):
        state = next_to_rival(strength=632, garrison=100)
        state["fleets"][0]["destination"] = "S2"
        self.assertNotIn("F3", [a.get("fleet") for a in decide(state)])

    def test_lost_planet_is_not_treated_as_ours(self):
        state = example()
        state["planets"][1]["seen_tick"] = 12
        self.assertEqual([p.id for p in World(state).my_planets()], ["P4"])


class HomeworldLost(unittest.TestCase):
    def lost(self, garrison, tech=0):
        state = example(strikeback_ends_tick=40)
        state["you"]["invested"]["tech"] = tech
        state["planets"][0].update(owner="team_01", garrison=garrison, fortress=0)
        return state

    def test_retakes_it_when_strong_enough(self):
        self.assertIn({"type": "attack", "fleet": "F3", "planet": "P4"}, decide(self.lost(100)))

    def test_waits_and_builds_when_too_weak(self):
        actions = decide(self.lost(5000))
        self.assertFalse(of_type(actions, "attack"))
        self.assertEqual(of_type(actions, "build")[0]["unit"], "warship")

    def test_broadcasts_only_when_unlocked(self):
        self.assertTrue(of_type(decide(self.lost(5000, tech=5000)), "broadcast"))
        self.assertFalse(of_type(decide(self.lost(5000, tech=4999)), "broadcast"))


class HardTimes(unittest.TestCase):
    def test_copes_with_having_nothing(self):
        no_fleets = example(credits=0)
        no_fleets["fleets"] = []
        no_planets = example(credits=0, planets_owned=0, strikeback_ends_tick=30)
        for planet in no_planets["planets"]:
            planet["owner"] = "team_01"
        for state in (no_fleets, no_planets):
            with self.assertNoLogs("bot"):
                decide(state)

    def test_invests_in_people_before_civil_war(self):
        actions = decide(example(planets_owned=25, stability=400))
        self.assertIn("population", [a["track"] for a in of_type(actions, "invest")])

    def test_a_crashing_rule_does_not_stop_the_others(self):
        def broken(world, settings, orders):
            raise ValueError("oops")
        with mock.patch.object(strategy, "RULES", [broken, *strategy.RULES]):
            with self.assertLogs("bot", "ERROR"):
                self.assertTrue(decide(example()))


class RealServerMessages(unittest.TestCase):
    """Uses the engine's own example files, so a format change shows up here."""

    @unittest.skipUnless(SERVER_EXAMPLES.exists(), "only runs inside the full repository")
    def test_understands_the_server(self):
        state, rules = (json.loads((SERVER_EXAMPLES / name).read_text(encoding="utf-8"))
                        for name in ("state.json", "rules.json"))
        with self.assertNoLogs("bot"):
            strategy.decide(World(state, Rules(rules)), Settings())
        self.assertEqual(vars(Rules(rules)), vars(Rules()))


class SettingsFile(unittest.TestCase):
    def test_every_personality_is_valid(self):
        for path in (FOLDER / "personalities").glob("*.toml"):
            with self.subTest(path.name):
                self.assertAlmostEqual(sum(load_settings(path).investment.values()), 1)

    def test_mistakes_are_explained(self):
        for data, words in [({"strategy": {"agression": 1}}, "agression"),
                            ({"strategy": {"risk": 7}}, "between 0 and 1"),
                            ({"strategy": {"risk": "high"}}, "must be a number"),
                            ({"strategy": {"risk": "choose"}, "investment": {"tech": "choose"}},
                             "still has to choose: risk, tech"),
                            ({"investment": {"tech": 0}}, "above 0")]:
            with self.subTest(words), self.assertRaisesRegex(SettingsError, words):
                parse_settings(data)


if __name__ == "__main__":
    unittest.main()
