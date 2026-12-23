"""Plays with the network that train_selfplay.py saved, here or in a real match.

    galactic-sim play selfplay_bot.py --galaxy duel --opponent starter --matches 50
    galactic-sim connect selfplay_bot.py --server http://ADDRESS:PORT --token YOUR_TOKEN

It needs numpy and gymnasium, but not PyTorch, so it starts quickly.
"""
from pathlib import Path

import numpy as np

from galactic_sim.rl import PLANS, TICKS_PER_PLAN, observe, orders_for

NETWORK = Path(__file__).with_name("selfplay.npz")


def load_player(path, explore=False):
    """Turn a saved network into a decide(state, rules) function.

    With `explore`, it picks each plan as often as the network likes it, instead of
    always taking its favourite. That makes a less predictable training partner.
    """
    with np.load(path) as file:
        layers = [(file[f"weight{i}"], file[f"bias{i}"]) for i in range(len(file.files) // 2)]
    random = np.random.default_rng()
    plan = None

    def decide(state, rules):
        nonlocal plan
        if plan is None or state["tick"] % TICKS_PER_PLAN == 1:
            numbers = observe(state, rules)
            for weight, bias in layers[:-1]:
                numbers = np.tanh(weight @ numbers + bias)
            weight, bias = layers[-1]
            liking = weight @ numbers + bias        # one number for each plan
            if explore:
                liking = liking + random.gumbel(size=len(liking))
            plan = PLANS[int(np.argmax(liking))]
        return orders_for(plan, state, rules)
    return decide


_player = None


def decide(state, rules):
    global _player
    _player = _player or load_player(NETWORK)
    return _player(state, rules)
