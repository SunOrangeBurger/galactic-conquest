"""Finds a bot by name or path and gets it ready to play.

A bot is anything with a function `decide(state, rules)` that returns a list of
orders. These all work as a bot's name:

    starter             the original starter bot
    starter@raider      the starter bot with one of its personalities
    rule, random, idle  simple opponents
    my_bot.py           a file with a decide(state, rules) function
    ../starter-bot      a folder with your own copy of the starter bot
    ../starter-bot@raider   ... with a personality or settings file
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
    if name == "idle":
        return lambda state, rules: []
    if name in ("random", "rule"):
        return _from_file(bundled("test-bots") / f"{name}_bot.py")
    path, _, settings = name.rpartition("@") if "@" in name else (name, "", "")
    if path == "starter":
        return _from_starter(bundled("starter-bot"), settings or "default")
    folder = Path(path).expanduser().resolve()
    if folder.is_file() and not settings:
        return _from_file(folder)
    if (folder / "starter_bot").is_dir():
        return _from_starter(folder, settings)
    raise BotError(f"I can't find a bot called {name!r}. Use a .py file, a starter bot folder, "
                   f"or one of: {', '.join(builtin_names())}")


def _from_file(path):
    module = _import(path, path.parent)
    if not callable(getattr(module, "decide", None)):
        raise BotError(f"{path.name} needs a function called decide(state, rules)")
    return module.decide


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
    return decide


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
