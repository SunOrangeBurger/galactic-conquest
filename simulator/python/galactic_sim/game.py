"""One match in memory: no server, no clock, no waiting."""
import json
import secrets

from . import _engine

# Practice galaxies change the size of the map and the length of the match, and
# nothing else. Fewer stars need a simpler shape to fit together.
_COMPACT = {"spiral_turns": 1, "core_radius_permille": 80, "maximum_lane_length": 1600,
            "home_min_lanes": 3}
GALAXIES = {
    "duel": {"teams": 2, "ticks": 300,
             "galaxy": {**_COMPACT, "systems_per_civ": 5, "arms": 2}},
    "small": {"teams": 4, "ticks": 600,
              "galaxy": {**_COMPACT, "systems_per_civ": 6, "arms": 3}},
    "event": {"teams": 8, "ticks": None, "galaxy": {}},
}


def event_rules():
    """Every number the event uses, in the form GET /rules sends."""
    return json.loads(_engine.event_rules())


def galaxy_rules(galaxy="small", ticks=None):
    """The event's rules on a practice galaxy. `ticks` changes the match length."""
    if galaxy not in GALAXIES:
        raise ValueError(f"there is no galaxy called {galaxy!r}. Choose from: {', '.join(GALAXIES)}")
    preset = GALAXIES[galaxy]
    rules = event_rules()
    rules["galaxy"].update(preset["galaxy"])
    ticks = ticks or preset["ticks"]
    if ticks:
        rules["clock"]["ticks"] = ticks
    return rules


def new_seed():
    return secrets.token_hex(8)


class Game:
    """A match you play one tick at a time.

        game = Game(["me", "rival"], galaxy="duel")
        while not game.over:
            state = game.state("me")
            game.step({"me": [{"type": "invest", "track": "economy", "amount": 10}]})
        print(game.standings())

    Every game gets a new random map. Pass a `seed` to get the same map again.
    To experiment with the numbers, change a copy of the rules and pass `rules`.
    `types` gives teams a starting type, as in {"me": "warlord"}. The others are balanced.
    """

    def __init__(self, teams, galaxy="small", ticks=None, seed=None, rules=None, types=None):
        self.teams = list(teams)
        if len(set(self.teams)) != len(self.teams) or len(self.teams) < 2:
            raise ValueError("a match needs at least 2 teams, all with different names")
        self.rules = rules or galaxy_rules(galaxy, ticks)
        self.seed = seed or new_seed()
        self._civ = {name: i for i, name in enumerate(self.teams)}
        types = {self._civ[team]: name for team, name in (types or {}).items()}
        self._engine = _engine.Engine(json.dumps(self.rules), self.teams, self.seed, types)

    @property
    def tick(self):
        """The tick that is waiting for orders. The first is 1."""
        return self._engine.tick

    @property
    def over(self):
        return self._engine.ended is not None

    @property
    def result(self):
        """Why the match ended: "full_control", "last_standing", "clock", or None."""
        return self._engine.ended

    def state(self, team):
        """Exactly what the server would send this team's bot, fog of war included."""
        return {"deadline_ms": self.rules["clock"]["orders_ms"],
                **self._engine.view(self._civ[team])}

    def step(self, orders):
        """Play one tick. `orders` maps a team to its list of orders; leave out idle teams."""
        self._engine.step({self._civ[team]: json.dumps(actions)
                           for team, actions in orders.items()})

    def report(self, team):
        """What happened to a team on the last tick, as GET /report sends it."""
        return self._engine.report(self._civ[team])

    def score(self, team):
        """CivScore. The highest wins when time runs out."""
        return self._engine.score(self._civ[team]) / 1000

    def has_fallen(self, team):
        return self._engine.fallen(self._civ[team]) is not None

    def civ_type(self, team):
        return self._engine.civ_type(self._civ[team])

    def standings(self):
        """Every team, best first."""
        return [{"rank": s["rank"], "team": s["name"], "score": s["score"] / 1000,
                 "planets": s["planets"], "fell_on_tick": s["fallen"]}
                for s in self._engine.standings()]

    def fingerprint(self):
        """A hash of the whole position. Two identical matches have the same one."""
        return self._engine.fingerprint()

    def recording_map(self):
        return self._engine.recording_map()

    def recording_tick(self):
        return self._engine.recording_tick()
