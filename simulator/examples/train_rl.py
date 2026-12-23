"""Train a bot with reinforcement learning. First:  pip install gymnasium numpy stable-baselines3

    python train_rl.py                      a few minutes on a laptop
    python train_rl.py --steps 1000000      longer, for a stronger bot
    galactic-sim play rl_bot.py --galaxy duel --opponent rule --matches 50

It saves model.zip, which rl_bot.py plays with. Run it again to train further.
"""
import argparse
from pathlib import Path

import torch
from stable_baselines3 import PPO
from stable_baselines3.common.env_util import make_vec_env
from stable_baselines3.common.evaluation import evaluate_policy
from stable_baselines3.common.vec_env import SubprocVecEnv

from galactic_sim.rl import GalacticEnv

MODEL = Path(__file__).with_name("model.zip")


def score(model, env):
    reward, _ = evaluate_policy(model, env, n_eval_episodes=40)
    return f"average reward {reward:.2f}"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--steps", type=int, default=200_000)
    parser.add_argument("--opponents", nargs="+", default=["rule"])
    parser.add_argument("--galaxy", default="duel")
    parser.add_argument("--processes", type=int, default=4)
    options = parser.parse_args()

    torch.set_num_threads(1)     # the matches need the other cores more
    env = make_vec_env(GalacticEnv, n_envs=options.processes, vec_env_cls=SubprocVecEnv,
                       env_kwargs={"opponents": options.opponents, "galaxy": options.galaxy})
    if MODEL.exists():
        model = PPO.load(MODEL, env=env, device="cpu")
    else:
        model = PPO("MlpPolicy", env, n_steps=512, batch_size=256, gamma=0.995, ent_coef=0.01,
                    device="cpu", verbose=1)
    print("Before:", score(model, env))
    model.learn(options.steps, reset_num_timesteps=False)
    print("After: ", score(model, env))
    model.save(MODEL)
    print(f"Saved {MODEL}")


if __name__ == "__main__":
    main()
