# Student guide

Your team builds one bot. It runs a civilization in a galaxy shared with every other team’s bot, and nobody can touch it once the match starts.

## Get a bot playing

The kit already contains a bot that can play a whole match. Your first job is to give it a personality and watch it play, which needs no programming.

You need Python 3.11 or newer on Windows, Mac or Linux. ARM versions of Windows and Linux don’t work. The kit has two folders, `starter-bot` and `simulator`. Keep them side by side.

### 1. Install the simulator

The simulator plays matches on your laptop with the event’s own rules. Open a terminal in the `simulator` folder. On Windows:

```sh
py -m venv venv
venv\Scripts\activate
pip install --no-index --find-links wheels galactic-sim
```

On Mac and Linux:

```sh
python3 -m venv venv
source venv/bin/activate
pip install --no-index --find-links wheels galactic-sim
```

Each time you open a new terminal, run the `activate` line again before anything else.

### 2. Choose a civilization and a personality

Open `starter-bot/settings.toml` and replace every `"choose"`. The bot refuses to run until you have. Your civilization type is a name, such as `"explorer"`, and the rest are numbers. The types and the settings are explained further down, but any reasonable guess will do for a first match.

### 3. Play some matches

```sh
galactic-sim play ../starter-bot --matches 20
```

This plays your bot against three original starter bots. The table it prints shows how many matches each bot won. If your bot crashed, was too slow or had orders rejected, it says so underneath.

### 4. Watch one

```sh
galactic-sim play ../starter-bot --record match.jsonl
galactic-sim watch match.jsonl
```

The second command opens the match in your browser, on the same map the audience sees at the event.

### 5. Connect the way you will at the event

So far the simulator has run your bot for you. At the event, your bot runs on your laptop and talks to the organizers’ server over the network. To rehearse that, start a server:

```sh
galactic-sim serve
```

Then open a second terminal in the `starter-bot` folder and join it:

```sh
python run.py --server http://127.0.0.1:8080 --token practice-01
```

On Mac and Linux, type `python3` instead of `python`. The bot prints a line of progress as it plays. At the event you use the same command, with the address and secret token the organizers give you.

## How the game works

The highest score at the end wins, and 90% of the score is the value of the planets you own. A match ends early if one civilization owns every planet or is the last one left.

The game moves in turns called **ticks**, one every 5 seconds. On each tick, every bot receives what its civilization can see and sends back orders. All orders then happen at once. The scored match is planned at 2,880 ticks, or 4 hours.

### A match from start to finish

1. **Settle home.** You start with one planet, your homeworld, and 300 credits. Send your scout to the other planets around your star, then claim them with a war fleet.
2. **Reach other stars.** Each star is linked to its neighbours by lanes. The first trip to a new star is a mission that costs 100 credits and can fail, which loses the ship. The more of your home system you own, by value, the better the odds, from 50% up to 95%. After one success, your ships can travel there freely.
3. **Grow without breaking.** You can hold 8 planets safely. Beyond that, you must invest in population, or your farthest planets will rebel.
4. **Fight.** Take planets from rivals and rebels, and protect your own.
5. **Guard your homeworld.** If you lose it, you have 30 ticks to take it back. If you fail, your civilization falls and you are out of the match.

You can only see systems where you own a planet or have a ship. Everywhere else you see what was there when you last visited, or nothing.

Major news reaches every bot, wherever it happens: homeworlds captured and retaken, civil wars and fallen civilizations. When a homeworld is captured, the news names the attacker.

### What things cost

| Item | Credits | Good to know |
| --- | --- | --- |
| Claim a free planet | 150 | Needs a war fleet of any size in the same system |
| Warships | 5 per point of strength | They appear on the next tick |
| Scout | 40 | Can’t fight or claim planets |
| Mission to a new star | 100 | Any ship can fly it |
| Investment | Any whole amount | Permanent |

Saved credits earn nothing and don’t count towards your score.

