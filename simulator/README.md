# Training simulator

Practise, test and train your bot on your own computer. It is the event's own
game engine, so the rules are the same, but matches take seconds. Every match
gets a new random map, and so will the event.

You need **Python 3.11 or newer** on Windows, Mac or Linux. ARM versions of Windows and
Linux are not supported.

## 1. Install it

Open a terminal in this folder.

Windows:

```sh
py -m venv venv
venv\Scripts\activate
pip install --no-index --find-links wheels galactic-sim
```

Mac and Linux:

```sh
python3 -m venv venv
source venv/bin/activate
pip install --no-index --find-links wheels galactic-sim
```

In a new terminal, run the `activate` line again first.

## 2. Test your bot

```sh
galactic-sim play ../starter-bot --matches 20
```

Choose your personality in `starter-bot/settings.toml` first. This then plays
your bot against three original starter bots, and shows how often each one won. Matches differ a lot, so **don't trust fewer than 50**
when two bots are close. Add `--seed anything` to get the same maps again after
you change something.

| To do this | Run |
| --- | --- |
| Choose the opponents | `galactic-sim play ../starter-bot rule starter@raider starter@fortress` |
| Fill every other seat with one opponent | `galactic-sim play ../starter-bot --opponent rule` |
| Try other settings | `galactic-sim play ../starter-bot@raider` or `../starter-bot@my-settings.toml` |
| Test a bot in a single file | `galactic-sim play examples/my_bot.py` |
| See the built-in bots | `galactic-sim bots` |

If your bot crashes, has orders rejected, or is too slow for the event, the
results say so.

A bot in a single file needs one function, `decide(state, rules)`, that returns a
list of orders. `examples/my_bot.py` is a short one to start from, and `API.md`
explains every field and order.

### Galaxies

| `--galaxy` | Teams | Stars | Ticks | Good for |
| --- | --- | --- | --- | --- |
| `duel` | 2 | 10 | 300 | Quick checks and RL training |
| `small` (default) | 4 | 24 | 600 | Comparing bots |
| `event` | 8 | 80 | 2,880 | A dress rehearsal |

Costs, combat and every other rule are the event's in all three. Change the size
with `--teams` and `--ticks`. Bots that win small galaxies can still struggle in
a big one, so play some `event` matches before the day.

## 3. Watch a match

```sh
galactic-sim play ../starter-bot --record match.jsonl
galactic-sim watch match.jsonl
```

The second command opens the match in your browser, on the event's big-screen map.

## 4. Rehearse the real connection

This runs the event's match server on your computer, with opponents:

```sh
galactic-sim serve
```

It prints an address and a token. Join from a second terminal, exactly as you
will on the day:

```sh
python run.py --server http://127.0.0.1:8080 --token practice-01
```

Add `--practice` if you are trying one of the ready-made personalities. This works
for bots in any language. Ticks end as soon as everyone has answered.
Add `--real-time` for the event's 5-second ticks.

A single-file bot doesn't need its own connection code. This plays it in a real
match:

```sh
galactic-sim connect my_bot.py --server http://ADDRESS:PORT --token YOUR_TOKEN
```

## 5. Let the computer improve your bot

**Tune the settings (start here).** This plays hundreds of matches to find
better numbers for the starter bot, starting from the original's:

```sh
python examples/tune_settings.py ../starter-bot
```

It saves them in `tuned.toml`. Copy the ones you like into your settings.

**Evolution.** This also looks for better settings, but with a whole population of
personalities instead of one:

```sh
python examples/evolve.py
galactic-sim play starter@evolved.toml --matches 50
```

1. **Test:** 12 random personalities play the same matches, on the same maps.
2. **Select:** the best 4 survive, and the rest are deleted.
3. **Breed:** each child takes every number from one of two survivors.
4. **Mutate:** a few of each child's numbers move a little. Then it starts again.

Tuning follows one idea step by step. Evolution tries many at once and can combine
two good ones. Luck is its main enemy: with too few matches it breeds
lucky bots, not good ones. If you have more time, raise `--matches` first.
To breed your own copy of the bot, with your own rules, add its folder:
`python examples/evolve.py ../starter-bot`.

**Reinforcement learning (advanced).** The bot learns by itself which plan to
follow: invest, build warships, explore, colonize, attack or defend. The extra
install is large, so do it on good Wi-Fi.

```sh
pip install gymnasium numpy stable-baselines3
python examples/train_rl.py
galactic-sim play examples/rl_bot.py --galaxy duel --opponent rule --matches 50
```

In our test, training took about 5 minutes on 4 processor cores. Untrained bots won
none of 60 matches against `rule`. The trained one won 71 of 100 against `rule`, and
42 of 100 against `starter`. Running the script again continues from where it
stopped.

To go further, copy `galactic_sim/rl.py` and change what the bot sees
(`observe`), the plans it can choose (`orders_for`), or its reward. Train against
several opponents, or it only learns to beat one.

**Self-play (advanced).** The same kind of network, but it practises against older
versions of itself. As it gets better, so do its opponents. It needs the same
extra install.

```sh
python examples/train_selfplay.py
galactic-sim play examples/selfplay_bot.py --galaxy duel --opponent starter --matches 50
```

After every round, the script saves a copy of the network and adds it to the
opponents. A network that only meets itself can become an expert at beating itself
and lose to everyone else, so half of its matches are against ordinary bots. Try
`--bots-share 0` to see that happen. The script prints how many of 40 matches it
wins after each round. Expect that to go up and down along the way.

## 6. Find your best bot

```sh
python examples/compare_bots.py starter starter@evolved.toml examples/selfplay_bot.py
```

Every bot plays every other bot, and each map is played twice with the starting
places swapped. The `+/-` column shows how much of a result could be luck: if two
bots are closer than that, play more `--matches`. Add `--galaxy small` or
`--galaxy event` too, because the best bot in a duel is often not the best in a crowd.

## Use it from Python

```python
from galactic_sim import Game

game = Game(["me", "rival"], galaxy="duel")
while not game.over:
    state = game.state("me")            # what the server would send you
    orders = {"me": [], "rival": []}    # put your orders here
    game.step(orders)                   # play one tick
print(game.standings())
```

`play_match` and `play_matches` run whole matches between bots.

## For organizers

On GitHub, open **Actions**, then **Simulator**, then **Run workflow**. When it
finishes, download `simulator-for-students`: this guide, the examples, and an
installer for each kind of computer. Do this again whenever a rule changes,
because the rules are built in.

To build it for only your computer, you need Rust:

```sh
pip install maturin
python3 simulator/build.py
pip install --no-index --find-links simulator/wheels galactic-sim
```

The engine and the match server come from `crates/`. The opponents and the map
viewer are copied from `starter-bot/`, `test-bots/` and `dashboard/`.
