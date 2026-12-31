"""The event's match server on this computer, and a client that joins one."""
import contextlib
import gzip
import http.client
import json
import threading
import time
import traceback
import urllib.parse
import zlib
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from . import _engine
from .bots import BotError, bundled, civ_type_of, load_bot, unknown_type
from .game import galaxy_rules, new_seed
from .play import label

SPECTATOR_TOKEN = "practice-spectator"


class PracticeServer:
    """Outside teams connect over HTTP, just as at the event. The opponents do too."""

    def __init__(self, outside=1, opponents=("starter",), galaxy="small", ticks=None, seed=None,
                 port=8080, real_time=False):
        rules = galaxy_rules(galaxy, ticks)
        rules["clock"]["audience_delay_ticks"] = 0      # nobody to keep secrets from
        self.port = port
        count = outside + len(opponents)
        tokens = {f"team_{i:02}": f"practice-{i:02}" for i in range(1, count + 1)}
        self.outside_tokens = list(tokens.values())[:outside]
        names = dict(zip(list(tokens)[outside:], label(opponents)))
        players = [load_bot(bot) for bot in opponents]
        self._server = _engine.PracticeServer(
            json.dumps(rules), tokens, SPECTATOR_TOKEN, seed or new_seed(), port, real_time,
            names, str(dashboard_folder() or ""))
        for decide, token in zip(players, list(tokens.values())[outside:]):
            threading.Thread(target=_play_quietly, args=(decide, self.address, token),
                             daemon=True).start()

    @property
    def address(self):
        return f"http://127.0.0.1:{self.port}"

    @property
    def finished(self):
        return self._server.finished

    def stop(self):
        self._server.stop()


def _play_quietly(decide, address, token):
    try:
        connect(decide, address, token)
    except ConnectionError:
        pass    # the server was stopped


def connect(decide, server, token, say=lambda text: None):
    """Play a real match with a decide(state, rules) function. Returns the final standings.

    It tells the server which civilization the bot chose, if it chose one.
    """
    if "//" not in server:
        server = f"http://{server}"
    where = urllib.parse.urlsplit(server)
    kind = http.client.HTTPSConnection if where.scheme == "https" else http.client.HTTPConnection
    with contextlib.closing(kind(where.netloc, timeout=40)) as connection:
        return _play(decide, connection, server, token, say)


def _play(decide, connection, server, token, say):
    headers = {"Authorization": f"Bearer {token}", "Content-Type": "application/json",
               "Accept-Encoding": "gzip"}

    def call(method, path, body=None, attempts=1):
        for attempt in range(attempts):
            try:
                connection.request(method, f"/api/v1{path}", body and json.dumps(body), headers)
                response = connection.getresponse()
                content = response.read()
                if response.getheader("Content-Encoding") == "gzip":
                    content = gzip.decompress(content)
                if response.status not in (401, 429) and response.status < 500:
                    return response.status, json.loads(content) if content else None
                problem = {401: "the server didn't accept your token. Check it for typos",
                           429: "too many requests"}.get(response.status, "the server is busy")
            except (OSError, EOFError, zlib.error, http.client.HTTPException):
                connection.close()
                problem = "lost the server"
            if attempt + 1 < attempts:
                say(f"{problem}. Trying again")
                time.sleep(min(0.5 * 2 ** attempt, 5))
        raise ConnectionError(f"can't reach {server}")

    _, rules = call("GET", "/rules", attempts=60)
    choice = civ_type_of(decide)
    if choice:
        # A bot that restarts during a match can't change its choice, and plays on.
        status, answer = call("POST", "/civ_type", {"type": choice}, attempts=60)
        if status == 400:
            raise BotError(unknown_type(choice, rules))
    tick = 0
    while True:
        status, state = call("GET", f"/state?after={tick}", attempts=60)
        if status != 200:
            continue
        if state["match"]["state"] == "finished" or state["you"]["status"] == "fallen":
            return call("GET", "/match", attempts=10)[1].get("standings")
        tick = state["tick"]
        if tick % 12 == 1:
            you = state["you"]
            say(f"tick {tick}: score {you['civ_score']:.0f}, {you['planets_owned']} planets")
        try:
            orders = decide(state, rules)
            json.dumps(orders)      # an order that can't be sent is a crash too
        except Exception:
            say(f"your bot crashed on tick {tick}:\n{traceback.format_exc()}")
            orders = []
        try:
            status, answer = call("POST", "/actions", {"tick": tick, "actions": orders})
        except ConnectionError:
            continue    # the next tick matters more than sending this one again
        if status != 200:
            say(f"tick {tick}: the server refused the orders ({answer['error']})")


def dashboard_folder():
    try:
        return bundled("dashboard")
    except BotError:
        return None


def serve_recording(recording, port):
    """A web server for the match viewer and one recording."""
    recording, folder = Path(recording), dashboard_folder()
    if folder is None:
        raise BotError("this copy of the simulator was built without the match viewer")
    if not recording.is_file():
        raise BotError(f"I can't find the recording {recording}")

    class Handler(SimpleHTTPRequestHandler):
        # Windows can have the wrong type for .js in its registry.
        extensions_map = {**SimpleHTTPRequestHandler.extensions_map, ".js": "text/javascript"}

        def __init__(self, *args):
            super().__init__(*args, directory=str(folder))

        def translate_path(self, path):
            if urllib.parse.urlsplit(path).path == "/recording.jsonl":
                return str(recording.resolve())
            return super().translate_path(path)

        def log_message(self, *args):
            pass

    return ThreadingHTTPServer(("127.0.0.1", port), Handler)