### What planets are worth

A planet’s **yield** is both its value in the score and the credits it earns per tick once it is full of people. A new colony starts 20% full and takes 40 ticks to fill up.

| Planet | Yield | How common |
| --- | --- | --- |
| Poor | 4 | 40% |
| Average | 8 | 35% |
| Rich | 14 | 20% |
| Exceptional | 24 | 5% |

Every homeworld is worth 14. The other planets in each home system add up to 28, so nobody starts next to more value than anyone else.

### The five civilization types

Your team chooses its type before the match. All five start with the same score, but with different strengths. More than one team can pick the same type.

| Type | Starting fleet | Homeworld income per tick | Homeworld population | Plays like |
| --- | --- | --- | --- | --- |
| Warlord | 2,471 | 11.0 | 2,000 | Early land grab, thin economy |
| Industrialist | 632 | 26.0 | 3,714 | Grows fast, weak early defence |
| Populist | 418 | 14.0 | 8,000 | Many people, small fleet |
| Explorer | 838 | 17.1 | 4,061 | Three scouts instead of one |
| Balanced | 1,350 | 14.0 | 3,000 | No edge, no weakness |

No type wins far more than its share. In 48 full-length test matches between starter bots, Warlords tended to rank well early and slip later, while Populists started slowly and lasted long.

The starter bot sends your choice when it connects. If you write your own connection code, send `{"type": "explorer"}` to `POST /api/v1/civ_type` before you first ask for the state. You can change it until the first tick opens. A team that never chooses plays Balanced.

### The four investments

Each credit you put in a track adds a little less than the one before. The first 3,000 credits already give about 63% of the most a track can add.

| Track | What it improves | At most |
| --- | --- | --- |
| `military` | Your strength in every fight | +50% |
| `economy` | Your income | +50% |
| `population` | How many people your planets hold, and how many planets you can keep stable | +50% people, no limit on planets |
| `tech` | Mission odds, travel speed and how far scouts see | Half the failures, 40% less travel time |

### Staying stable

Each tick, your stability falls by 2 for every planet over your limit. When you are within the limit, it recovers by 10. After 20 ticks in a row below 300, a civil war breaks out and your farthest 20% of planets break away.

| Planets you own | Population investment needed |
| --- | --- |
| Up to 8 | 0 |
| 25 | 8,670 |
| 50 | 52,920 |
| 100 | 253,920 |

Your bot can read its current limit in `planets_supported`.

### Fighting

The stronger side always wins, and there is no luck. The closer the fight, the more the winner loses: 3,000 against 1,250 leaves 2,435, but 1,300 against 1,250 leaves only 193.

- **Defenders fight at three times their strength.** A planet is defended by its garrison, which is 5% of its population, and by any fleets of its owner waiting in that system.
- **Homeworlds have a fortress** worth another 2,000. An undefended Balanced homeworld has 2,150, so an attacker with no military investment needs more than 6,450 to take it.
- **Move first, attack later.** A fleet must already be in the system when the tick starts.
- **If several teams claim the same free planet** on the same tick, their fleets fight for it. Only the winner pays.

## One turn, step by step

This is tick 2 of a real simulator match, played by a Balanced civilization. On tick 1, its scout looked at planet P53. Two of the five orders below are deliberate mistakes.

### What the bot receives

This is the part of the state that matters here. `simulator/API.md` describes the rest.

```json
{
  "tick": 2,
  "you": {"type": "balanced", "homeworld": "P81", "credits": 314, "income_per_tick": 14},
  "planets": [
    {"id": "P53",  "system": "S23", "surveyed": true, "owner": null, "yield": 6},
    {"id": "P81",  "system": "S23", "surveyed": true, "owner": "team_01", "yield": 14},
    {"id": "P110", "system": "S23", "surveyed": false},
    {"id": "P112", "system": "S23", "surveyed": false},
    {"id": "P127", "system": "S23", "surveyed": false}
  ],
  "fleets": [
    {"id": "F1", "kind": "war",   "system": "S23", "strength": 1350},
    {"id": "F2", "kind": "scout", "system": "S23"}
  ]
}
```

