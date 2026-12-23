"""Breed better settings for a starter bot, the way evolution would. No machine learning
library needed.

    python evolve.py                               about 20 minutes on 4 cores
    python evolve.py ../starter-bot                use your own copy of the bot
    python evolve.py --generations 40              longer, for a better answer
    galactic-sim play starter@evolved.toml --matches 50      check the result

It starts with a population of random personalities. In every generation:

 1. Test      each one plays the same matches, on the same maps, against the same rivals.
 2. Select    the best few survive. They are tested again with their children, so
              a personality that was only lucky is soon found out.
 3. Breed     children take each number from one of two survivors.
 4. Mutate    a few of each child's numbers move a little.

tune_settings.py improves one bot step by step, so it can get stuck on the first good
idea. A population tries many ideas at once, and children can combine two of them.

The current population is in the evolve_population folder, and the winner in evolved.toml.
"""
import argparse
import random
import shutil
import tomllib
from concurrent.futures import ProcessPoolExecutor
from multiprocessing import get_context
from pathlib import Path

from tune_settings import DIALS, TRACKS, write

from galactic_sim.game import GALAXIES, new_seed
from galactic_sim.play import play_match

WINNER = Path("evolved.toml").resolve()
POPULATION = Path("evolve_population").resolve()


class Individual:
    """One personality, with the rank it got in every match so far."""

    def __init__(self, settings):
        self.settings, self.ranks = settings, []

    @property
    def average_rank(self):         # 1 is best
        return sum(self.ranks) / len(self.ranks)


def random_settings():
    return {"strategy": {name: round(random.random(), 2) for name in DIALS},
            "investment": {name: random.randint(1, 100) for name in TRACKS}}


def breed(mother, father):
    return {section: {name: random.choice([mother, father])[section][name] for name in values}
            for section, values in mother.items()}


def mutate(settings):
    """Each number has a 1 in 4 chance to move."""
    for section, top in (("strategy", 1), ("investment", 100)):
        for name, value in settings[section].items():
            if random.random() < 0.25:
                moved = value + random.gauss(0, 0.2 * top)
                settings[section][name] = round(min(max(moved, 0.01 * top), top), 2)
    return settings


def test(pool, options, population, matches):
    """Everyone plays the same maps against the same rivals, so luck plays a smaller part."""
    seats = GALAXIES[options.galaxy]["teams"] - 1
    fixtures = [(new_seed(), random.choices(options.rivals, k=seats)) for _ in range(matches)]
    waiting = []
    for number, individual in enumerate(population):
        bot = f"{options.bot}@{POPULATION / f'{number:02}.toml'}"
        write(POPULATION / f"{number:02}.toml", individual.settings)
        waiting += [(individual, bot, pool.submit(play_match, [bot, *rivals], options.galaxy,
                                                  seed=seed)) for seed, rivals in fixtures]
    for individual, bot, match in waiting:
        individual.ranks += [place["rank"] for place in match.result()["standings"]
                             if place["team"] == bot]


def show(settings):
    return "  ".join(f"{name[:4]} {value:g}" for part in settings.values()
                     for name, value in part.items())


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("bot", nargs="?", default="starter",
                        help="your starter bot folder (default: the original starter bot)")
    parser.add_argument("--generations", type=int, default=12)
    parser.add_argument("--population", type=int, default=12)
    parser.add_argument("--survivors", type=int, default=4)
    parser.add_argument("--matches", type=int, default=10, help="matches per bot, per generation")
    parser.add_argument("--final", type=int, default=60, help="matches per survivor at the end")
    parser.add_argument("--galaxy", default="small")
    parser.add_argument("--rivals", nargs="+", default=[
        "rule", "starter", "starter@raider", "starter@fortress", "starter@settler"])
    options = parser.parse_args()
    if not 2 <= options.survivors < options.population:
        parser.error("--survivors must be at least 2, and smaller than --population")
    if options.bot != "starter":
        options.bot = Path(options.bot).resolve()

    shutil.rmtree(POPULATION, ignore_errors=True)
    POPULATION.mkdir()
    population = [Individual(random_settings()) for _ in range(options.population)]
    if WINNER.exists():         # carry on from last time
        population[0].settings = tomllib.loads(WINNER.read_text(encoding="utf-8"))
    with ProcessPoolExecutor(mp_context=get_context("spawn")) as pool:
        for generation in range(1, options.generations + 1):
            test(pool, options, population, options.matches)
            population.sort(key=lambda individual: individual.average_rank)
            survivors = population[:options.survivors]
            best = survivors[0]
            print(f"generation {generation}: best average rank {best.average_rank:.2f} in "
                  f"{len(best.ranks)} matches:  {show(best.settings)}", flush=True)
            population = survivors + [
                Individual(mutate(breed(*(parent.settings for parent in
                                          random.sample(survivors, 2)))))
                for _ in range(options.population - options.survivors)]

        # One lucky generation proves little, so the survivors play a longer final.
        for individual in survivors:
            individual.ranks = []
        test(pool, options, survivors, options.final)
    best = min(survivors, key=lambda individual: individual.average_rank)
    write(WINNER, best.settings)
    print(f"\nThe winner had an average rank of {best.average_rank:.2f} in {options.final} "
          f"matches:  {show(best.settings)}\nIt is in {WINNER}")


if __name__ == "__main__":
    main()
