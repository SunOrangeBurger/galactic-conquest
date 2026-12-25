"""Turns the server's JSON into objects that are easy to use in strategy.py.

If the game's message format ever changes, this is the only file to update.
"""
import heapq
import math
from dataclasses import dataclass, field


class Rules:
    """Costs and numbers for this match. The server's values replace these defaults."""

    def __init__(self, data=None):
        data = data or {}
        costs, combat = data.get("costs", {}), data.get("combat", {})
        invest, stability = data.get("invest", {}), data.get("stability", {})
        # In the server's names, "permille" means parts per thousand, so 250 is 25%.
        self.colonize_cost = costs.get("colonize", 150)
        self.warship_cost = costs.get("warship", 5)
        self.scout_cost = costs.get("scout", 40)
        self.mission_cost = costs.get("mission", 100)
        self.defender_bonus = 1 + combat.get("defender_bonus_permille", 2000) / 1000
        self.curve = invest.get("scale", 3000)
        self.military_bonus = invest.get("military_permille", 500) / 1000
        self.broadcast_unlock = invest.get("broadcast", 5000)
        self.free_planets = stability.get("free_planets", 8)
        self.stability_divisor = stability.get("invest_divisor", 30)
        self.population_per_yield = data.get("galaxy", {}).get("population_per_yield", 70)

    def population_investment_for(self, planets):
        """Total population investment needed to keep this many planets stable."""
        return self.stability_divisor * max(0, planets - self.free_planets) ** 2

    def military_multiplier(self, invested):
        """What military investment multiplies strength by. It starts at 1 and flattens out."""
        return 1 + self.military_bonus * (1 - math.exp(-invested / self.curve))


@dataclass
class Planet:
    id: str
    system: str
    surveyed: bool
    owner: str | None       # a civ id, "rebels", "unknown", or None if nobody owns it
    yield_: float           # credits per tick when full. Also its value as territory
    population: float
    population_limit: float
    garrison: float
    fortress: float         # extra strength a homeworld has while its first owner holds it
    is_homeworld: bool
    seen_tick: int          # when this information was last up to date

    @property
    def is_free(self):
        return self.surveyed and self.owner is None


@dataclass
class Lane:
    to: str
    ticks: float
    mission_success: float | None    # odds of a first trip, from 0 to 1


@dataclass
class System:
    id: str
    charted: bool           # we can travel there freely
    live: bool              # we can see what is happening there right now
    lanes: list = field(default_factory=list)


@dataclass
class Fleet:
    id: str | None          # None for rival fleets
    owner: str
    kind: str               # "war" or "scout"
    strength: float
    system: str | None      # None while it is between systems
    going_to: str | None    # where its journey ends, or None if it isn't on one
    arrives_tick: int | None


