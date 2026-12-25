"""Checks that a team has to choose its own personality. Run with:  python -m unittest"""
import contextlib
import io
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from starter_bot import main

FOLDER = Path(__file__).resolve().parent.parent
READY_MADE = sorted((FOLDER / "personalities").glob("*.toml"))


def run(*arguments):
    """Start the bot without a server. Returns whether it began to play, and what it printed."""
    printed = io.StringIO()
    with mock.patch.object(main, "play") as play, contextlib.redirect_stdout(printed):
        main.main([str(a) for a in arguments])
    return play.called, printed.getvalue()


def run_with(text, *arguments):
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "settings.toml"
        path.write_text(text, encoding="utf-8")
        return run("--settings", path, *arguments)


class OwnPersonality(unittest.TestCase):
    def test_ready_made_ones_are_refused(self):
        self.assertTrue(READY_MADE)
        for path in READY_MADE:
            with self.subTest(path.stem):
                played, printed = run("--settings", path, "--token", "secret")
                self.assertFalse(played)
                self.assertIn(path.stem, printed)

    def test_an_empty_file_counts_as_the_default(self):
        self.assertFalse(run_with("", "--token", "secret")[0])

    def test_unset_values_are_refused_even_in_practice(self):
        played, printed = run_with('[strategy]\nrisk = "choose"', "--practice", "--token", "practice-01")
        self.assertFalse(played)
        self.assertIn("risk", printed)

    def test_your_own_is_accepted(self):
        self.assertTrue(run_with("[strategy]\naggression = 0.42", "--token", "secret")[0])

    def test_a_different_civilization_alone_is_not_your_own_personality(self):
        text = (FOLDER / "personalities" / "raider.toml").read_text(encoding="utf-8")
        text = text.replace('"warlord"', '"populist"')
        self.assertFalse(run_with(text, "--token", "secret")[0])

    def test_the_civilization_must_exist(self):
        played, printed = run_with('[start]\ncivilization = "wizard"', "--token", "secret")
        self.assertFalse(played)
        self.assertIn("populist", printed)

    def test_practice_allows_ready_made_ones_with_a_practice_token_only(self):
        for path in READY_MADE:
            with self.subTest(path.stem):
                self.assertTrue(run("--practice", "--settings", path, "--token", "practice-01")[0])
                self.assertFalse(run("--practice", "--settings", path, "--token", "secret")[0])


if __name__ == "__main__":
    unittest.main()
