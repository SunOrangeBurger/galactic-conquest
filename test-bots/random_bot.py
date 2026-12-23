"""Sends random orders. Any real bot should beat it easily."""

import random

from client import play


def decide(state, rules):
    planets, systems = state["planets"], state["systems"]
    actions = []
    for fleet in state["fleets"]:
        nearby = [p["id"] for p in planets if p["system"] == fleet["system"]]
        kind = random.choice(["move", "launch_mission", "survey", "colonize", "attack", "wait"])
        if kind != "wait" and nearby:
            actions.append({
                "type": kind,
                "fleet": fleet["id"],
                "planet": random.choice(nearby),
                "system": random.choice(systems)["id"],
            })
    mine = [p["id"] for p in planets if p.get("owner") == state["you"]["id"]]
    if mine:
        actions.append({
            "type": "build",
            "planet": random.choice(mine),
            "unit": random.choice(["warship", "warship", "scout"]),
            "quantity": random.randint(1, 20),
        })
    track = random.choice(["military", "economy", "population", "tech"])
    actions.append({"type": "invest", "track": track, "amount": random.randint(1, 50)})
    return actions


if __name__ == "__main__":
    play(decide)