So the bot has 314 credits, a war fleet, a scout, one free planet it could claim and three it knows nothing about.

### What the bot sends

```json
{"tick": 2, "actions": [
  {"type": "colonize", "fleet": "F1", "planet": "P53"},
  {"type": "survey", "fleet": "F2", "planet": "P110"},
  {"type": "invest", "track": "economy", "amount": 100},
  {"type": "launch_mission", "fleet": "F1", "system": "S11"},
  {"type": "build", "planet": "P81", "unit": "warship", "quantity": 20}
]}
```

### What comes back

The game reads the orders from top to bottom and takes payment as it goes.

| Order | Result | Why | Credits left |
| --- | --- | --- | --- |
| `colonize` P53 | Accepted | F1 is there, and P53 is free and scouted | 164 |
| `survey` P110 | Accepted | Scouting is free | 164 |
| `invest` 100 | Accepted |  | 64 |
| `launch_mission` S11 | `conflicting_orders` | F1 is already claiming P53. A fleet gets one order per tick | 64 |
| `build` 20 warships | `insufficient_credits` | They cost 100, and only 64 are left | 64 |

The two rejected orders cost nothing and didn’t affect the other three. Two lessons for your bot:

- **Put the most important orders first.** If `build` had come before `invest`, the warships would have been built and the investment refused.
- **Keep track of what you have spent.** 12 warships would have fitted. The starter bot does this for you.

The mission had a second problem too. It would have been refused with `home_not_surveyed`, because every planet around your home star must be scouted before your first mission.

### How the next tick looks

|  | Tick 2 | Tick 3 | Why |
| --- | --- | --- | --- |
| Planets | 1 | 2 | P53 is yours |
| Credits | 314 | 79.2 | 64 left, plus 14 from the homeworld and 1.2 from P53, which is 20% full |
| Income per tick | 14 | 15.6 | P53 is growing, and the investment now counts |
| Mission odds | 50% | 59.7% | You own more of your home system |
| Score | 105 | 127 | Mostly the extra territory |

### What happens inside a tick

The order of events explains most surprises.

1. Orders are checked and paid for.
2. Fleets set off.
3. Battles are fought.
4. Travelling fleets move, and missions succeed or fail.
5. Claims on free planets are settled.
6. Ships ordered on the previous tick appear.
7. Lost homeworlds are checked, and civilizations that ran out of time fall.
8. Income arrives, people multiply and investments start to count.
9. Stability changes, and civil wars break out.
10. Every bot’s view and the news are updated.
11. Scores are worked out.

For example, a fleet that arrives this tick is too late for this tick’s battles, because battles come first.

## Make the bot your own

There are three ways to improve your bot. Start with the first, and go as far as your team likes.

### Change the settings

The first four go from 0 to 1 in `settings.toml`:

| Setting | Near 0 | Near 1 |
| --- | --- | --- |
| `aggression` | Attacks only when far stronger | Attacks when slightly stronger, and builds more warships |
| `expansion` | Fills up its planets before claiming more | Claims planets as fast as it can pay |
| `risk` | Settles its home system before leaving it | Tries missions at 50% odds |
| `defence` | Sends almost every fleet out | Keeps most warships at home |

The `[investment]` numbers share out your investment between the four tracks. Only the proportions matter, so 2/4/2/2 is the same as 20/40/20/20. The `personalities` folder has examples to learn from, but an exact copy of one is refused, even with a different civilization.

**Change one thing at a time, and play at least 50 matches before you believe the result.** Every match has a new map, so a few wins prove very little. Add `--seed anything` to play on the same maps before and after a change.

The simulator can also search for better numbers by itself. Run this in the `simulator` folder:

```sh
python examples/tune_settings.py ../starter-bot
```

