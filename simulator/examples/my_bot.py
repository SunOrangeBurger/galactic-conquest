"""The smallest useful bot. Try it:  galactic-sim play my_bot.py --galaxy duel

decide() gets the same state and rules as the event's server sends, and returns a
list of orders. docs/API.md explains every field and order.
"""

# Your starting civilization. rules["civ_types"] lists them all.
CIV_TYPE = "explorer"


def decide(state, rules):
    you = state["you"]
    credits = you["credits"]
    orders = []

    # Send scouts to look at planets we know nothing about.
    unknown = [p for p in state["planets"] if not p["surveyed"]]
    scouts = [f for f in state["fleets"] if f["kind"] == "scout" and f["system"]]
    for scout, planet in zip(scouts, unknown):
        orders.append({"type": "survey", "fleet": scout["id"], "planet": planet["id"]})

    # Claim a free planet where we have a war fleet.
    free = [p for p in state["planets"] if p["surveyed"] and p["owner"] is None]
    for fleet in state["fleets"]:
        here = [p for p in free if p["system"] == fleet["system"]]
        if fleet["kind"] == "war" and here and credits >= rules["costs"]["colonize"]:
            best = max(here, key=lambda p: p["yield"])
            orders.append({"type": "colonize", "fleet": fleet["id"], "planet": best["id"]})
            free.remove(best)
            credits -= rules["costs"]["colonize"]

    # Once there is nothing left to claim, invest.
    if not free and credits >= 1:
        orders.append({"type": "invest", "track": "economy", "amount": int(credits)})
    return orders
