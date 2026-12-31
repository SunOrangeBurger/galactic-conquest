"""Run after installing the simulator:  python -m unittest discover simulator/tests"""
import contextlib
import gzip
import http.client
import io
import json
import sys
import tempfile
import threading
import time
import unittest
import urllib.request
from pathlib import Path
from unittest import mock

from galactic_sim import GALAXIES, Game, check, event_rules, play_match, play_matches
from galactic_sim.__main__ import main
from galactic_sim.bots import BotError, builtin_names, load_bot, starter_parts
from galactic_sim.game import galaxy_rules
from galactic_sim.play import summarize
from galactic_sim.server import PracticeServer, connect, serve_recording

try:
    from galactic_sim import rl
except ImportError:
    rl = None

EXAMPLES = Path(__file__).resolve().parent.parent / "examples"
STARTER = EXAMPLES.parent.parent / "starter-bot"


def write_bot(folder, name, text):
    path = Path(folder) / name
    path.write_text(text, encoding="utf-8")
    return str(path)


class SameGame(unittest.TestCase):
    def test_practice_galaxies_only_change_the_map_and_the_length(self):
        for name in GALAXIES:
            rules, event = galaxy_rules(name), event_rules()
            for section in event:
                if section == "galaxy":
                    changed = {k for k in event[section] if rules[section][k] != event[section][k]}
                    self.assertLessEqual(changed, {
                        "systems_per_civ", "arms", "spiral_turns", "core_radius_permille",
                        "maximum_lane_length", "home_min_lanes"})
                elif section == "clock":
                    self.assertEqual({**rules[section], "ticks": 0}, {**event[section], "ticks": 0})
                else:
                    self.assertEqual(rules[section], event[section])

    def test_a_match_here_ends_exactly_like_one_on_the_server(self):
        server = PracticeServer(1, ["rule"], "duel", seed="same", port=18431)
        try:
            standings = connect(load_bot("rule"), server.address, server.outside_tokens[0])
        finally:
            server.stop()
        game, bots = Game(["team_01", "team_02"], "duel", seed="same"), {}
        for team in game.teams:
            bots[team] = load_bot("rule")
        while not game.over:
            game.step({t: bots[t](game.state(t), game.rules)
                       for t in game.teams if not game.has_fallen(t)})
        self.assertGreater(game.tick, 50)
        self.assertEqual([(p["id"], p["civ_score"], p["planets_owned"]) for p in standings],
                         [(p["team"], p["score"], p["planets"]) for p in game.standings()])

    def test_the_state_is_what_the_server_sends(self):
        server = PracticeServer(1, ["idle"], "duel", seed="same", port=18432)
        try:
            request = urllib.request.Request(f"{server.address}/api/v1/state",
                                             headers={"Authorization": "Bearer practice-01"})
            sent = json.load(urllib.request.urlopen(request, timeout=10))
        finally:
            server.stop()
        here = Game(["team_01", "team_02"], "duel", seed="same").state("team_01")
        del sent["deadline_ms"], here["deadline_ms"]
        self.assertEqual(sent, here)


    def test_connecting_bots_download_compressed_states(self):
        server = PracticeServer(1, ["idle"], "duel", ticks=3, seed="same", port=18434)
        encodings, read = [], http.client.HTTPResponse.read

        def watched(response, *args):
            encodings.append(response.headers.get("Content-Encoding"))
            return read(response, *args)
        try:
            with mock.patch("http.client.HTTPResponse.read", watched):
                standings = connect(load_bot("rule"), server.address, server.outside_tokens[0])
        finally:
            server.stop()
        self.assertEqual(len(standings), 2)
        self.assertIn("gzip", encodings)


class Maps(unittest.TestCase):
    def test_every_size_finds_a_map(self):
        for galaxy, sizes in {"duel": (2, 3), "small": range(2, 9), "event": (8, 12, 20)}.items():
            for teams in sizes:
                with self.subTest(galaxy=galaxy, teams=teams):
                    for seed in range(5):
                        Game([f"t{i}" for i in range(teams)], galaxy, seed=str(seed))

    def test_maps_are_new_unless_a_seed_is_given(self):
        def look(**options):
            return Game(["a", "b"], "duel", **options).recording_map()
        self.assertEqual(len({look() for _ in range(20)}), 20)
        self.assertEqual(look(seed="x"), look(seed="x"))


