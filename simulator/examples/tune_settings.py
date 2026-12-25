"""Find better settings for a starter bot by playing hundreds of matches. No machine learning
library needed.

    python tune_settings.py ../starter-bot                       a few minutes
    python tune_settings.py ../starter-bot --rounds 100          longer, for a better answer
    galactic-sim play ../starter-bot@tuned.toml --matches 50     check the result

Each round changes the best settings a little and plays old and new on the same
maps, against the same opponents. The new ones stay only if they rank higher.
"""
import argparse
import json
import random
import tomllib
from pathlib import Path

from galactic_sim.game import new_seed
from galactic_sim.play import play_matches, summarize

DIALS = ("aggression", "expansion", "risk", "defence")
TRACKS = ("military", "economy", "population", "tech")


def write(path, settings):
    lines = []
    for section, values in settings.items():
        lines += [f"[{section}]", *(f"{name} = {json.dumps(value)}" for name, value in values.items()), ""]
    path.write_text("\n".join(lines), encoding="utf-8")


def change(settings):
    """Move two of the numbers by a random amount."""
    new = {section: dict(values) for section, values in settings.items()}
    for name in random.sample(DIALS + TRACKS, 2):
        section, top = ("strategy", 1) if name in DIALS else ("investment", 100)
        value = new[section][name] + random.gauss(0, 0.25 * top)
        new[section][name] = round(min(max(value, 0), top), 2)
    if not any(new["investment"].values()):
        return change(settings)
    return new


def average_rank(bot, path, options, seed):
    bots = [f"{bot}@{path}", *options.opponents]
    results = play_matches(bots, options.matches, options.galaxy, seed=seed)
    return next(row["rank"] for row in summarize(results) if row["bot"] == bots[0])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("bot", help="your starter bot folder")
    parser.add_argument("--start", help="settings file to begin from (default: the original bot's)")
    parser.add_argument("--rounds", type=int, default=20)
    parser.add_argument("--matches", type=int, default=24, help="matches per round, for each side")
    parser.add_argument("--galaxy", default="small")
    parser.add_argument("--opponents", nargs="+", default=["rule", "starter", "starter@raider"])
    options = parser.parse_args()

    folder = Path(options.bot).resolve()
    start = Path(options.start) if options.start else folder / "personalities" / "default.toml"
    best = tomllib.loads(start.read_text(encoding="utf-8"))
    tuned, attempt = Path("tuned.toml").resolve(), Path("attempt.toml").resolve()
    write(tuned, best)
    for round_number in range(1, options.rounds + 1):
        new, seed = change(best), new_seed()
        write(attempt, new)
        old_rank = average_rank(folder, tuned, options, seed)
        new_rank = average_rank(folder, attempt, options, seed)
        better = new_rank < old_rank
        print(f"round {round_number}: average rank {old_rank:.2f} before, {new_rank:.2f} after"
              f"{'  <- kept' if better else ''}", flush=True)
        if better:
            best = new
            write(tuned, best)
    attempt.unlink(missing_ok=True)
    print(f"\nThe best settings are in {tuned}")


if __name__ == "__main__":
    main()
