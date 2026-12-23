"""Loads settings.toml and explains any mistake in it."""
import math
import tomllib
from dataclasses import dataclass

DIALS = ("aggression", "expansion", "risk", "defence")
TRACKS = ("military", "economy", "population", "tech")


class SettingsError(Exception):
    """Something in the settings file needs fixing."""


@dataclass(frozen=True)
class Settings:
    aggression: float = 0.5
    expansion: float = 0.7
    risk: float = 0.5
    defence: float = 0.3
    # Shares that add up to 1, for example {"military": 0.2, "economy": 0.45, ...}
    investment: dict = None

    def __post_init__(self):
        if self.investment is None:
            object.__setattr__(self, "investment",
                               {"military": 0.2, "economy": 0.45, "population": 0.15, "tech": 0.2})


def _number(section, name, value):
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value):
        raise SettingsError(f"{name} in [{section}] must be a number, but it is {value!r}.")
    return float(value)


def _check_names(section, table, allowed):
    if not isinstance(table, dict):
        raise SettingsError(f"[{section}] must be a section with one setting per line.")
    for name in table:
        if name not in allowed:
            raise SettingsError(f"[{section}] has no setting called {name!r}. "
                                f"Choose from: {', '.join(allowed)}.")


def parse_settings(data):
    """Turn the contents of a settings file into Settings. Missing values use the defaults."""
    _check_names("top level", data, ("strategy", "investment"))
    strategy, mix = data.get("strategy", {}), data.get("investment", {})
    _check_names("strategy", strategy, DIALS)
    _check_names("investment", mix, TRACKS)

    dials = {name: _number("strategy", name, value) for name, value in strategy.items()}
    for name, value in dials.items():
        if not 0 <= value <= 1:
            raise SettingsError(f"{name} must be between 0 and 1, but it is {value:g}.")

    if not mix:
        return Settings(**dials)
    shares = {track: _number("investment", track, mix.get(track, 0)) for track in TRACKS}
    if min(shares.values()) < 0:
        raise SettingsError("Investment shares can't be negative.")
    total = sum(shares.values())
    if total <= 0:
        raise SettingsError("At least one investment share must be above 0.")
    return Settings(**dials, investment={track: share / total for track, share in shares.items()})


def load_settings(path):
    try:
        with open(path, "rb") as file:
            data = tomllib.load(file)
    except FileNotFoundError:
        raise SettingsError(f"I can't find the settings file {path}.") from None
    except (tomllib.TOMLDecodeError, UnicodeDecodeError) as error:
        raise SettingsError(f"{path} isn't valid: {error}") from None
    return parse_settings(data)
