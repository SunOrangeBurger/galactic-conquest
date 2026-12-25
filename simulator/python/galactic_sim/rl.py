"""A Gymnasium environment for training a bot with reinforcement learning.

Every few ticks the agent looks at a short list of numbers (`observe`) and picks
one of the plans in PLANS. `orders_for` turns that plan into real orders. This
leaves a small enough problem to learn on a laptop.

Both functions take the same state and rules that the server sends, so a bot
trained here can play a real match. To give your agent more to see or do, copy
this file and change them.
"""
import heapq
import math

try:
    import gymnasium
    import numpy as np
except ImportError as error:
    raise ImportError(f"training needs one more install ({error.name}): "
                      "pip install gymnasium numpy stable-baselines3") from None

from .bots import civ_type_of, load_bot
from .game import Game, galaxy_rules
from .play import label

PLANS = ["save", "economy", "military", "population", "tech",
         "warships", "explore", "colonize", "attack", "defend"]
TICKS_PER_PLAN = 3


class GalacticEnv(gymnasium.Env):
    """One team, `learner`, against bots. Every reset is a new random map.

    The reward is the change in CivScore, in thousands, plus 1 for winning the
    match and minus 1 for falling. A team that owns an equal share of the galaxy
    has a CivScore of about 1,000.
    """
    metadata = {"render_modes": []}

    def __init__(self, opponents=("rule",), galaxy="duel", civ_type="balanced", ticks=None):
        self.opponents, self.civ_type = opponents, civ_type
        self.rules = galaxy_rules(galaxy, ticks)
        self.action_space = gymnasium.spaces.Discrete(len(PLANS))
        self.observation_space = gymnasium.spaces.Box(-1, 1, (OBSERVATION_SIZE,), np.float32)

    def reset(self, *, seed=None, options=None):
        super().reset(seed=seed)
        rivals = label(self.opponents)
        map_seed = self.np_random.bytes(8).hex()
        self.players = {team: load_bot(bot) for team, bot in zip(rivals, self.opponents)}
        types = {team: civ_type_of(decide) or "balanced" for team, decide in self.players.items()}
        self.game = Game(["learner", *rivals], seed=map_seed, rules=self.rules,
                         types={"learner": self.civ_type, **types})
        self.state = self.game.state("learner")
        return observe(self.state, self.game.rules), {}

    def step(self, action):
        game, before = self.game, self.game.score("learner")
        plan = PLANS[int(action)]
        for _ in range(TICKS_PER_PLAN):
            orders = {team: decide(game.state(team), game.rules)
                      for team, decide in self.players.items() if not game.has_fallen(team)}
            orders["learner"] = orders_for(plan, self.state, game.rules)
            game.step(orders)
            self.state = game.state("learner")
            if game.over or game.has_fallen("learner"):
                break
        fell = game.has_fallen("learner")
        won = game.over and game.standings()[0]["team"] == "learner"
        reward = (game.score("learner") - before) / 1000 + won - fell
        info = {"won": won, "score": game.score("learner")} if game.over or fell else {}
        return observe(self.state, game.rules), reward, game.over or fell, False, info


def squash(value, typical):
    """0 stays 0, `typical` becomes 0.5, and huge numbers stay below 1."""
    return value / (value + typical) if value > 0 else 0.0


def observe(state, rules):
    """What the agent sees: 27 numbers between -1 and 1."""
    you, planets, fleets = state["you"], state["planets"], state["fleets"]
    known = [p for p in planets if p["surveyed"]]
    mine = [p for p in known if p["owner"] == you["id"]]
    free = [p for p in known if p["owner"] is None]
    rival = [p for p in known if p["owner"] not in (None, you["id"])]
    war = [f for f in fleets if f["kind"] == "war"]
    strength = sum(f["strength"] for f in war)
    my_systems = {p["system"] for p in mine}
    near = [f for f in state["rival_fleets"] if f["system"] in my_systems]
    home = next((p for p in mine if p["id"] == you["homeworld"]), None)
    weakest = min((defence(p, state, rules) for p in rival), default=None)
    here = {f["system"] for f in war}
    room = you["planets_supported"] - you["planets_owned"]
    scale = rules["invest"]["scale"]
    return np.array([
        state["tick"] / state["match"]["ticks_total"],
        state["match"]["civs_alive"] / 20,
        squash(you["civ_score"], 1000),
        squash(you["credits"], 300),
        squash(you["income_per_tick"], 50),
        you["stability"] / rules["stability"]["max"],
        squash(you["planets_owned"], 10),
        math.tanh(room / 5),
        *(1 - math.exp(-you["invested"][t] / scale)
          for t in ("military", "economy", "population", "tech")),
        squash(strength, 1000),
        squash(len(war), 5),
        squash(len(fleets) - len(war), 3),
        sum(f["system"] is None for f in fleets) / max(len(fleets), 1),
        squash(len(free), 5),
        squash(sum(p["yield"] for p in free), 40),
        float(any(p["system"] in here for p in free)),
        squash(len(rival), 5),
        0.0 if weakest is None else squash(strength, weakest + 1),
        squash(sum(f["strength"] for f in near), 1000),
        squash(home["garrison"] + home.get("fortress", 0), 2000) if home else 0.0,
        float(you["status"] == "strikeback"),
        float(any(not p["surveyed"] for p in planets)),
        squash(len(frontier(state)), 3),
        squash(sum(s["charted"] for s in state["systems"]), 5),
    ], dtype=np.float32)


