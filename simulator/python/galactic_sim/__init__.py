"""Practise, test and train Galactic Hackathon bots on your own computer.

    from galactic_sim import Game, play_match

The game inside is the event's own engine, so the rules are the same.
"""
from .game import GALAXIES, Game, event_rules
from .play import play_match, play_matches

__all__ = ["GALAXIES", "Game", "event_rules", "play_match", "play_matches"]
