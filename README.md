# Galactic Hackathon

Teams write agents that compete to conquer a simulated galaxy. This is the game
engine. The rules are in the [game design and build
spec](https://claude.ai/artifact/T3BiZnbLFqjp4JP8cmcVSG), and every number is in
[`config/rules.toml`](config/rules.toml).

## Run a match

You need [Rust](https://rustup.rs) and Python 3.

```sh
python3 tools/run_match.py                       # 8 test bots, as fast as they can play
python3 tools/run_match.py --bots 7 --outside 1  # leaves a team free for your own bot
python3 tools/run_match.py --real-time           # 5-second ticks, as at the event
```

Every match writes a log to `runs/`. The log holds the seed, the rules and all
orders, so the match can be played again exactly:

```sh
galactic=target/release/galactic
$galactic replay check runs/match.jsonl               # verify it, and show the standings
$galactic replay state runs/match.jsonl team_01 40    # what one agent saw on tick 40
$galactic replay record runs/match.jsonl feed.jsonl   # the dashboard's feed, as a file
$galactic replay teams runs/match.jsonl runs/teams    # one log per team, safe to hand out
```

A team's log has one line per tick, with the `state` its bot received, the orders it
`sent` and the `report` on them. It shows nothing the bot wasn't told itself.

For a real match, list the teams and their tokens in a JSON file with the fields
`admin_token`, `spectator_token` and `teams` (team id to token), and
optionally `names` (team id to the name on the big screen). Then run
`galactic serve --teams teams.json --listen 0.0.0.0:8080 --log runs/final.jsonl`.
It waits for `POST /api/v1/admin/resume` before the first tick. Keep the log
private during a match, because it contains the seed. Never start an event token
with `practice-`, which is reserved for practice matches. The server refuses it.

For the 30-minute practice match, add `--tick-ms 1000 --ticks 1800`. At one second
per tick, bots have 0.7 seconds to send their orders. A bot that takes longer
misses ticks, and its fleets carry on with earlier moves.

If the server stops during a match, run the same command again with `--resume`
added. It replays the log and waits, paused, on the tick that was open. Once the
bots have connected again, send `POST /api/v1/admin/resume` to go on. At most the
orders of that one tick are lost, and bots can send them again.

## What is where

| Folder | What it does |
| --- | --- |
| `crates/contract` | Message formats and error codes |
| `crates/sim` | The game: map, rules, combat, fog and scoring. No clock, network or floating point |
| `crates/server` | The API, tick timing, match logs and replays |
| `config` | Every game number |
| `test-bots` | Simple opponents, for testing the engine |
| `simulator` | [The training simulator](simulator/README.md) that students install |
| `tools` | Scripts for running matches |
| `docs` | [The API](docs/API.md), with example messages |

## Check a change

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```