class Bots(unittest.TestCase):
    def test_every_built_in_bot_plays_without_crashing(self):
        for name in builtin_names():
            with self.subTest(bot=name):
                for seed in "ab":
                    match = play_match([name, "rule"], "duel", seed=seed)
                    self.assertEqual([p["error"] for p in match["standings"]], [None, None])

    def test_the_example_bot_plays_without_mistakes(self):
        match = play_match([str(EXAMPLES / "my_bot.py"), "idle"], "duel")
        mine = next(p for p in match["standings"] if p["bot"].endswith("my_bot.py"))
        self.assertIsNone(mine["error"])
        self.assertFalse(mine["rejected"])
        self.assertGreater(mine["planets"], 1)

    def test_starter_parts_are_a_private_copy(self):
        (_, first, *_), (_, second, *_) = starter_parts(), starter_parts()
        first.RULES.clear()
        self.assertTrue(second.RULES)

    def test_a_crash_or_a_wrong_answer_only_costs_that_bot_its_tick(self):
        def broken(state, rules):
            raise KeyError("oops") if state["tick"] % 2 else None
        match = play_match([broken, "rule"], "duel", ticks=20)
        mine = next(p for p in match["standings"] if p["bot"] == "broken")
        self.assertEqual((match["ticks"], mine["crashes"]), (20, 20))
        self.assertIn("oops", mine["error"])
        self.assertNotIn("play.py", mine["error"])

    def test_bots_get_the_civilization_they_choose(self):
        with tempfile.TemporaryDirectory() as folder:
            path = write_bot(folder, "mine.py", "CIV_TYPE = 'explorer'\n"
                             "def decide(state, rules):\n    return []\n")
            match = play_match([path, "rule@populist", "starter@raider", "idle"], ticks=2)
            chosen = {p["bot"]: p["civ_type"] for p in match["standings"]}
            self.assertEqual(chosen, {path: "explorer", "rule@populist": "populist",
                                      "starter@raider": "warlord", "idle": "balanced"})
            with self.assertRaises(BotError):
                play_match([path, "rule@nobody"], "duel")

    def test_copies_of_a_bot_share_nothing(self):
        with tempfile.TemporaryDirectory() as folder:
            write_bot(folder, "helpers.py", "count = [0]\n")
            path = write_bot(folder, "counter.py", "import helpers\ndef decide(state, rules):\n"
                             "    helpers.count[0] += 1\n    return helpers.count[0]\n")
            first, second = load_bot(path), load_bot(path)
            self.assertEqual([first(0, 0), first(0, 0), second(0, 0)], [1, 2, 1])

    def test_mistakes_in_names_are_explained(self):
        with tempfile.TemporaryDirectory() as folder:
            empty = write_bot(folder, "empty.py", "")
            for name in ("nobody", "starter@nobody", empty):
                with self.subTest(name=name), self.assertRaises(BotError):
                    load_bot(name)


class ManyMatches(unittest.TestCase):
    def test_processes_give_the_same_results_as_one_by_one(self):
        def ranks(**options):
            results = play_matches(["rule", "rule"], 4, "duel", 80, seed="s", **options)
            return [(m["seed"], [(p["team"], p["score"]) for p in m["standings"]]) for m in results]
        self.assertEqual(ranks(workers=1), ranks(workers=2))

    def test_summary(self):
        row = summarize(play_matches(["rule", "idle"], 3, "duel", workers=1))[0]
        self.assertEqual((row["bot"], row["matches"], row["wins"]), ("rule", 3, 3))