### Write your own rules

Every decision is in `starter_bot/strategy.py`, as a list of small functions that run from top to bottom. This one builds warships near the end of the match, when investments can no longer pay off:

```python
def final_push(world, settings, orders):
    ticks_left = world.ticks_total - world.tick
    if ticks_left < 100 and world.my_planets():
        planet = shipyard(world, settings)
        orders.build_warships(planet, orders.spendable // world.rules.warship_cost)
```

Paste it above the `RULES` list, then add `final_push` to that list, just before `spend_the_rest`. The starter bot’s `README.md` lists what your rules can see and do, with more ideas to try.

### Train a bot, or build one from scratch

- **Train one.** The simulator includes a simple bot that learns by playing, using reinforcement learning. The steps are below.
- **Write one in Python.** All you need is one file with a function, `decide(state, rules)`, that returns a list of orders. Start from `simulator/examples/my_bot.py`. A line such as `CIV_TYPE = "explorer"` chooses its civilization. To play at the event, run `galactic-sim connect my_bot.py --server http://ADDRESS:PORT --token YOUR_TOKEN`.
- **Use another language.** Anything that can send web requests can play. `simulator/API.md` has every request, field and order.

To train the learning bot, run this in the `simulator` folder. The first line is a large download.

```sh
pip install gymnasium numpy stable-baselines3
python examples/train_rl.py
python examples/train_rl.py --opponents starter
```

**This bot is only a start, and will probably lose if you leave it as it is.** Each run continues from the last, so keep a copy of `examples/model.zip` before each one in case the bot gets worse.

After those two runs, more training alone helps little. In our test, the bot then won 161 of 200 two-team matches against the starter bot, but only 2 of 60 four-team matches even after extra training in the bigger galaxy. So first give it more to see and better plans to choose from, and then train it in bigger galaxies. Section 6 of `simulator/README.md` shows how.

You can use AI tools to write your code. You can also enter a bot that asks an LLM what to do during the match, at your own risk. Many LLMs take longer to answer than a tick allows, so send simple orders on time and let the LLM think in the background.

## Check that your bot is ready

Run the readiness check before the event, and again after every big change. In the `simulator` folder, use the line that fits your bot:

```sh
galactic-sim check ../starter-bot
galactic-sim check my_bot.py
galactic-sim check --command "node bot.js {server} {token}"
```

The last one is for a bot in another language. Replace `node bot.js` with whatever starts your bot, but type `{server}` and `{token}` exactly as shown. The check fills them in.

The check starts your bot the way you will at the event, then makes things go wrong. It cuts the connection, rejects orders, starts a civil war and captures your homeworld. It takes a minute or two, longer for a slow bot.

Each line starts with `PASS`, `FAIL` or `SKIP`. A bot that is ready ends like this:

```
PASS  comes back after losing the connection: took 0.5 seconds
PASS  plays on through a civil war
PASS  plays on after losing its homeworld

Ready to play!
```

If something fails, the line says what happened. Fix the first failure and run the check again. Add `--log check.txt` to save everything your bot printed.

Passing means your bot can play a whole match without breaking. It doesn’t mean it plays well.

## Every error code

A rejected order costs nothing, and your other orders still count. The starter bot prints each rejected order with its code. In your own bot, look in `last_orders` in the next state.

### When one order is rejected

