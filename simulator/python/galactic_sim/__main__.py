"""The galactic-sim command."""
import argparse
import sys
import time
import webbrowser
from pathlib import Path

from .bots import BotError, builtin_names, load_bot
from .check import check_bot, command_for
from .game import GALAXIES
from .play import play_match, play_matches, print_summary, summarize, teams_for
from .server import SPECTATOR_TOKEN, PracticeServer, connect, dashboard_folder, serve_recording


def main(arguments=None):
    options = parser().parse_args(arguments)
    try:
        return options.run(options)
    except (BotError, ValueError, OSError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        print("Stopped.")
        return 0


def parser():
    top = argparse.ArgumentParser(prog="galactic-sim", description="Practise, test and train "
                                  "Galactic Hackathon bots on your own computer.")
    commands = top.add_subparsers(required=True, metavar="COMMAND")

    def command(name, run, text):
        sub = commands.add_parser(name, help=text, description=text)
        sub.set_defaults(run=run)
        return sub

    def match_options(sub):
        sub.add_argument("--galaxy", choices=GALAXIES, default="small",
                         help="duel: 2 teams, small: 4 teams, event: the real size (default: small)")
        sub.add_argument("--teams", type=int, help="change the number of teams")
        sub.add_argument("--ticks", type=int, help="change the length of the match")
        sub.add_argument("--seed", help="get the same maps again. Random if left out")

    play = command("play", run_play, "Play bots against each other, as fast as they can think.")
    play.add_argument("bots", nargs="+", metavar="BOT",
                      help="a .py file, a starter bot folder, or a built-in bot")
    match_options(play)
    play.add_argument("--opponent", default="starter",
                      help="who fills the empty seats (default: starter)")
    play.add_argument("--matches", type=int, default=1, help="how many matches (default: 1)")
    play.add_argument("--workers", type=int, help="how many matches to play at once")
    play.add_argument("--record", metavar="FILE", help="save one match for `galactic-sim watch`")

    check = command("check", run_check, "Check that a bot is ready for the event. Takes 1 or 2 "
                    "minutes.")
    check.add_argument("bot", nargs="?", metavar="BOT", help="a .py file or a starter bot folder")
    check.add_argument("--command", help="how to start a bot written in any language, with "
                       "{server} and {token} where the address and token go")
    check.add_argument("--log", metavar="FILE", help="save everything the bot prints")

    serve = command("serve", run_serve, "Run the event's server here, with opponents, for a bot "
                    "that connects over the network.")
    serve.add_argument("opponents", nargs="*", metavar="OPPONENT",
                       help="built-in or your own bots (default: starter bots)")
    match_options(serve)
    serve.add_argument("--outside", type=int, default=1, help="seats for bots that connect")
    serve.add_argument("--port", type=int, default=8080)
    serve.add_argument("--real-time", action="store_true", help="5-second ticks, as at the event")

    watch = command("watch", run_watch, "Watch a match that was saved with play --record.")
    watch.add_argument("recording")
    watch.add_argument("--speed", type=float, default=20, help="times faster than the event")
    watch.add_argument("--port", type=int, default=8090)
    watch.add_argument("--no-browser", action="store_true", help="only print the address")

    join = command("connect", run_connect, "Play a real match with a bot from the simulator.")
    join.add_argument("bot", metavar="BOT")
    join.add_argument("--server", required=True, help="the address the organizers gave you")
    join.add_argument("--token", required=True, help="your team's secret token")

    command("bots", run_bots, "List the built-in bots.")
    return top


def positive(name, value):
    if value is not None and value < 1:
        raise ValueError(f"{name} must be at least 1")


def run_play(options):
    for name in ("matches", "ticks", "workers", "teams"):
        positive(f"--{name}", getattr(options, name))
    bots = teams_for(options.bots, options.galaxy, options.teams, options.opponent)
    started = time.monotonic()
    if options.record:
        if options.matches != 1:
            raise ValueError("--record saves one match, so leave out --matches")
        Path(options.record).parent.mkdir(parents=True, exist_ok=True)
        results = [play_match(bots, options.galaxy, options.ticks, options.seed,
                              record=options.record)]
    else:
        def progress(done, total):
            if sys.stderr.isatty() and total > 1:
                print(f"\r{done}/{total} matches", end="\n" if done == total else "",
                      file=sys.stderr, flush=True)
        results = play_matches(bots, options.matches, options.galaxy, options.ticks,
                               options.seed, workers=options.workers, progress=progress)
    print_summary(summarize(results))
    ticks = sum(match["ticks"] for match in results)
    print(f"\n{ticks} ticks in {time.monotonic() - started:.1f} seconds", end="")
    print(f", map seed {results[0]['seed']}" if len(results) == 1 else "")
    if options.record:
        print(f"Watch it: galactic-sim watch {options.record}")
    return 0


def run_check(options):
    if bool(options.bot) == bool(options.command):
        raise ValueError("give either a bot or a --command")
    return 0 if check_bot(command_for(options.bot, options.command),
                          say=lambda text: print(text, flush=True), log_file=options.log) else 1


def run_serve(options):
    for name in ("ticks", "teams", "outside"):
        positive(f"--{name}", getattr(options, name))
    seats = options.teams or GALAXIES[options.galaxy]["teams"]
    opponents = options.opponents or ["starter"] * max(seats - options.outside, 0)
    server = PracticeServer(options.outside, opponents, options.galaxy, options.ticks,
                            options.seed, options.port, options.real_time)
    print(f"Server: {server.address}")
    for token in server.outside_tokens:
        print(f"Waiting for your bot, with the token {token}")
    if dashboard_folder():
        print(f"Watch: {server.address}/#token={SPECTATOR_TOKEN}")
    print("Press Ctrl+C to stop.", flush=True)
    try:
        while not server.finished:
            time.sleep(0.2)
        print("The match is over. The server keeps the final result until you stop it.", flush=True)
        while True:
            time.sleep(1)
    finally:
        server.stop()


def run_watch(options):
    server = serve_recording(options.recording, options.port)
    address = (f"http://127.0.0.1:{options.port}/?replay=/recording.jsonl"
               f"&speed={options.speed:g}")
    print(f"Watch: {address}\nPress Ctrl+C to stop.", flush=True)
    if not options.no_browser:
        webbrowser.open(address)
    server.serve_forever()


def run_connect(options):
    standings = connect(load_bot(options.bot), options.server, options.token,
                        say=lambda text: print(text, flush=True))
    print("The match is over for this bot.")
    for place in standings or []:
        print(f"{place['rank']:>2}. {place['id']}")
    return 0


def run_bots(options):
    print("\n".join(builtin_names()))
    return 0


if __name__ == "__main__":
    sys.exit(main())