class World:
    """Everything your civilization knows this tick."""

    def __init__(self, state, rules=None):
        you = state["you"]
        self.rules = rules or Rules()
        self.tick = state["tick"]
        self.ticks_total = state["match"]["ticks_total"]
        self.me = you["id"]
        self.status = you["status"]
        self.credits = you["credits"]
        self.income = you["income_per_tick"]
        self.score = you["civ_score"]
        self.stability = you["stability"]
        self.planets_owned = you["planets_owned"]
        self.planets_supported = you["planets_supported"]
        self.invested = dict(you["invested"])
        self.strikeback_ends = you.get("strikeback_ends_tick")
        self.broadcast_used = you.get("broadcast_used", False)
        self.news = state.get("news", [])
        self.last_orders = state.get("last_orders", [])

        homeworld_id = you["homeworld"]
        self.planets = {p["id"]: self._planet(p, homeworld_id) for p in state["planets"]}
        self.systems = {s["id"]: self._system(s) for s in state["systems"]}
        self.fleets = [self._fleet(f, self.me) for f in state["fleets"]]
        self.rival_fleets = [self._fleet(f, None) for f in state["rival_fleets"]]
        self._rival_strength = {}   # (system, owner) -> total strength, so big wars stay fast
        for f in self.rival_fleets:
            key = (f.system, f.owner)
            self._rival_strength[key] = self._rival_strength.get(key, 0) + f.strength
        self.homeworld = self.planets.get(homeworld_id)
        self.home_system = you.get("home_system") or (self.homeworld and self.homeworld.system)
        self._distances = {}

    # --- Planets ---

    def my_planets(self):
        return [p for p in self.planets.values() if p.owner == self.me]

    def planets_in(self, system_id):
        return [p for p in self.planets.values() if p.system == system_id]

    def my_planets_in(self, system_id):
        return [p for p in self.planets_in(system_id) if p.owner == self.me]

    def my_systems(self):
        """Ids of the systems where we own at least one planet."""
        return {p.system for p in self.my_planets()}

    def free_planets(self):
        """Planets nobody owned when we last looked, in systems we can reach."""
        return [p for p in self.planets.values() if p.is_free and self.is_charted(p.system)]

    def enemy_planets(self):
        """Planets held by rivals or rebels, in systems we can reach."""
        return [p for p in self.planets.values()
                if p.owner not in (None, self.me) and self.is_charted(p.system)]

    @property
    def owns_planets_outside_home(self):
        return any(p.system != self.home_system for p in self.my_planets())

    # --- Fleets ---

    def my_warfleets(self):
        return [f for f in self.fleets if f.kind == "war"]

    def my_warfleets_in(self, system_id):
        return [f for f in self.my_warfleets() if f.system == system_id]

    def my_scouts(self):
        return [f for f in self.fleets if f.kind == "scout"]

    # --- Fighting ---

    def my_power(self, strength):
        """Fighting strength after our military investment bonus."""
        return strength * self.rules.military_multiplier(self.invested["military"])

    def garrison_strength(self, planet):
        return planet.garrison + planet.fortress

    def defence_of(self, planet):
        """The power an attacker has to beat to take a planet. A rival's own military bonus is hidden."""
        if planet.owner is None:
            return 0
        fleets = self._rival_strength.get((planet.system, planet.owner), 0)
        return (self.garrison_strength(planet) + fleets) * self.rules.defender_bonus

    @property
    def has_met_rivals(self):
        return bool(self.rival_fleets) or any(
            p.owner not in (None, self.me) for p in self.planets.values())

    # --- Losing the homeworld ---

    @property
    def in_strikeback(self):
        return self.strikeback_ends is not None

    @property
    def can_broadcast(self):
        return (self.in_strikeback and not self.broadcast_used
                and self.invested["tech"] >= self.rules.broadcast_unlock)

    # --- Travel ---

    def is_charted(self, system_id):
        return system_id in self.systems and self.systems[system_id].charted

    def travel_ticks(self, start, end):
        """Travel time through charted systems, or infinity if we know no route."""
        if start not in self._distances:
            self._distances[start] = self._distances_from(start)
        return self._distances[start].get(end, math.inf)

    def closest(self, things, system_id):
        """The planet or fleet from this list that is nearest to a system, or None."""
        return min(things, default=None,
                   key=lambda thing: self.travel_ticks(thing.system, system_id))

    def _distances_from(self, start):
        """Dijkstra's shortest path algorithm."""
        best, queue = {start: 0}, [(0, start)]
        while queue:
            distance, system_id = heapq.heappop(queue)
            if distance > best[system_id] or system_id not in self.systems:
                continue
            for lane in self.systems[system_id].lanes:
                total = distance + lane.ticks
                if self.is_charted(lane.to) and total < best.get(lane.to, math.inf):
                    best[lane.to] = total
                    heapq.heappush(queue, (total, lane.to))
        return best

    # --- Reading the JSON ---

    def _planet(self, p, homeworld_id):
        value = p.get("yield") or 0
        population = p.get("population") or 0
        owner, seen_tick = p.get("owner"), p.get("seen_tick", self.tick)
        if owner == self.me and seen_tick < self.tick:
            owner = "unknown"   # we always see our own planets, so somebody has taken this one
        return Planet(
            id=p["id"], system=p["system"], surveyed=p.get("surveyed", True),
            owner=owner, yield_=value, population=population,
            population_limit=(p.get("population_limit")
                              or max(self.rules.population_per_yield * value, population)),
            garrison=p.get("garrison") or 0, fortress=p.get("fortress") or 0,
            is_homeworld=p["id"] == homeworld_id or "fortress" in p,
            seen_tick=seen_tick)

    def _system(self, s):
        lanes = []
        for lane in s.get("lanes", []):
            ticks = lane.get("ticks")
            if ticks is None:
                low, high = lane["ticks_estimate"]
                ticks = (low + high) / 2
            lanes.append(Lane(lane["to"], ticks, lane.get("mission_success")))
        return System(s["id"], s.get("charted", False), s.get("view") == "live", lanes)

    def _fleet(self, f, owner):
        moving = f.get("in_transit") or {}
        return Fleet(f.get("id"), f.get("owner", owner), f["kind"], f.get("strength") or 0,
                     f.get("system"), f.get("destination") or moving.get("to"),
                     moving.get("arrives_tick"))