OBSERVATION_SIZE = 27


def orders_for(plan, state, rules):
    """Turn a plan into this tick's orders."""
    you, costs = state["you"], rules["costs"]
    credits = int(you["credits"])
    planets = [p for p in state["planets"] if p["surveyed"]]
    mine = [p for p in planets if p["owner"] == you["id"]]
    idle = [f for f in state["fleets"] if f["system"]]
    scouts = [f for f in idle if f["kind"] == "scout"]
    war = sorted((f for f in idle if f["kind"] == "war"), key=lambda f: f["strength"])
    yard = max(mine, key=lambda p: (p["id"] == you["homeworld"], p["garrison"]), default=None)
    orders = []

    def build(unit, quantity):
        if yard and quantity > 0:
            orders.append({"type": "build", "planet": yard["id"], "unit": unit,
                           "quantity": quantity})

    def move(fleet, system):
        if system != fleet["system"] and fleet.get("destination") != system:
            orders.append({"type": "move", "fleet": fleet["id"], "system": system})

    # Whatever the plan is, scouts explore the home system first.
    unknown = [p for p in state["planets"] if not p["surveyed"]]
    for scout, planet in zip([s for s in scouts if s["system"] == you["home_system"]], unknown):
        orders.append({"type": "survey", "fleet": scout["id"], "planet": planet["id"]})
        scouts.remove(scout)

    if plan in ("economy", "military", "population", "tech") and credits > 0:
        orders.append({"type": "invest", "track": plan, "amount": credits})

    elif plan == "warships":
        build("warship", credits // costs["warship"])

    elif plan == "explore":
        edge = frontier(state)
        if not any(f["kind"] == "scout" for f in state["fleets"]):
            build("scout", min(1, credits // costs["scout"]))
        for scout in scouts if not unknown else []:
            if scout["system"] in edge:
                if credits >= costs["mission"]:
                    credits -= costs["mission"]
                    orders.append({"type": "launch_mission", "fleet": scout["id"],
                                   "system": edge.pop(scout["system"])})
                continue
            reach = travel_ticks(state, scout["system"])
            near = [s for s in edge if s in reach]
            if near:
                move(scout, min(near, key=lambda s: (reach[s], s)))

    elif plan == "colonize":
        free = {p["id"]: p for p in planets if p["owner"] is None}
        if not any(f["kind"] == "war" for f in state["fleets"]):
            build("warship", min(1, credits // costs["warship"]))
        for fleet in war:
            reach = travel_ticks(state, fleet["system"])
            near = [p for p in free.values() if p["system"] in reach]
            if not near:
                continue
            best = min(near, key=lambda p: (reach[p["system"]], -p["yield"], p["id"]))
            if best["system"] != fleet["system"]:
                move(fleet, best["system"])
            elif credits >= costs["colonize"]:
                credits -= costs["colonize"]
                orders.append({"type": "colonize", "fleet": fleet["id"], "planet": best["id"]})
            del free[best["id"]]

    elif plan in ("attack", "defend"):
        rivals = [p for p in planets if p["owner"] not in (None, you["id"])]
        if plan == "defend":
            rivals = [p for p in rivals if p["id"] == you["homeworld"]]
        target = None
        if war and rivals:
            reach = travel_ticks(state, war[-1]["system"])
            rivals = [p for p in rivals if p["system"] in reach]
            target = max(rivals, default=None, key=lambda p: (
                p["yield"] / (defence(p, state, rules) + 200) / (reach[p["system"]] + 3), p["id"]))
        if target:
            power = sum(f["strength"] for f in war if f["system"] == target["system"])
            strike = power > defence(target, state, rules) * 1.1
            for fleet in war:
                if fleet["system"] != target["system"]:
                    move(fleet, target["system"])
                elif strike:
                    orders.append({"type": "attack", "fleet": fleet["id"],
                                   "planet": target["id"]})
        elif plan == "defend":
            for fleet in war:
                move(fleet, you["home_system"])
    return orders


def defence(planet, state, rules):
    """The strength it takes to beat a planet, as far as we can see."""
    guards = sum(f["strength"] for f in state["rival_fleets"]
                 if f["system"] == planet["system"] and f["owner"] == planet["owner"])
    bonus = 1 + rules["combat"]["defender_bonus_permille"] / 1000
    return (planet["garrison"] + planet.get("fortress", 0) + guards) * bonus


def frontier(state):
    """Charted systems next to an uncharted one, with the uncharted neighbour."""
    return {system["id"]: lane["to"] for system in state["systems"]
            for lane in system.get("lanes", []) if "mission_success" in lane}


def travel_ticks(state, start):
    """Ticks from `start` to every system we have a charted route to."""
    lanes = {s["id"]: s.get("lanes", []) for s in state["systems"] if s["charted"]}
    best, queue = {}, [(0, start)]
    while queue:
        ticks, system = heapq.heappop(queue)
        if system not in best:
            best[system] = ticks
            for lane in lanes.get(system, []):
                if "ticks" in lane:
                    heapq.heappush(queue, (ticks + lane["ticks"], lane["to"]))
    return best