class ReadinessCheck(unittest.TestCase):
    """Runs the check several times faster than students do."""

    def check(self, bot=None, command=None):
        said = []
        with (mock.patch.object(check, "TICK_PAUSE", 0.05),
              mock.patch.object(check, "REQUESTS_PER_SECOND", 100)):
            ready = check.check_bot(check.command_for(bot, command), say=said.append)
        return ready, "\n".join(said)

    def test_good_bots_pass_everything(self):
        starter = STARTER / "run.py"
        settings = STARTER / "personalities" / "raider.toml"
        command = (f'"{sys.executable}" "{starter}" --practice --settings "{settings}" '
                   "--server {server} --token {token}")
        for bot in ({"bot": "rule"}, {"command": command}):
            with self.subTest(**bot):
                ready, said = self.check(**bot)
                self.assertTrue(ready, said)
                self.assertEqual((said.count("PASS"), said.count("SKIP")), (10, 0), said)

    def test_answers_are_compressed_for_bots_that_ask_as_at_the_event(self):
        server = PracticeServer(1, ["idle"], "duel", ticks=3, seed="same", port=18435)
        gate = check.Gate(18435, server.outside_tokens[0])
        try:
            for headers, encoding in (({}, None), ({"Accept-Encoding": "gzip, br"}, "gzip")):
                request = urllib.request.Request(
                    f"http://127.0.0.1:{gate.port}/api/v1/rules",
                    headers={"Authorization": "Bearer practice-01", **headers})
                with urllib.request.urlopen(request, timeout=10) as answer:
                    self.assertEqual(answer.headers["Content-Encoding"], encoding)
                    content = answer.read()
                rules = json.loads(gzip.decompress(content) if encoding else content)
                self.assertIn("civ_types", rules)
        finally:
            gate.close()
            server.stop()

    def test_crashes_are_found_and_shown(self):
        with tempfile.TemporaryDirectory() as folder:
            bot = write_bot(folder, "bot.py", "def decide(state, rules):\n"
                            "    return [{'type': 'wait', 'why': state['fleets'][0]['id']}]\n")
            ready, said = self.check(bot)
        self.assertFalse(ready)
        self.assertIn("IndexError", said)       # there is a stage without fleets
        self.assertRegex(said, "FAIL  writes every message correctly: unknown_action")

    def test_a_program_that_gives_up_fails(self):
        with tempfile.TemporaryDirectory() as folder:
            bot = write_bot(folder, "quits.py", "print('I give up')\n")
            ready, said = self.check(command=f'"{sys.executable}" "{bot}" {{server}} {{token}}')
        self.assertFalse(ready)
        self.assertIn("I give up", said)
        self.assertEqual(said.count("FAIL"), 1)


class CommandLine(unittest.TestCase):
    def run_command(self, *arguments):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = main(list(arguments))
        return code, out.getvalue() + err.getvalue()

    def test_play_record_and_watch(self):
        with tempfile.TemporaryDirectory() as folder:
            file = Path(folder) / "new" / "match.jsonl"
            code, text = self.run_command("play", "rule", "--opponent", "idle", "--galaxy", "duel",
                                          "--ticks", "30", "--record", str(file))
            self.assertEqual(code, 0, text)
            lines = [json.loads(line) for line in file.read_text(encoding="utf-8").splitlines()]
            self.assertIn("systems", lines[0])
            self.assertEqual([line["tick"] for line in lines[1:]], list(range(31)))
            try:
                viewer = serve_recording(file, 18433)
            except BotError:
                self.skipTest("built without the match viewer")
            with viewer:
                threading.Thread(target=viewer.serve_forever, daemon=True).start()
                for path in ("/", "/js/main.js", "/recording.jsonl"):
                    with urllib.request.urlopen(f"http://127.0.0.1:18433{path}") as answer:
                        self.assertTrue(answer.read())
                viewer.shutdown()

    def test_errors_are_one_line(self):
        for arguments in (["play", "nobody"], ["play", "rule", "--matches", "0"],
                          ["watch", "nothing.jsonl"]):
            code, text = self.run_command(*arguments)
            self.assertEqual((code, text.count("\n")), (1, 1), text)


@unittest.skipIf(rl is None, "gymnasium isn't installed")
class Training(unittest.TestCase):
    def test_gymnasium_accepts_the_environment(self):
        from gymnasium.utils.env_checker import check_env
        check_env(rl.GalacticEnv(), skip_render_check=True)

    def test_plans_only_give_orders_the_server_accepts(self):
        env = rl.GalacticEnv(["rule"], "small")
        env.action_space.seed(1)
        for seed in range(5):
            seen, _ = env.reset(seed=seed)
            over = False
            while not over:
                self.assertTrue(env.observation_space.contains(seen))
                seen, _, over, _, _ = env.step(env.action_space.sample())
                rejected = [o for o in env.state["last_orders"] if o["status"] == "rejected"]
                self.assertEqual(rejected, [])


class Speed(unittest.TestCase):
    def test_much_faster_than_real_time(self):
        started = time.perf_counter()
        ticks = play_match(["rule", "rule"], "duel")["ticks"]
        self.assertGreater(ticks / (time.perf_counter() - started), 50)     # real time is 0.2


if __name__ == "__main__":
    unittest.main()
