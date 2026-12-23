"""Looks ahead before it spends: a small Monte Carlo search on top of the starter bot.

    galactic-sim play lookahead_bot.py --matches 20

Every few ticks the bot:

1. lists the ways it could split its credits between economy, military,
   population and warships (PLANS)
2. makes a few guesses about how strong the rivals behind the fog are (GUESSES)
3. plays every plan against every guess, 100 ticks ahead, on a small copy of
   the game with simplified rules (simulate)
4. follows the plan with the best average result until the next search.

The starter bot's rules still move the fleets, scout, claim planets and defend.

To make it smarter, make the small copy more like the real game, or add plans.
"""
import itertools
import math
from dataclasses import dataclass

from galactic_sim.bots import starter_parts

world_py, strategy, settings_py, orders_py = starter_parts()

# How the starter bot's rules behave. The search replaces the investment shares.
SETTINGS = settings_py.Settings(aggression=0.45, expansion=0.7, risk=0.4, defence=0.7)

LOOK_AHEAD = 100        # ticks to simulate
STEP = 5                # ticks per step of the simulation
THINK_EVERY = 5         # ticks between searches

# Every way to split the credits into quarters: (economy, military, population, warships).
PLANS = [tuple(part / 4 for part in parts)
         for parts in itertools.product(range(5), repeat=4) if sum(parts) == 4]

# How strong the rivals near us might be, compared to our own fleet.
GUESSES = [0.6, 1.0, 1.5]

# How fighting works in the small copy. These are estimates, so try your own.
CONQUEST_SPEED = 0.06   # share of the stronger side's fleet that can take planets each tick
PLANET_PRICE = 20       # strength it takes to conquer 1 credit of income a tick

rules = None
plan = PLANS[0]


def decide(state, raw_rules):
    global rules, plan
    rules = rules or world_py.Rules(raw_rules)
    world = world_py.World(state, rules)
    if world.tick % THINK_EVERY == 1 and world.my_planets():
        plan = search(world, raw_rules)
    orders = orders_py.Orders(world)
    for rule in RULES:
        rule(world, SETTINGS, orders)
    return orders.actions


def search(world, raw_rules):
    """The plan with the best average result over all the guesses."""
    now = Position.of(world)
    return max(PLANS, key=lambda plan: sum(simulate(now, plan, guess, raw_rules)
                                           for guess in GUESSES))


def follow_plan(world, settings, orders):
    """Spend what the other rules left, the way the plan says."""
    if not world.my_planets():
        return
    budget = orders.spendable
    economy, military, population, warships = plan
    orders.invest("economy", budget * economy)
    orders.invest("military", budget * military)
    orders.invest("population", budget * population)
    orders.build_warships(strategy.shipyard(world, settings),
                          budget * warships // world.rules.warship_cost)


# The starter bot's rules, with our own way of spending instead of its two.
RULES = [rule for rule in strategy.RULES
         if rule not in (strategy.stay_stable, strategy.spend_the_rest)] + [follow_plan]


# --- The small copy of the game ---

@dataclass
class Position:
    """Our empire as a handful of totals. This is all the simulation knows."""
    worth: float            # credits a tick from our planets when they are full
    fullness: float         # how full they are, from 0 to 1
    planets: float
    free_planets: float     # planets we could claim
    average_worth: float    # of one planet
    fleet: float
    credits: float
    income: float
    economy: float          # invested so far
    military: float
    population: float
    met_rivals: bool
    ticks: int              # how far to look ahead

    @classmethod
    def of(cls, world):
        mine, free = world.my_planets(), world.free_planets()
        return cls(
            worth=sum(p.yield_ for p in mine),
            fullness=(sum(p.population for p in mine)
                      / max(1, sum(p.population_limit for p in mine))),
            planets=len(mine), free_planets=len(free),
            average_worth=sum(p.yield_ for p in mine + free) / len(mine + free),
            fleet=sum(f.strength for f in world.my_warfleets()),
            credits=world.credits, income=world.income,
            economy=world.invested["economy"], military=world.invested["military"],
            population=world.invested["population"], met_rivals=world.has_met_rivals,
            ticks=min(LOOK_AHEAD, world.ticks_total - world.tick + 1))


def simulate(now, plan, guess, raw_rules):
    """Follow a plan for a while, and return how much our planets are worth along the way."""
    costs, invest, stability = raw_rules["costs"], raw_rules["invest"], raw_rules["stability"]
    growth = raw_rules["growth"]["per_tick_permille"] / 1000
    for_economy, for_military, for_population, for_warships = plan
    worth, fullness, planets, free = now.worth, now.fullness, now.planets, now.free_planets
    fleet, credits, average = now.fleet, now.credits, now.average_worth
    economy, military, population = now.economy, now.military, now.population

    def bonus(track, invested):
        return 1 + invest[f"{track}_permille"] / 1000 * (1 - math.exp(-invested / invest["scale"]))

    # The rivals start at our size times the guess, and build half their income in warships.
    rival = guess * max(fleet, 200) * bonus("military", military)
    rival_growth = guess * now.income / 2 / costs["warship"]
    total = 0
    for _ in range(0, now.ticks, STEP):
        # Income, and claiming free planets while our empire can support more.
        credits += worth * fullness * bonus("economy", economy) * STEP
        fullness = min(1, fullness + growth * STEP)
        supported = stability["free_planets"] + math.sqrt(population / stability["invest_divisor"])
        room = supported + 2 - planets
        claimed = max(0, min(free, room, credits / costs["colonize"], 2))
        credits = max(0, credits - claimed * costs["colonize"])
        free -= claimed
        planets += claimed
        worth += claimed * average

        # Spend the rest according to the plan.
        economy += credits * for_economy
        military += credits * for_military
        population += credits * for_population
        fleet += credits * for_warships / costs["warship"]
        credits = 0

        # The stronger side slowly conquers planets from the other.
        if now.met_rivals:
            power = fleet * bonus("military", military)
            rival += rival_growth * STEP
            edge = (power - rival) / (power + rival)
            taken = CONQUEST_SPEED * STEP * edge * max(power, rival) / PLANET_PRICE
            if taken > 0:
                taken = min(taken, max(0, room) * average)
                fleet = max(0, fleet - taken * PLANET_PRICE / 2)
            taken = max(taken, -worth / 10)
            worth += taken
            planets += taken / average
        total += worth
    return worth + total * STEP / now.ticks / 2
