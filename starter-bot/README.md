# Starter bot

A bot that plays a full match of Galactic Hackathon by itself. Your team gives it
a personality, and can then use it as the base for something smarter.

You need **Python 3.11 or newer**. There is nothing else to install.

On macOS and Linux, you may need to type `python3` instead of `python`.

## 1. Give it a personality

**The bot won't run until your team has done this.** Open `settings.toml` and
replace every `"choose"`.

First pick your starting civilization, `civilization`. All five start with the same
score, and several teams can pick the same one:

| Civilization | Starts with |
| --- | --- |
| `"warlord"` | A big fleet, but the lowest income |
| `"industrialist"` | Nearly twice the income of most, but a small fleet |
| `"populist"` | A large population, but the smallest fleet |
| `"explorer"` | Three scouts instead of one |
| `"balanced"` | A bit of everything |

The bot tells the server your choice when it connects. It can't change once the
match has started.

The next four settings go from 0 to 1:

| Setting | Near 0 | Near 1 |
| --- | --- | --- |
| `aggression` | Only attacks when far stronger | Attacks when slightly stronger, and builds more warships |
| `expansion` | Fills up its planets before claiming more | Claims planets as fast as it can pay |
| `risk` | Settles its home system before leaving it | Tries missions at 50% odds |
| `defence` | Sends almost every fleet out | Keeps most warships at home, builds more of them, and helps planets further away |

`[investment]` decides how investment credits are shared between military,
economy, population and tech. Only the proportions matter. The bot also buys
extra population investment when its empire is getting too big to stay stable,
whatever you choose here.

The `personalities` folder has five examples to learn from. An exact copy of one
is refused, so change at least one number. Changing
only the civilization doesn't count.

Then see what your bot would do in a saved moment of a match. This works without
a server:

```sh
python run.py --try examples/state.json
```

## 2. Run it

To watch it play a whole practice match on your own computer, first install the
training simulator in the `simulator` folder, next to this one. Its `README.md`
says how. Then run this, which leaves one place for your bot:

```sh
galactic-sim serve
```

It prints an address and a token. Use them in a second terminal, in this folder:

```sh
python run.py --server http://127.0.0.1:8080 --token practice-01
```

At the event, use the address and token the organizers give you:

```sh
python run.py --server http://ADDRESS:PORT --token YOUR_TOKEN
```

The bot prints a progress line about once a minute. If your connection drops, it
keeps trying to get back in. If you have to stop and restart it, it carries on
from wherever the match is. Keep your token secret: anyone who has it can play
as you.

To see how a ready-made personality plays, add `--practice`. It only works in
practice matches:

```sh
python run.py --practice --settings personalities/raider.toml --token practice-08
```

**Change one thing at a time**, and play several matches before you decide it
helped. Maps and starting civilizations differ, so one win proves very little.

## 3. Make it smarter

All the decisions are in `starter_bot/strategy.py`. Every tick, the bot runs a
list of small rules from top to bottom. Rules near the top choose fleets and
spend credits first.

To add a rule, write a function and put its name in the `RULES` list. This one
stops investing near the end of the match, when it can no longer pay off, and
builds warships instead:

```python
def final_push(world, settings, orders):
    ticks_left = world.ticks_total - world.tick
    if ticks_left < 100 and world.my_planets():
        planet = shipyard(world, settings)
        orders.build_warships(planet, orders.spendable // world.rules.warship_cost)
```

Put `final_push` just before `spend_the_rest` in the list.

A rule gets three things:

- **`world`** is what you know. Try `world.my_planets()`, `world.free_planets()`,
  `world.enemy_planets()`, `world.my_warfleets()`, `world.credits` and
  `world.travel_ticks(a, b)`. `world.py` has the rest.
- **`settings`** is your `settings.toml`, for example `settings.aggression`.
- **`orders`** is how you act: `move`, `attack`, `colonize`, `survey`,
  `launch_mission`, `build_warships`, `build_scout`, `invest` and `broadcast`.
  Each returns `False` if you can't afford it or the fleet is already busy, so
  you don't have to track that yourself.

If one of your rules crashes, the bot prints the error, skips that rule and
plays on. After a change, check that nothing broke:

```sh
python -m unittest
```

### Ideas to try, easiest first

1. Change how planets are chosen in `planet_value`. Are some worth more to you?
2. Read `world.news`. When a civilization falls, its planets are free to claim.
3. Send several fleets to one target so that they arrive together. The bot
   currently looks at each fleet on its own.
4. Notice where rivals are growing, and keep warships near that border.
5. Let an LLM adjust the settings every minute or so, while the rules keep
   handling each tick. Do this in the background: orders are due 4.7 seconds
   after a tick opens, and an LLM is often slower than that.

### Replacing the brain completely

`decide(world, settings)` in `strategy.py` returns the list of orders for one
tick. Replace what is inside it with a trained model or anything else, and the
rest of the bot still handles the connection.

## What is in each file

| File | Job | Should you change it? |
| --- | --- | --- |
| `settings.toml` | Personality | Yes, start here |
| `starter_bot/strategy.py` | Decisions | Yes |
| `starter_bot/world.py` | Makes the game state easy to use | If you want new helpers |
| `starter_bot/orders.py` | Checks and collects orders | Rarely |
| `starter_bot/client.py`, `main.py` | Connection and main loop | No |
| `starter_bot/settings.py` | Reads the settings file | Only to add your own setting |

## When an order is rejected

The bot prints the order and a code. A rejected order costs nothing and doesn't
affect your other orders.

| Code | What went wrong |
| --- | --- |
| `insufficient_credits` | You couldn't afford it by the time the server reached it in your list |
| `fleet_unavailable` | The fleet is travelling, was destroyed, isn't yours, or is the wrong kind |
| `conflicting_orders` | Two orders clash, for example two for the same fleet |
| `not_owner` | You don't own that planet |
| `not_visible` | You can't see that target, or it doesn't exist |
| `invalid_target` | The wrong kind of target, such as a planet in another system or one that is already owned |
| `not_surveyed` | Scout the planet before colonizing it |
| `home_not_surveyed` | Scout every planet around your home star before launching missions |
| `not_charted` | You can't move there yet. Launch a mission first |
| `already_charted` | You have been there already, so use `move` |
| `no_route` | No known route leads there, or it is more than one lane away for a mission |
| `unknown_action`, `invalid_field` | The order has a mistake in its name or values |
| `too_many_actions` | You sent more than 200 orders |
| `broadcast_locked` | The broadcast needs more tech investment |
| `not_in_strikeback` | You can only broadcast after losing your homeworld |
| `already_used` | You have already used your one broadcast |

If the server refuses the whole message, the code is one of these:

| Code | What went wrong |
| --- | --- |
| `late_submission` | Your orders arrived too late, so your code may be too slow |
| `wrong_tick` | You sent orders for a tick that hasn't opened yet |
| `malformed_json`, `schema_violation` | The message isn't in the right format |
| `unauthorized` | Your token is wrong |
| `rate_limited` | You sent more than 10 requests in a second |
| `match_started` | It is too late to choose a civilization. Normal after a restart |
| `unknown_type` | There is no civilization with that name |
| `civ_fallen` | Your civilization is out of the match |
