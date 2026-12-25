"""Finds a bot by name or path and gets it ready to play.

A bot is anything with a function `decide(state, rules)` that returns a list of
orders. These all work as a bot's name:

    starter             the original starter bot
    starter@raider      the starter bot with one of its personalities
    rule, random, idle  simple opponents
    rule@warlord        ... with a civilization other than balanced
    my_bot.py           a file with a decide(state, rules) function
    ../starter-bot      a folder with your own copy of the starter bot
    ../starter-bot@raider   ... with a personality or settings file

A bot in a file chooses its civilization with a line such as CIV_TYPE = "warlord".
"""
import importlib
import importlib.util
import itertools
import sys
from pathlib import Path

BUNDLED = Path(__file__).resolve().parent / "bundled"
_serial = itertools.count(1)


class BotError(Exception):
    """The bot can't be loaded. The message says what to fix."""


def bundled(name):
    """A folder that build.py copied into the simulator."""
    if not (BUNDLED / name).is_dir():
        raise BotError(f"this copy of the simulator was built without {name}")
    return BUNDLED / name


def builtin_names():
    names = ["idle", "random", "rule", "starter"]
    try:
        files = sorted((bundled("starter-bot") / "personalities").glob("*.toml"))
    except BotError:
        return names[:-1]
    return names + [f"starter@{file.stem}" for file in files if file.stem != "default"]


def load_bot(name):
    """Return a fresh decide(state, rules). Nothing is shared with other copies of the bot."""
    if callable(name):
        return name
    path, _, choice = name.rpartition("@") if "@" in name else (name, "", "")
    if path == "idle":
        return _with_type(lambda state, rules: [], choice)
    if path in ("random", "rule"):
        return _from_file(bundled("test-bots") / f"{path}_bot.py", choice)
    if path == "starter":
        return _from_starter(bundled("starter-bot"), choice or "default")
    place = Path(path).expanduser().resolve()
    if place.is_file():
        return _from_file(place, choice)
    if (place / "starter_bot").is_dir():
        return _from_starter(place, choice)
    raise BotError(f"I can't find a bot called {name!r}. Use a .py file, a starter bot folder, "
                   f"or one of: {', '.join(builtin_names())}")


def civ_type_of(decide):
    """The civilization that a loaded bot chose, or None. Without a choice it gets balanced."""
    return getattr(decide, "civ_type", None)


def unknown_type(choice, rules):
    names = ", ".join(civ_type["name"] for civ_type in rules["civ_types"])
    return f"there is no civilization called {choice!r}. Choose from: {names}"


def _with_type(decide, choice):
    def bot(state, rules):
        return decide(state, rules)
    bot.civ_type = choice or None
    return bot


def _from_file(path, choice=""):
    module = _import(path, path.parent)
    if not callable(getattr(module, "decide", None)):
        raise BotError(f"{path.name} needs a function called decide(state, rules)")
    return _with_type(module.decide, choice or getattr(module, "CIV_TYPE", None))


def starter_parts(folder=None):
    """The starter bot's world, strategy, settings and orders modules, to build a bot on.

    Uses the original starter bot, or your own copy if you give its folder. The
    modules are a private copy, so changing them doesn't affect any other bot.
    """
    folder = Path(folder).expanduser().resolve() if folder else bundled("starter-bot")
    package = _import(folder / "starter_bot" / "__init__.py", folder).__name__
    return [importlib.import_module(f"{package}.{part}")
            for part in ("world", "strategy", "settings", "orders")]


def _from_starter(folder, settings):
    """Connects the starter bot's own decide(world, settings) to a game state."""
    world, strategy, options, _ = starter_parts(folder)
    files = [folder / "settings.toml"] if not settings else [
        folder / "personalities" / f"{settings}.toml", folder / settings, Path(settings)]
    file = next((f for f in files if f.is_file()), None)
    if file is None:
        raise BotError(f"I can't find the settings {settings or 'settings.toml'!r} for {folder}")
    try:
        chosen = options.load_settings(file)
    except options.SettingsError as error:
        raise BotError(f"Problem in {file}: {error}") from None
    numbers = None

    def decide(state, rules):
        nonlocal numbers
        numbers = numbers or world.Rules(rules)
        return strategy.decide(world.World(state, numbers), chosen)
    return _with_type(decide, getattr(chosen, "civilization", None))


def _import(path, folder):
    """Import a file under a new name, so that every copy has its own variables."""
    name = f"galactic_bot_{next(_serial)}"
    search = [str(path.parent)] if path.name == "__init__.py" else None
    spec = importlib.util.spec_from_file_location(name, path, submodule_search_locations=search)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    before = set(sys.modules)
    sys.path.insert(0, str(folder))     # the bot may import its own helper files
    try:
        spec.loader.exec_module(module)
    except BaseException:
        del sys.modules[name]
        raise
    finally:
        sys.path.remove(str(folder))
        if str(folder) not in sys.path:
            sys.path.append(str(folder))    # for imports inside functions
        # Two bots may both have a helpers.py, so forget the ones loaded here.
        for other in set(sys.modules) - before:
            file = getattr(sys.modules[other], "__file__", None)
            if file and Path(file).resolve().parent == folder.resolve():
                del sys.modules[other]
    return module
