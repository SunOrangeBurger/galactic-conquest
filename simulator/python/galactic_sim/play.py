"""Plays whole matches between bots and adds up the results."""
import json
import time
import traceback
from collections import Counter
from concurrent.futures import ProcessPoolExecutor, as_completed
from multiprocessing import get_context

from .bots import BotError, civ_type_of, load_bot, unknown_type
from .game import GALAXIES, Game, galaxy_rules


def label(bots):
    """A different team name for each bot, even when two are the same."""
    seen, names = Counter(), []
    for bot in bots:
        name = bot if isinstance(bot, str) else getattr(bot, "__name__", "bot")
        seen[name] += 1
        names.append(name if seen[name] == 1 else f"{name} #{seen[name]}")
    return names


def play_match(bots, galaxy="small", ticks=None, seed=None, rules=None, record=None, watch=None):
    """Play one match and return what happened.

    `bots` is a list of names, paths or decide(state, rules) functions. `record`
    is a file to save for the match viewer. `watch(game)` is called after every tick.
    """
    teams = label(bots)
    players = {team: load_bot(bot) for team, bot in zip(teams, bots)}
    types = {team: civ_type_of(decide) for team, decide in players.items() if civ_type_of(decide)}
    rules = rules or galaxy_rules(galaxy, ticks)
    for choice in types.values():
        if choice not in [civ_type["name"] for civ_type in rules["civ_types"]]:
            raise BotError(unknown_type(choice, rules))
    game = Game(teams, seed=seed, rules=rules, types=types)
    stats = {team: {"bot": team, "civ_type": game.civ_type(team), "crashes": 0, "error": None,
                    "rejected": Counter(), "late": 0, "slowest_ms": 0.0} for team in teams}
    recording = open(record, "w", encoding="utf-8") if record else None
    try:
        if recording:
            recording.write(f"{game.recording_map()}\n{game.recording_tick()}\n")
        while not game.over:
            playing = [team for team in teams if not game.has_fallen(team)]
            game.step({team: _ask(players[team], game, team, stats[team]) for team in playing})
            for team in playing:
                for order in game.report(team)["orders"]:
                    if order["status"] == "rejected":
                        stats[team]["rejected"][order["code"]] += 1
            if recording:
                recording.write(f"{game.recording_tick()}\n")
            if watch:
                watch(game)
    finally:
        if recording:
            recording.close()
    standings = [{**place, **stats[place["team"]]} for place in game.standings()]
    return {"seed": game.seed, "result": game.result, "ticks": game.tick - 1,
            "standings": standings}


def _ask(decide, game, team, stats):
    """One bot's orders. A crash costs it this tick, not the match."""
    state = game.state(team)
    started = time.perf_counter()
    try:
        orders = decide(state, game.rules)
        if not isinstance(orders, list):
            raise TypeError(f"decide must return a list of orders, not {type(orders).__name__}")
        json.dumps(orders)      # an order that can't be sent is a crash too
        return orders
    except Exception as error:
        stats["crashes"] += 1
        # Start the traceback inside the bot, not here.
        inside = error.__traceback__.tb_next or error.__traceback__
        text = "".join(traceback.format_exception(type(error), error, inside)).strip()
        stats["error"] = stats["error"] or f"tick {game.tick}:\n{text}"
        return []
    finally:
        ms = (time.perf_counter() - started) * 1000
        stats["slowest_ms"] = max(stats["slowest_ms"], ms)
        stats["late"] += ms > game.rules["clock"]["orders_ms"]


def play_matches(bots, matches=10, galaxy="small", ticks=None, seed=None, rules=None,
                 workers=None, progress=None):
    """Play many matches, each on a new map, and return their results in order.

    With a `seed`, the same maps come back every time, which makes a before and
    after comparison fairer. Bots given as functions can't be sent to other
    processes, so those matches run one after another.
    """
    jobs = [(bots, galaxy, ticks, f"{seed}-{i}" if seed else None, rules) for i in range(matches)]
    results = [None] * matches
    if workers == 1 or matches == 1 or not all(isinstance(bot, str) for bot in bots):
        for i, job in enumerate(jobs):
            results[i] = play_match(*job)
            if progress:
                progress(i + 1, matches)
        return results
    load = [load_bot(bot) for bot in bots]      # report a mistake before starting any process
    del load
    with ProcessPoolExecutor(workers, mp_context=get_context("spawn")) as pool:
        waiting = {pool.submit(play_match, *job): i for i, job in enumerate(jobs)}
        for done, future in enumerate(as_completed(waiting), 1):
            results[waiting[future]] = future.result()
            if progress:
                progress(done, matches)
    return results


def summarize(results):
    """One line per bot, best average rank first."""
    rows = {}
    for match in results:
        for place in match["standings"]:
            row = rows.setdefault(place["team"], {
                "bot": place["team"], "matches": 0, "wins": 0, "rank": 0, "score": 0.0,
                "planets": 0, "fell": 0, "crashes": 0, "late": 0, "slowest_ms": 0.0,
                "error": None, "rejected": Counter()})
            row["matches"] += 1
            row["wins"] += place["rank"] == 1
            row["fell"] += place["fell_on_tick"] is not None
            for field in ("rank", "score", "planets", "crashes", "late"):
                row[field] += place[field]
            row["slowest_ms"] = max(row["slowest_ms"], place["slowest_ms"])
            row["error"] = row["error"] or place["error"]
            row["rejected"] += place["rejected"]
    for row in rows.values():
        for field in ("rank", "score", "planets"):
            row[field] /= row["matches"]
    return sorted(rows.values(), key=lambda row: (row["rank"], -row["score"]))


def print_summary(rows):
    width = max(len(row["bot"]) for row in rows) + 2
    print(f"{'bot':<{width}}{'wins':>9}{'avg rank':>10}{'avg score':>11}{'avg planets':>13}"
          f"{'fell':>6}")
    for row in rows:
        wins = f"{row['wins']}/{row['matches']}"
        print(f"{row['bot']:<{width}}{wins:>9}{row['rank']:>10.2f}{row['score']:>11.0f}"
              f"{row['planets']:>13.1f}{row['fell']:>6}")
    for row in rows:
        notes = []
        if row["crashes"]:
            notes.append(f"crashed on {row['crashes']} ticks. The first was on {row['error']}")
        if row["rejected"]:
            codes = ", ".join(f"{code} x{n}" for code, n in row["rejected"].most_common(4))
            notes.append(f"had orders rejected: {codes}")
        if row["late"]:
            notes.append(f"was too slow on {row['late']} ticks, which would be missed at the event")
        for note in notes:
            print(f"\n{row['bot']} {note}")


def teams_for(bots, galaxy, teams=None, opponent="starter"):
    """Fill the empty seats of a galaxy with an opponent."""
    seats = max(teams or GALAXIES[galaxy]["teams"], len(bots))
    return list(bots) + [opponent] * (seats - len(bots))
