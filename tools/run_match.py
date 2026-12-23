#!/usr/bin/env python3
"""Runs one practice match on this computer, start to finish.

    python3 tools/run_match.py                       8 rule bots, as fast as they can play
    python3 tools/run_match.py --bots 7 --outside 1  leaves one team free for your own bot
    python3 tools/run_match.py --real-time           5-second ticks, as at the event
"""

import argparse
import pathlib
import subprocess
import sys
import time
import urllib.error
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--bots", type=int, default=8, help="how many test bots play")
    parser.add_argument("--random", type=int, default=0, help="how many of them play randomly")
    parser.add_argument("--careless", type=int, default=0,
                        help="how many of them ignore stability")
    parser.add_argument("--rules", type=pathlib.Path, default=ROOT / "config" / "rules.toml")
    parser.add_argument("--outside", type=int, default=0, help="teams left for your own bots")
    parser.add_argument("--ticks", type=int, default=2880)
    parser.add_argument("--seed", help="replay the same galaxy; random if left out")
    parser.add_argument("--port", type=int, default=8080)
    parser.add_argument("--real-time", action="store_true")
    parser.add_argument("--log", type=pathlib.Path)
    args = parser.parse_args()

    scripts = ["random_bot.py"] * args.random + ["careless_bot.py"] * args.careless
    log = args.log or ROOT / "runs" / time.strftime("match-%Y%m%d-%H%M%S.jsonl")
    host = f"127.0.0.1:{args.port}"
    subprocess.run(["cargo", "build", "--release", "--quiet"], cwd=ROOT, check=True)
    engine = ROOT / "target" / "release" / "galactic"
    command = [engine, "serve", "--practice", args.bots + args.outside, "--listen", host,
               "--rules", args.rules.resolve(),
               "--ticks", args.ticks, "--log", log.resolve(), "--start-when-ready", "--exit-at-end"]
    if args.seed:
        command += ["--seed", args.seed]
    if not args.real_time:
        command.append("--fast")

    server = subprocess.Popen([str(c) for c in command], cwd=ROOT)
    bots = []
    try:
        wait_for(server, host)
        for i in range(args.bots):
            script = scripts[i] if i < len(scripts) else "rule_bot.py"
            token = f"practice-{i + 1:02}"
            bots.append(subprocess.Popen([sys.executable, ROOT / "test-bots" / script, host, token]))
        for i in range(args.bots, args.bots + args.outside):
            print(f"waiting for your bot: http://{host} with token practice-{i + 1:02}")
        if server.wait() != 0:
            sys.exit("the server failed")
        crashed = [i + 1 for i, bot in enumerate(bots) if bot.wait(timeout=30) != 0]
        if crashed:
            sys.exit(f"these test bots crashed: {crashed}")
    finally:
        for process in [server, *bots]:
            if process.poll() is None:
                process.kill()
    subprocess.run([engine, "replay", "check", log], check=True)
    print(f"log: {log}")


def wait_for(server, host):
    for _ in range(100):
        if server.poll() is not None:
            sys.exit("the server didn't start")
        try:
            urllib.request.urlopen(f"http://{host}/api/v1/match", timeout=1)
        except urllib.error.HTTPError:
            return  # it answered, if only to ask for a token
        except OSError:
            time.sleep(0.1)
    sys.exit("the server didn't answer")


if __name__ == "__main__":
    main()
