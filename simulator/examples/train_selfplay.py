"""Train a network by letting it play against older versions of itself.
First:  pip install gymnasium numpy stable-baselines3

    python train_selfplay.py                      about 20 minutes on 4 cores
    python train_selfplay.py --steps 2000000      longer, for a stronger bot
    galactic-sim play selfplay_bot.py --galaxy duel --opponent starter --matches 50

train_rl.py always plays the same opponent, so it can only learn to beat that one.
Here the network saves a copy of itself after every round, and later rounds play
against those copies. As it improves, so do its opponents.

A network that only meets itself can become an expert at beating itself and nobody
else. So a share of the matches (--bots-share) is against ordinary bots.

It saves selfplay.npz, which selfplay_bot.py plays with. Run it again to train further.
"""
import argparse
import random
import time
from pathlib import Path

import numpy as np
import torch
from selfplay_bot import NETWORK, load_player
from stable_baselines3 import PPO
from stable_baselines3.common.env_util import make_vec_env
from stable_baselines3.common.vec_env import SubprocVecEnv

from galactic_sim.game import GALAXIES
from galactic_sim.play import play_matches, summarize
from galactic_sim.rl import GalacticEnv

FOLDER = Path(__file__).resolve().parent
MODEL = FOLDER / "selfplay.zip"         # everything PPO needs to train further
OLD_VERSIONS = FOLDER / "selfplay_old"


class SelfPlayEnv(GalacticEnv):
    """Like GalacticEnv, but every match has different opponents."""

    def __init__(self, bots, bots_share, galaxy):
        super().__init__(galaxy=galaxy)
        self.bots, self.bots_share = bots, bots_share

    def reset(self, **options):
        self.opponents = [self.pick() for _ in range(GALAXIES[self.galaxy]["teams"] - 1)]
        return super().reset(**options)

    def pick(self):
        old = sorted(OLD_VERSIONS.glob("*.npz"))
        if not old or random.random() < self.bots_share:
            return random.choice(self.bots)
        # Half of these matches use the 5 newest versions. The rest use any, so that
        # the network doesn't forget how to beat the early ones.
        path = random.choice(old[-5:] if random.random() < 0.5 else old)
        return load_player(path, explore=True)


def save(model, path):
    """Save only the part of the network that chooses plans."""
    policy = model.policy
    layers = [layer for layer in [*policy.mlp_extractor.policy_net, policy.action_net]
              if isinstance(layer, torch.nn.Linear)]
    np.savez(path, **{f"{name}{i}": values.detach().numpy() for i, layer in enumerate(layers)
                      for name, values in (("weight", layer.weight), ("bias", layer.bias))})


def wins(opponent, galaxy, matches=40):
    """How many matches the network wins, always on the same maps."""
    bots = [str(FOLDER / "selfplay_bot.py")] + [opponent] * (GALAXIES[galaxy]["teams"] - 1)
    results = play_matches(bots, matches, galaxy, seed="check")
    return next(row["wins"] for row in summarize(results) if row["bot"] == bots[0])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--steps", type=int, default=600_000)
    parser.add_argument("--rounds", type=int, default=20, help="how many old versions to save")
    parser.add_argument("--bots", nargs="+", default=["rule", "starter", "starter@raider"])
    parser.add_argument("--bots-share", type=float, default=0.5,
                        help="share of opponents that are ordinary bots, from 0 to 1")
    parser.add_argument("--galaxy", default="duel")
    parser.add_argument("--processes", type=int, default=4)
    options = parser.parse_args()

    torch.set_num_threads(1)     # the matches need the other cores more
    OLD_VERSIONS.mkdir(exist_ok=True)
    env = make_vec_env(SelfPlayEnv, n_envs=options.processes, vec_env_cls=SubprocVecEnv,
                       env_kwargs={"bots": options.bots, "bots_share": options.bots_share,
                                   "galaxy": options.galaxy})
    if MODEL.exists():
        model = PPO.load(MODEL, env=env, device="cpu")
    else:
        model = PPO("MlpPolicy", env, n_steps=512, batch_size=256, gamma=0.995, ent_coef=0.01,
                    device="cpu")
    done = len(list(OLD_VERSIONS.glob("*.npz")))
    started = time.time()
    for number in range(done + 1, done + options.rounds + 1):
        model.learn(options.steps // options.rounds, reset_num_timesteps=False)
        model.save(MODEL)
        save(model, NETWORK)
        save(model, OLD_VERSIONS / f"{number:04}.npz")
        checks = ", ".join(f"{wins(bot, options.galaxy)}/40 against {bot}" for bot in options.bots)
        print(f"round {number} ({(time.time() - started) / 60:.0f} min): won {checks}", flush=True)
    env.close()
    print(f"Saved {NETWORK}")


if __name__ == "__main__":
    main()