| Code | What went wrong | What to do |
| --- | --- | --- |
| `insufficient_credits` | You couldn’t pay by the time the game reached this order | Subtract each cost as you add orders, and put the important ones first |
| `conflicting_orders` | That fleet already has an order this tick | Give each fleet one order per tick |
| `fleet_unavailable` | The fleet is travelling, was destroyed, isn’t yours or is the wrong kind | Use only fleets in your `fleets` list that have a `system`. Scouts survey, and war fleets colonize and attack |
| `not_visible` | You don’t know of any such planet or system | Use only ids from the current state |
| `not_owner` | You tried to build on a planet that isn’t yours | Build only where `owner` is your own id |
| `invalid_target` | The target doesn’t suit the order | Colonize only free planets, and attack only rival or rebel ones. The fleet must be in the planet’s system. Survey only planets around your home star. Don’t move a fleet to where it already is |
| `not_surveyed` | You tried to claim a home planet you haven’t scouted | Send a scout to `survey` it first |
| `home_not_surveyed` | You launched a mission too early | Survey every planet around your home star first |
| `not_charted` | You used `move` to a star you have never reached | Use `launch_mission` for the first trip |
| `already_charted` | You launched a mission to a star you have already reached | Use `move`. It is free and can’t fail |
| `no_route` | A mission target is more than one lane away, or no route you know leads there | Launch missions only to a neighbouring star |
| `unknown_action` | The order’s `type` doesn’t exist | Check the spelling |
| `invalid_field` | A value is missing or wrong | Amounts must be whole numbers of at least 1. Ids look like `"P4"`, `"S2"` and `"F1"` |
| `too_many_actions` | This is past your 200th order this tick | Send fewer orders |
| `broadcast_locked` | The broadcast needs 5,000 credits of tech investment | Invest in `tech` earlier |
| `not_in_strikeback` | You still hold your homeworld | Broadcast only after losing it |
| `already_used` | You have already used your one broadcast | Nothing to fix |

The **broadcast** is a last resort. It shows every civilization the way to your captured homeworld, in the hope that someone attacks the team that took it.

### When the whole message is refused

None of the orders in that message count. If the tick is still open, you can correct the message and send it again. The last valid message before the deadline is the one that counts.

| Code | What went wrong | What to do |
| --- | --- | --- |
| `late_submission` | The tick had already closed | Make your bot faster. If you print how long each decision takes, you will find the slow part |
| `wrong_tick` | You sent orders for a tick that hasn’t opened | Copy `tick` from the state you just received |
| `malformed_json` | The message isn’t valid JSON | Build it with a JSON library, not by joining text |
| `schema_violation` | `tick` or `actions` is missing or the wrong type | Send `{"tick": 2, "actions": []}`, with your orders inside the list |
| `unauthorized` | The token is wrong | Copy it again. It goes in the header as `Authorization: Bearer YOUR_TOKEN` |
| `rate_limited` | More than 10 requests in a second | Ask for the state once per tick. The server holds the reply until the tick opens |
| `civ_fallen` | Your civilization is out of the match | Nothing to fix. Stop sending orders |
| `unknown_type` | That civilization type doesn’t exist | Use `warlord`, `industrialist`, `populist`, `explorer` or `balanced` |
| `match_started` | It is too late to choose a type | Choose before the first tick. If you restarted during a match, ignore this and play on |
| `no_such_tick` | You asked for a report on a tick that isn’t finished | Ask for an earlier tick |

## Event day

You get one unscored practice match and an hour to improve your bot before the match that counts.

| Step | Length | What you do |
| --- | --- | --- |
| Connection check | 30 minutes | Connect your bot to the organizers’ server |
| Practice match | 30 minutes | Watch your bot play everyone else’s, for no points |
| Improvement session | 60 minutes | Study your log and change your bot |
| Scored match | About 4 hours | Hands off |

- **The practice match is five times faster.** Ticks last 1 second instead of 5, and orders are due after 0.7 seconds instead of 4.7. A slow bot may miss turns in practice that it would make in the scored match.
- **Your log is your best clue.** It shows what your bot saw, ordered and got back on every tick. It won’t tell you why you lost, so look for the moment things turned.
- **During the scored match, you can’t change anything.** The code and settings are locked.
- **If your bot crashes, restart it with nothing changed.** It misses its turns until it is back, then carries on from the current tick. You aren’t disqualified.
- **Keep your token secret.** Anyone who has it can play as you.
- **Look after your laptop.** Bring your charger, turn off sleep mode and stay on the event network.
