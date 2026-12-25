# Training simulator

Practise, test and train your bot on your own computer. It is the event's own
game engine, so the rules are the same, but matches take seconds. Every match
gets a new random map, and so will the event.

You need **Python 3.11 or newer** on Windows, Mac or Linux. ARM versions of Windows and
Linux are not supported.

## 1. Install it

Open a terminal in this folder, `simulator`. Your bot is in `starter-bot`, next to it.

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

Choose your civilization and personality in `starter-bot/settings.toml` first.
This then plays your bot against three original starter bots, and shows how often
each one won. Matches differ a lot, so **don't trust fewer than 50** when two bots
are close. Add `--seed anything` to get the same maps again after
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
list of orders. It can also choose its civilization, with a line such as
`CIV_TYPE = "explorer"`. Without one it is balanced. `examples/my_bot.py` is a
short bot to start from, and `API.md` explains every field and order.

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

## 5. Check that your bot is ready

Do this before the event, and again after every big change:

```sh
galactic-sim check ../starter-bot
galactic-sim check my_bot.py
galactic-sim check --command "node bot.js {server} {token}"
```

The last form is for a bot in any other language. The check fills in the address
and token where you write `{server}` and `{token}`.

It starts your bot the way you will on the day, then makes things go wrong: it
refuses a token, rejects orders, cuts the connection, starts a civil war and
captures your homeworld. It takes one or two minutes, longer for a slow bot, and
ends with `Ready to play!` or a list of what to fix. Add `--log check.txt` to keep
everything your bot printed.

## 6. Let the computer improve your bot

**Tune the settings (start here).** This plays hundreds of matches to find
better numbers for the starter bot, starting from the original's:

```sh
python examples/tune_settings.py ../starter-bot
```

It saves them in `tuned.toml`. Copy the ones you like into your settings.

**Reinforcement learning (advanced).** The bot learns by itself which plan to
follow: invest, build warships, explore, colonize, attack or defend. The extra
install is large, so do it on good Wi-Fi.

```sh
pip install gymnasium numpy stable-baselines3
python examples/train_rl.py
galactic-sim play examples/rl_bot.py --galaxy duel --opponent starter --matches 50
```

This bot is **only a start, and probably loses at the event if you
leave it as it is. Keep training it.** Every run of `train_rl.py` carries on from the
last one. This is what one more run did in our test, with about 5 minutes of
training each time on 4 processor cores:

| Two-team matches won, out of 200 | against `rule` | against `starter` |
| --- | --- | --- |
| After `python examples/train_rl.py` | 167 | 96 |
| Then `python examples/train_rl.py --opponents starter` | 200 | 161 |

That is the easy part. The same bot won none of 60 `small` matches against three
starter bots, and 15 more minutes of training in `small` galaxies only got it to 2. At
the event you will meet many rivals, so more training alone is not enough. Do this next:

1. **Show it more and give it better plans.** It sees only 27 numbers and has 10
   simple plans. Copy `rl.py` (`python -c "import galactic_sim.rl as r; print(r.__file__)"`
   prints where it is) and change what the bot sees (`observe`), the plans it can
   choose (`orders_for`) or its reward. Use your copy in both `train_rl.py` and
   `rl_bot.py`, and delete `model.zip` if you changed what it sees or can choose.
2. **Then train in bigger galaxies**, against several bots at once:
   `python examples/train_rl.py --galaxy small --opponents rule starter starter@raider`
3. **Train for longer**, with `--steps 1000000`. Leave it running overnight.
4. **Try another civilization.** Change `CIV_TYPE` in both files.

Keep a copy of `model.zip` before each run, because training can also make a bot worse.
Ours got worse at two-team matches while it trained in `small` ones. Always measure
with `galactic-sim play`.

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
finishes, download `student-kit`. It has `GUIDE.md`, the `starter-bot` folder and this
`simulator` folder, with an installer for each kind of computer. Do this again whenever a rule changes,
because the rules are built in.

To build it for only your computer, you need Rust:

```sh
pip install maturin
python3 simulator/build.py
pip install --no-index --find-links simulator/wheels galactic-sim
```

The engine and the match server come from `crates/`. The opponents and the map
viewer are copied from `starter-bot/`, `test-bots/` and `dashboard/`.
