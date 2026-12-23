"""The rule bot, but it never invests in its people. Expect civil wars."""

from client import play
from rule_bot import decide

if __name__ == "__main__":
    play(lambda state, rules: decide(state, rules, careful=False))
