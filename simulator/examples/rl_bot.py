"""Plays with the model that train_rl.py saved, here or in a real match.

    galactic-sim play rl_bot.py --galaxy duel --opponent rule --matches 50
    galactic-sim connect rl_bot.py --server http://ADDRESS:PORT --token YOUR_TOKEN
"""
from pathlib import Path

import torch
from stable_baselines3 import PPO

from galactic_sim.rl import PLANS, TICKS_PER_PLAN, observe, orders_for

CIV_TYPE = "balanced"       # the one it was trained with

torch.set_num_threads(1)
model = PPO.load(Path(__file__).with_name("model.zip"), device="cpu")
plan = None


def decide(state, rules):
    global plan
    if plan is None or state["tick"] % TICKS_PER_PLAN == 1:
        choice, _ = model.predict(observe(state, rules), deterministic=True)
        plan = PLANS[int(choice)]
    return orders_for(plan, state, rules)
