"""A simple rule-based opponent: settle home, spread out, attack the weak."""

import collections
import functools
import heapq

from client import play


def routes(lanes, start):
    """Ticks to every charted system from `start`."""
    best, queue = {}, [(0, start)]
    while queue:
        ticks, system = heapq.heappop(queue)
        if system in best:
            continue
        best[system] = ticks
        for lane in lanes.get(system, []):
            if "ticks" in lane and lane["to"] not in best:
                heapq.heappush(queue, (ticks + lane["ticks"], lane["to"]))
    return best


def decide(state, rules, careful=True):
    """A careless bot ignores stability, and pays for it."""
    you = state["you"]
    me, costs = you["id"], rules["costs"]
    planets = state["planets"]
    credits = you["credits"]
    actions, busy, claimed = [], set(), set()

    def order(kind, fleet, **details):
        busy.add(fleet["id"])
        actions.append({"type": kind, "fleet": fleet["id"], **details})

    lanes = {s["id"]: s.get("lanes", []) for s in state["systems"] if s["charted"]}
    routes_from = functools.cache(lambda start: routes(lanes, start))

    idle = [f for f in state["fleets"] if f["system"] and not f.get("destination")]
    scouts = [f for f in idle if f["kind"] == "scout"]
    warfleets = sorted((f for f in idle if f["kind"] == "war"), key=lambda f: -f["strength"])
    unknown = [p for p in planets if not p["surveyed"]]
    free = [p for p in planets if p["surveyed"] and p["owner"] is None]
    supported = you["planets_supported"] - you["planets_owned"] if careful else 1000

    if you["status"] == "strikeback" and not you["broadcast_used"] \
            and you["invested"]["tech"] >= rules["invest"]["broadcast"]:
        actions.append({"type": "broadcast"})

    # Keep the empire stable before anything else.
    if supported <= 1 and credits > 0:
        actions.append({"type": "invest", "track": "population", "amount": int(credits / 2) + 1})
        credits -= int(credits / 2) + 1

    # Scouts survey the home system, then chart new stars.
    for scout, planet in zip([s for s in scouts if s["system"] == you["home_system"]], unknown):
        order("survey", scout, planet=planet["id"])
    charted = {s["id"] for s in state["systems"] if s["charted"]}
    frontier = {}
    for system in state["systems"]:
        for lane in system.get("lanes", []):
            if "mission_success" in lane:
                frontier.setdefault(system["id"], lane["to"])
    settled = not any(p["system"] == you["home_system"] for p in free) or you["planets_owned"] >= 3
    if not unknown and settled:
        for scout in scouts:
            if scout["id"] in busy:
                continue
            if scout["system"] in frontier and credits >= costs["mission"]:
                order("launch_mission", scout, system=frontier.pop(scout["system"]))
                credits -= costs["mission"]
            else:
                reach = routes_from(scout["system"])
                near = [s for s in frontier if s in reach and s != scout["system"]]
                if near:
                    order("move", scout, system=min(near, key=lambda s: (reach[s], s)))

    # War fleets claim free planets here, attack weak ones, or move on.
    home_advantage = 1 + rules["combat"]["defender_bonus_permille"] / 1000
    guards = collections.Counter()
    for f in state["rival_fleets"]:
        guards[f["system"], f["owner"]] += f["strength"]
    rivals = []
    for p in planets:
        if p["surveyed"] and p["owner"] not in (None, me):
            guard = guards[p["system"], p["owner"]]
            rivals.append((home_advantage * (p["garrison"] + p.get("fortress", 0) + guard), p))
    for i, fleet in enumerate(warfleets):
        here = sorted((p for p in free if p["system"] == fleet["system"]
                       and p["id"] not in claimed), key=lambda p: -p["yield"])
        if here and credits >= costs["colonize"] and supported > 0:
            order("colonize", fleet, planet=here[0]["id"])
            claimed.add(here[0]["id"])
            credits -= costs["colonize"]
            supported -= 1
            continue
        if here and supported > 0:
            continue
        weak = [p for defence, p in rivals if defence * 1.5 < fleet["strength"]]
        prey = [p for p in weak if p["system"] == fleet["system"]]
        if prey:
            order("attack", fleet, planet=max(prey, key=lambda p: p["yield"])["id"])
            continue
        reach = routes_from(fleet["system"])
        wanted = {p["system"] for p in free if supported > 0} | {p["system"] for p in weak}
        goals = [s for s in wanted if s in reach and s in charted and s != fleet["system"]]
        if goals and (i > 0 or fleet["system"] != you["home_system"] or fleet["strength"] > 800):
            order("move", fleet, system=min(goals, key=lambda s: (reach[s], s)))

    # Spend what is left, but save up for missions and colonies.
    if frontier and scouts:
        credits -= costs["mission"]
    if free and supported > 0:
        credits -= 2 * costs["colonize"]
    holds_home = any(p["id"] == you["homeworld"] and p.get("owner") == me for p in planets)
    if holds_home and len(scouts) < 2 and not unknown and credits >= costs["scout"]:
        actions.append(
            {"type": "build", "planet": you["homeworld"], "unit": "scout", "quantity": 1})
        credits -= costs["scout"]
    if credits > 100:
        track = "economy" if you["invested"]["economy"] < 1500 else "military"
        if you["invested"][track] < 3000:
            actions.append({"type": "invest", "track": track, "amount": int(credits * 0.4)})
            credits *= 0.6
        warships = int(credits // costs["warship"])
        if holds_home and warships:
            actions.append({"type": "build", "planet": you["homeworld"],
                            "unit": "warship", "quantity": warships})
    return actions


if __name__ == "__main__":
    play(decide)
