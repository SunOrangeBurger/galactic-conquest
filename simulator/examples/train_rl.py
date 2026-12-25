"""Train a bot with reinforcement learning. First:  pip install gymnasium numpy stable-baselines3

    python train_rl.py                          about 5 minutes on a laptop
    python train_rl.py --opponents starter      then train on, against a harder opponent
    galactic-sim play rl_bot.py --galaxy duel --opponent starter --matches 50

It saves model.zip, which rl_bot.py plays with. Every run continues from the last
one, so the bot keeps improving. Delete model.zip to start again.
"""
import argparse
from pathlib import Path

import torch
from stable_baselines3 import PPO
from stable_baselines3.common.env_util import make_vec_env
from stable_baselines3.common.vec_env import SubprocVecEnv

from galactic_sim import play_matches
from galactic_sim.rl import GalacticEnv

FOLDER = Path(__file__).resolve().parent
MODEL = FOLDER / "model.zip"
CIV_TYPE = "balanced"       # change it in rl_bot.py too

NEXT_STEPS = """
This is only a start. Your bot will get much better if you keep going:
  1. Train on. Run this again with --opponents starter, or --steps 1000000.
  2. Train against several bots in turn, such as starter@raider, or it only
     learns to beat one.
  3. Show it more, or give it better plans. Copy galactic_sim/rl.py and change
     observe() and orders_for(). This is where the biggest gains are.
  4. Train in a bigger galaxy with --galaxy small and 3 opponents. The event has
     many teams, not one rival."""


def wins(opponent, matches=50):
    results = play_matches([str(FOLDER / "rl_bot.py"), opponent], matches, "duel")
    won = sum(match["standings"][0]["team"].endswith("rl_bot.py") for match in results)
    return f"{won} of {matches} against {opponent}"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--steps", type=int, default=200_000)
    parser.add_argument("--opponents", nargs="+", default=["rule"])
    parser.add_argument("--galaxy", default="duel")
    parser.add_argument("--processes", type=int, default=4)
    options = parser.parse_args()

    torch.set_num_threads(1)     # the matches need the other cores more
    env = make_vec_env(GalacticEnv, n_envs=options.processes, vec_env_cls=SubprocVecEnv,
                       env_kwargs={"opponents": options.opponents, "galaxy": options.galaxy,
                                   "civ_type": CIV_TYPE})
    if MODEL.exists():
        print(f"Training {MODEL.name} further")
        model = PPO.load(MODEL, env=env, device="cpu")
    else:
        model = PPO("MlpPolicy", env, n_steps=512, batch_size=256, gamma=0.995, ent_coef=0.01,
                    device="cpu", verbose=1)
    model.learn(options.steps, reset_num_timesteps=False)
    model.save(MODEL)
    env.close()
    print(f"\nSaved {MODEL}\nIt now wins {wins('rule')}, and {wins('starter')}.")
    print(NEXT_STEPS)


if __name__ == "__main__":
    main()
