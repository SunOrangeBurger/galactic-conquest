"""Runs the bot: ask for the state, decide, send orders, repeat."""
import argparse
import json
import logging
import os
import time
from pathlib import Path

from .client import Client, ServerError
from .settings import SettingsError, check_own, load_settings
from .strategy import decide
from .world import Rules, World

log = logging.getLogger("bot")
FOLDER = Path(__file__).resolve().parent.parent
SUMMARY_EVERY = 12          # ticks between progress lines, about once a minute


def play(client, settings):
    """Play until the match ends or our civilization falls."""
    rules = Rules(client.rules())
    try:
        client.choose_civilization(settings.civilization)
        log.info("Connected. We play as %s. Waiting for the first tick.", settings.civilization)
    except ServerError as error:            # normal if the bot was restarted during the match
        log.info("Connected. We keep the civilization we have (%s).", error.code)
    tick, sent = None, []
    while True:
        state = client.state(after=tick)
        if state is None:                       # no new tick yet, for example during a pause
            if client.match_state() == "finished":
                log.info("The match is over.")
                return
            continue

        previous, tick = tick, state["tick"]
        started = time.monotonic()
        try:
            world = World(state, rules)
            report_rejected(world, sent if previous == tick - 1 else [])
            if previous is None or tick % SUMMARY_EVERY == 0:
                log.info(summary(world))
            if world.status == "fallen":
                log.info("Our civilization has fallen. That's the end of this match for us.")
                return
            if state["match"]["state"] == "finished":
                log.info("The match is over. %s", summary(world))
                return
            sent = decide(world, settings)
        except Exception:
            log.exception("Tick %d: something went wrong, so we sit this tick out.", tick)
            sent = []
            continue
        thinking = time.monotonic() - started
        if thinking > 2:
            log.warning("Tick %d: deciding took %.1f seconds. Orders are due 4.7 seconds "
                        "after a tick opens.", tick, thinking)
        try:
            client.send(tick, sent)
        except ServerError as error:
            log.warning("Tick %d: the server refused our orders (%s).", tick, error.code)
        except (OSError, ValueError) as error:
            log.warning("Tick %d: couldn't send our orders (%s).", tick, error)


def report_rejected(world, sent):
    """Print the orders the server turned down last tick, and why."""
    for result in world.last_orders:
        if result["status"] == "rejected":
            index = result["index"]
            order = json.dumps(sent[index]) if index < len(sent) else f"order {index}"
            log.warning("Tick %d: rejected (%s): %s", world.tick - 1, result["code"], order)


def summary(world):
    fleet = sum(f.strength for f in world.my_warfleets())
    text = (f"Tick {world.tick}/{world.ticks_total}: score {world.score:.0f}, "
            f"{world.planets_owned} planets, {world.credits:.0f} credits "
            f"(+{world.income:.0f}), fleet {fleet:.0f}, stability {world.stability:.0f}")
    if world.in_strikeback:
        text += f". HOMEWORLD LOST, retake it by tick {world.strikeback_ends}"
    return text


def try_state(path, settings):
    """Show what the bot would do for a saved state, without a server."""
    world = World(json.loads(Path(path).read_text(encoding="utf-8")))
    print(summary(world))
    for action in decide(world, settings):
        print(" ", json.dumps(action))


def main(arguments=None):
    parser = argparse.ArgumentParser(description="The Galactic Hackathon starter bot.")
    parser.add_argument("--settings", default=str(FOLDER / "settings.toml"),
                        help="settings file to use (default: settings.toml)")
    parser.add_argument("--server", default=os.environ.get("GALACTIC_SERVER", "http://localhost:8080"),
                        help="game server address (default: %(default)s)")
    parser.add_argument("--token", default=os.environ.get("GALACTIC_TOKEN"),
                        help="your team's secret token")
    parser.add_argument("--try", dest="state_file", metavar="FILE",
                        help="show the orders for a saved state, without a server")
    parser.add_argument("--practice", action="store_true",
                        help="allow a ready-made personality, in practice matches only")
    options = parser.parse_args(arguments)
    logging.basicConfig(level=logging.INFO, format="%(asctime)s  %(message)s", datefmt="%H:%M:%S")

    try:
        settings = load_settings(options.settings)
        if not options.practice:
            check_own(settings)
    except SettingsError as error:
        print(f"Problem in your settings: {error}")
        return 1
    if options.state_file:
        try_state(options.state_file, settings)
        return 0
    if not options.token:
        print("I need your team's token:  python run.py --token YOUR_TOKEN")
        return 1
    if options.practice and not options.token.startswith("practice-"):
        print("--practice only works in practice matches, where tokens start with practice-. "
              "Leave it out to play with your team's own settings.")
        return 1
    try:
        play(Client(options.server, options.token), settings)
    except KeyboardInterrupt:
        print("Stopped.")
    return 0
