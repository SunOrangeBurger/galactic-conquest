"""Find out which of your bots is best, by playing them all against each other.

    python compare_bots.py starter starter@raider rl_bot.py selfplay_bot.py
    python compare_bots.py starter starter@evolved.toml my_bot.py --galaxy small
    python compare_bots.py ... --matches 100       more matches, for a surer answer

In a duel, every bot meets every other bot. In bigger galaxies, each match has a
random mix of the bots. Every map is played twice with the starting places swapped.
"""
import argparse
import math
import random
from collections import Counter
from concurrent.futures import ProcessPoolExecutor
from itertools import combinations
from multiprocessing import get_context
from pathlib import Path

from galactic_sim.bots import load_bot
from galactic_sim.game import GALAXIES, new_seed
from galactic_sim.play import play_match


def short(bot):
    """rl_bot.py -> rl_bot, starter@some/where/evolved.toml -> evolved"""
    path = bot.rpartition("@")[2]
    return Path(path).stem if path.endswith((".py", ".toml")) else bot


def fixtures(bots, seats, matches):
    """Who plays in each match."""
    if seats == 2:
        line_ups = [pair for pair in combinations(bots, 2) for _ in range(matches // 2)]
    else:
        line_ups = [random.sample(bots, seats) for _ in range(matches // 2)]
    for line_up in line_ups:
        seed = new_seed()
        yield list(line_up), seed
        yield list(line_up)[::-1], seed


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("bots", nargs="+")
    parser.add_argument("--galaxy", default="duel", choices=GALAXIES)
    parser.add_argument("--matches", type=int, default=20,
                        help="for each pair in a duel, or in total in a bigger galaxy")
    parser.add_argument("--processes", type=int, help="default: one per processor core")
    options = parser.parse_args()
    bots = list(dict.fromkeys(options.bots))
    if len(bots) < 2:
        parser.error("name at least 2 different bots")
    for bot in bots:
        load_bot(bot)           # report a mistake before playing anything

    seats = min(GALAXIES[options.galaxy]["teams"], len(bots))
    played, won, ranks, fell, late, crashes = (Counter() for _ in range(6))
    met, above = Counter(), Counter()
    with ProcessPoolExecutor(options.processes, mp_context=get_context("spawn")) as pool:
        waiting = [pool.submit(play_match, line_up, options.galaxy, seed=seed)
                   for line_up, seed in fixtures(bots, seats, options.matches)]
        for done, future in enumerate(waiting, 1):
            standings = future.result()["standings"]
            print(f"\r{done}/{len(waiting)} matches", end="", flush=True)
            for place in standings:
                bot = place["team"]
                played[bot] += 1
                won[bot] += place["rank"] == 1
                ranks[bot] += place["rank"]
                fell[bot] += place["fell_on_tick"] is not None
                late[bot] += place["late"]
                crashes[bot] += place["crashes"]
            for better, worse in combinations(sorted(standings, key=lambda p: p["rank"]), 2):
                for one, other in ((better, worse), (worse, better)):
                    met[one["team"], other["team"]] += 1
                above[better["team"], worse["team"]] += 1

    order = sorted((bot for bot in bots if played[bot]), key=lambda bot: ranks[bot] / played[bot])
    width = max(len(short(bot)) for bot in order) + 2
    print(f"\n\n{options.galaxy}, {seats} teams in each match\n")
    print(f"{'':<{width}}{'matches':>8}{'won':>7}{'+/-':>6}{'avg rank':>10}{'fell':>6}")
    for bot in order:
        share = won[bot] / played[bot]
        # The true share is inside this margin 19 times out of 20.
        margin = 1.96 * math.sqrt(max(share * (1 - share), 0.01) / played[bot])
        print(f"{short(bot):<{width}}{played[bot]:>8}{share:>7.0%}{margin:>6.0%}"
              f"{ranks[bot] / played[bot]:>10.2f}{fell[bot]:>6}")

    print("\nHow often the bot on the left finished above the one at the top (%):\n")
    print(" " * width + "".join(f"{number:>5}" for number in range(1, len(order) + 1)))
    for number, bot in enumerate(order, 1):
        cells = (f"{100 * above[bot, other] / met[bot, other]:.0f}" if met[bot, other] else "-"
                 for other in order)
        print(f"{short(bot):<{width}}" + "".join(f"{cell:>5}" for cell in cells) + f"  {number}")
    for bot in order:
        if crashes[bot] or late[bot]:
            print(f"\n{short(bot)} crashed on {crashes[bot]} ticks and was too slow on {late[bot]}")


if __name__ == "__main__":
    main()
