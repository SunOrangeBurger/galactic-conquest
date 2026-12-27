"""The readiness check: does this bot survive everything a match can throw at it?

The bot runs as its own program and connects over the network, as at the event.
Between it and the event's server sits a gate that writes down what the bot sends
and causes trouble on purpose, such as refused tokens and lost connections.
"""
import contextlib
import gzip
import http.client
import json
import shlex
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
from collections import Counter
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from . import _engine
from .bots import BotError, civ_type_of, load_bot
from .game import galaxy_rules
from .server import connect

START_LIMIT = 90        # seconds a bot may take to load and connect
STAGE_LIMIT = 300       # seconds for one stage, which is enough even at 4.7 seconds a tick
RECONNECT_LIMIT = 30    # seconds a bot may take to come back after a cut
CUT_SECONDS = 3
TICK_PAUSE = 0.25       # keeps a bot that sends 2 requests a tick well under the limit
FAST_TICK_MS = 700      # time for orders in the 1-second ticks of the practice match
REQUESTS_PER_SECOND = 10
MAX_BODY = 256 * 1024
BAD_FORMAT = ("malformed_json", "schema_violation", "unknown_action", "invalid_field",
              "too_many_actions")


class Gate:
    """Passes the bot's requests on to the server, watches them, and can interfere."""

    def __init__(self, server_port, token):
        self.server_port, self.token = server_port, token
        self.lock = threading.Lock()
        self.no_fleets = False          # show the bot a state without fleets
        self.refuse_tokens = 0          # how many more requests get a 401
        self.cut = False                # drop every connection without an answer
        self.reject_next = self.late_next = False
        self.reject_on = self.late_on = None      # the tick on which each was done
        self.opened, self.answered = {}, {}         # tick: when
        self.slowest_ms = 0.0
        self.status = Counter()         # ticks seen per status of the civ
        self.news = set()               # major news about this civ
        self.finished = False
        self.requests = self.over_limit = 0
        self.mistakes = Counter()
        self.back_at = None             # the first request after a cut
        self.allowance, self.updated = REQUESTS_PER_SECOND, time.monotonic()
        gate = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def do_GET(self):
                gate.handle(self)

            do_POST = do_PUT = do_GET

            def log_message(self, *args):
                pass

        self.http = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.http.daemon_threads = True
        self.http.handle_error = lambda *args: None     # the bot hung up
        self.port = self.http.server_port
        threading.Thread(target=self.http.serve_forever, daemon=True).start()

    def close(self):
        self.http.shutdown()
        self.http.server_close()

    def handle(self, request):
        length = int(request.headers.get("Content-Length") or 0)
        body = request.rfile.read(length)
        path = request.path.split("?")[0].removeprefix("/api/v1")
        with self.lock:
            if self.cut:
                return self.hang_up(request)
            self.back_at = self.back_at or time.monotonic()
            self.count_request()
            refuse, self.refuse_tokens = self.refuse_tokens > 0, max(self.refuse_tokens - 1, 0)
        if refuse:
            return self.reply(request, 401, b'{"error":"unauthorized"}')
        if request.command == "POST" and path == "/actions":
            return self.actions(request, body)
        status, content = self.forward(request, body)
        with self.lock:
            if self.cut:
                return self.hang_up(request)
            if path == "/state" and status == 200:
                state = json.loads(content)
                if self.no_fleets:
                    state["fleets"] = []
                    content = json.dumps(state).encode()
                self.see(state)
        self.reply(request, status, content)

    def count_request(self):
        """The server's own limit, which it doesn't apply when ticks end early."""
        now, most = time.monotonic(), REQUESTS_PER_SECOND
        self.allowance = min(self.allowance + (now - self.updated) * most, most)
        self.updated = now
        self.requests += 1
        if self.allowance < 1:
            self.over_limit += 1
        else:
            self.allowance -= 1

    def see(self, state):
        you = state["you"]
        if state["match"]["state"] == "finished" or you["status"] == "fallen":
            self.finished = True
            return
        if state["tick"] not in self.opened:
            self.opened[state["tick"]] = time.monotonic()
            self.status[you["status"]] += 1
            self.news |= {item["type"] for item in state["news"] if item["civ"] == you["id"]}

    def actions(self, request, body):
        try:
            message = json.loads(body)
            tick, orders = message["tick"], message["actions"]
        except (ValueError, KeyError, TypeError):
            tick, orders = None, None
        with self.lock:
            opened = self.opened.get(tick) if isinstance(tick, int) else None
            if opened and tick not in self.answered:
                self.slowest_ms = max(self.slowest_ms, (time.monotonic() - opened) * 1000)
            late = self.late_next and opened is not None
            reject = not late and self.reject_next and isinstance(orders, list) and orders
            if late:
                self.late_next, self.late_on = False, tick
            if reject:
                self.reject_next, self.reject_on = False, tick
        if late:
            return self.reply(request, 409, b'{"error":"late_submission"}')
        if len(body) > MAX_BODY:
            self.mistakes["message over 256 KB"] += 1
        sent = body
        if reject:
            # Orders to a fleet that doesn't exist, in place of the bot's own.
            impossible = {"type": "attack", "fleet": "F999999", "planet": "P1"}
            sent = json.dumps({"tick": tick, "actions": [impossible] * len(orders)}).encode()
        status, content = self.forward(request, sent)
        with self.lock:
            with contextlib.suppress(ValueError):
                answer = json.loads(content)
                codes = [answer["error"]] if "error" in answer else [
                    order.get("code") for order in answer["orders"]]
                self.mistakes.update(code for code in codes if code in BAD_FORMAT)
            if status == 200:
                self.answered.setdefault(tick, time.monotonic())
        self.reply(request, status, content)

    def forward(self, request, body):
        """The server is on this computer, so it always answers unless it was stopped."""
        headers = {name: request.headers[name] for name in ("Authorization", "Content-Type")
                   if name in request.headers}
        server = http.client.HTTPConnection("127.0.0.1", self.server_port, timeout=60)
        with contextlib.closing(server):
            server.request(request.command, request.path, body or None, headers)
            response = server.getresponse()
            return response.status, response.read()

    def reply(self, request, status, content):
        request.send_response(status)
        request.send_header("Content-Type", "application/json")
        if "gzip" in request.headers.get("Accept-Encoding", ""):    # as the server does
            content = gzip.compress(content, 1)
            request.send_header("Content-Encoding", "gzip")
        request.send_header("Content-Length", str(len(content)))
        request.end_headers()
        request.wfile.write(content)

    def hang_up(self, request):
        request.close_connection = True
        with contextlib.suppress(OSError):
            request.connection.shutdown(socket.SHUT_RDWR)

    def missed(self, first, last):
        """Ticks in this range without orders that arrived in time."""
        return [t for t in range(first, last + 1) if t not in self.answered]


class Stage:
    """One short match between the bot and a scripted opponent."""

    def __init__(self, launch, rules, opponent, log):
        tokens = {"team_01": "practice-01", "team_02": "practice-02"}
        port = free_port()
        self.server_port = port
        self.server = _engine.PracticeServer(json.dumps(rules), tokens, "practice-spectator",
                                             "readiness", port, False, {}, "")
        self.gate = Gate(port, tokens["team_01"])
        self.log = log
        self.log_start = log.tell()
        self.bot = None
        threading.Thread(target=self.play_opponent, daemon=True,
                         args=(opponent, f"127.0.0.1:{port}", tokens["team_02"])).start()
        self.launch = launch

    @staticmethod
    def play_opponent(decide, address, token):
        def paced(state, rules):
            time.sleep(TICK_PAUSE)
            return decide(state, rules)
        paced.civ_type = civ_type_of(decide)
        with contextlib.suppress(Exception):    # the stage is over
            connect(paced, address, token)

    def __enter__(self):
        command = self.launch(f"http://127.0.0.1:{self.gate.port}", self.gate.token)
        try:
            self.bot = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=self.log,
                                        stderr=subprocess.STDOUT)
        except OSError as error:
            self.close()
            raise BotError(f"I can't start the bot: {error}") from None
        return self

    def __exit__(self, *_):
        self.close()

    def close(self):
        if self.bot and self.bot.poll() is None:
            self.bot.terminate()
            try:
                self.bot.wait(5)
            except subprocess.TimeoutExpired:
                self.bot.kill()
        self.gate.close()
        self.server.stop()

    def wait(self, done, seconds):
        """Wait until done() is true. False if time runs out or the bot stops first."""
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            if done():
                return True
            if self.bot.poll() is not None:
                time.sleep(0.2)
                return bool(done())
            time.sleep(0.02)
        return False

    @property
    def tick(self):
        return max(self.gate.opened, default=0)

    def play_until(self, tick, seconds=None):
        """Wait until the bot has been given this tick. A missed tick costs 5 seconds."""
        return self.wait(lambda: self.tick >= tick or self.gate.finished,
                         seconds or 10 + 6 * (tick - self.tick))

    def answers_next(self, count, after):
        """True if the bot answers the next few ticks in time."""
        self.play_until(after + count + 1)
        return self.tick > after + count and not self.gate.missed(after + 1, after + count)

    def survives(self, title, results, until):
        """The bot has to answer all but one tick until something happens."""
        done = self.wait(until, STAGE_LIMIT)
        missed = self.gate.missed(1, self.tick - 1)
        passed = done and len(missed) <= 1
        results.add(passed, title, "" if passed else
                    f"missed {ticks_text(missed)}" if done or missed else self.stopped())

    def stopped(self, otherwise="it stopped answering"):
        if self.bot.poll() is None:
            return otherwise
        return f"the program ended with exit code {self.bot.returncode}"


def free_port():
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def practice_rules(ticks, **sections):
    """A duel with some numbers changed, to bring trouble on early."""
    rules = galaxy_rules("duel", ticks)
    rules["clock"]["audience_delay_ticks"] = 0
    for section, changes in sections.items():
        rules[section].update(changes)
    return rules


class Results:
    def __init__(self, say):
        self.say, self.failed, self.skipped, self.slowest_ms = say, 0, 0, 0

    def add(self, passed, title, detail=""):
        """`passed` is True, False, or None when it couldn't be tested."""
        word = {True: "PASS", False: "FAIL", None: "SKIP"}[passed]
        self.failed += passed is False
        self.skipped += passed is None
        self.say(f"{word}  {title}{f': {detail}' if detail else ''}")


def connection_stage(launch, results, log):
    with Stage(launch, practice_rules(300), load_bot("idle"), log) as stage:
        gate = stage.gate
        gate.refuse_tokens = 1
        if not stage.wait(lambda: gate.requests, START_LIMIT):
            results.add(False, "connects to the server", stage.stopped("it never tried"))
            return False
        if not stage.wait(lambda: gate.opened, START_LIMIT):
            results.add(False, "tries again after its token is refused", stage.stopped())
            return False
        results.add(True, "tries again after its token is refused")

        played = stage.play_until(21)
        missed = gate.missed(1, 20)
        results.add(played and len(missed) <= 1, "answers 20 ticks in a row",
                    f"missed {ticks_text(missed)}" if missed or not played else
                    f"slowest answer {gate.slowest_ms / 1000:.2f} seconds")

        for name, title in (("reject", "plays on after its orders are rejected"),
                            ("late", "plays on after its orders arrive too late")):
            setattr(gate, f"{name}_next", True)
            stage.wait(lambda: getattr(gate, f"{name}_on"), 15)
            when = getattr(gate, f"{name}_on")
            if when is None:
                alive = stage.bot.poll() is None and gate.reject_next
                results.add(None if alive else False, title,
                            "it gave no orders that could be rejected" if alive
                            else stage.stopped())
                gate.reject_next = gate.late_next = False
                continue
            results.add(stage.answers_next(3, after=when), title, stage.stopped(""))

        gate.cut = True
        time.sleep(CUT_SECONDS)
        with gate.lock:
            gate.back_at, gate.cut = None, False
        back = time.monotonic()
        came_back = stage.wait(lambda: gate.back_at, RECONNECT_LIMIT)
        results.add(came_back and stage.answers_next(3, after=stage.tick + 1),
                    "comes back after losing the connection",
                    f"took {gate.back_at - back:.1f} seconds" if came_back else stage.stopped())

        mistakes = ", ".join(f"{code} x{n}" for code, n in gate.mistakes.items())
        results.add(not mistakes, "writes every message correctly", mistakes)
        results.add(not gate.over_limit, "stays under 10 requests a second",
                    f"{gate.over_limit} requests too many" if gate.over_limit else "")
        results.slowest_ms = gate.slowest_ms
    return True


def empty_stage(launch, results, log):
    rules = practice_rules(100, home={"start_credits": 0})
    for civ_type in rules["civ_types"]:
        civ_type.update(fleet=0, scouts=0, income_milli=0)
    with Stage(launch, rules, load_bot("idle"), log) as stage:
        stage.gate.no_fleets = True
        stage.survives("copes with no credits, no fleets and only one planet", results,
                       until=lambda: stage.tick >= 12)


def civil_war_stage(launch, results, log):
    rules = practice_rules(100, home={"start_credits": 3000}, stability={
        "start": 250, "recovery": 0, "reset": 250, "war_after_ticks": 12})
    for civ_type in rules["civ_types"]:
        civ_type.update(scouts=5)
    with Stage(launch, rules, load_bot("idle"), log) as stage:
        gate, title = stage.gate, "plays on through a civil war"
        happened = stage.wait(lambda: "civil_war" in gate.news or stage.tick > 40, STAGE_LIMIT)
        if happened and "civil_war" not in gate.news:
            return results.add(None, title, "it never colonized a planet, so nothing could rebel")
        after = stage.tick
        stage.survives(title, results, until=lambda: stage.tick >= after + 5)


def homeworld_stage(launch, results, log):
    # The opponent gets a civilization of its own, with a fleet that nothing can stop.
    rules = practice_rules(200, home={"strikeback_ticks": 10},
                           mission={"base_permille": 1000, "full_home_permille": 1000})
    strongest = {**rules["civ_types"][0], "name": "invader", "fleet": 200_000, "scouts": 8}
    rules["civ_types"].append(strongest)
    invader = Invader()
    with Stage(launch, rules, invader, log) as stage:
        invader.port = stage.server_port
        gate, title = stage.gate, "plays on after losing its homeworld"
        stage.wait(lambda: gate.status["strikeback"] or gate.finished, STAGE_LIMIT)
        if not gate.status["strikeback"] and stage.bot.poll() is None and not gate.missed(
                1, stage.tick - 1):
            return results.add(None, title, "the invader never got there")
        stage.survives(title, results, until=lambda: gate.finished)


class Invader:
    """Knows the whole map, and goes straight for the other civ's homeworld."""
    civ_type = "invader"
    port = map = None

    def __call__(self, state, rules):
        if self.map is None:
            request = urllib.request.Request(
                f"http://127.0.0.1:{self.port}/api/v1/spectate/map",
                headers={"Authorization": "Bearer practice-spectator"})
            opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
            with opener.open(request, timeout=10) as answer:
                self.map = json.load(answer)
        target = next(p for p in self.map["planets"] if p["homeworld_of"] == "team_01")
        orders = []
        unknown = [p for p in state["planets"] if not p["surveyed"]]
        scouts = [f for f in state["fleets"] if f["kind"] == "scout" and f["system"]]
        for scout, planet in zip(scouts, unknown):
            orders.append({"type": "survey", "fleet": scout["id"], "planet": planet["id"]})
        fleet = next((f for f in state["fleets"] if f["kind"] == "war" and f["system"]), None)
        if unknown or fleet is None:
            return orders
        if fleet["system"] == target["system"]:
            return [{"type": "attack", "fleet": fleet["id"], "planet": target["id"]}]
        step = self.next_step(fleet["system"], target["system"])
        charted = {s["id"] for s in state["systems"] if s["charted"]}
        return [{"type": "move" if step in charted else "launch_mission",
                 "fleet": fleet["id"], "system": step}]

    def next_step(self, start, end):
        """The neighbour of `start` on the shortest way to `end`."""
        neighbours = {}
        for lane in self.map["lanes"]:
            neighbours.setdefault(lane["a"], []).append(lane["b"])
            neighbours.setdefault(lane["b"], []).append(lane["a"])
        towards, queue = {end: None}, [end]
        for system in queue:
            for other in neighbours[system]:
                if other not in towards:
                    towards[other] = system
                    queue.append(other)
        return towards[start]


def ticks_text(ticks):
    if not ticks:
        return "none, but it stopped before the end"
    numbers = ", ".join(map(str, ticks[:6])) + (" and more" if len(ticks) > 6 else "")
    return f"tick{'s' * (len(ticks) > 1)} {numbers}"


def check_bot(launch, say=print, log_file=None):
    """Run every check. `launch(address, token)` is the command that starts the bot.

    Returns True if the bot is ready.
    """
    results = Results(say)
    with open(log_file, "w+b") if log_file else tempfile.TemporaryFile() as log:
        if not connection_stage(launch, results, log):
            show_output(log, say)
            say("\nNot ready. Fix this first, because nothing else can be checked without it.")
            return False
        if results.failed:
            show_output(log, say)
        for stage in (empty_stage, civil_war_stage, homeworld_stage):
            before = results.failed
            stage(launch, results, log)
            if results.failed > before:
                show_output(log, say)
        crashes, first = find_crashes(log)
        if crashes:
            results.add(False, "makes its decisions without crashing",
                        f"it crashed {crashes} times. The first was on")
        for line in first:
            say(f"      | {line}")
    if results.slowest_ms > FAST_TICK_MS:
        say(f"NOTE  its slowest answer took {results.slowest_ms / 1000:.1f} seconds. The final "
            "allows 4.7 seconds, but the practice match only 0.7.")
    if results.failed:
        say(f"\nNot ready yet: {results.failed} failed.")
    else:
        say("\nReady to play!" if not results.skipped else
            f"\nReady, but {results.skipped} could not be tested.")
    return not results.failed


def find_crashes(log):
    """Crashes that `galactic-sim connect` caught. Other programs just miss the tick."""
    parts = read(log).split("your bot crashed on ")[1:]
    first = parts[0].split("\ntick ")[0].strip().splitlines() if parts else []
    return len(parts), first


def read(log):
    log.flush()
    log.seek(0)
    text = log.read().decode("utf-8", "replace").replace("\r\n", "\n")
    log.seek(0, 2)
    return text


def show_output(log, say, lines=8):
    text = read(log).strip().splitlines()
    if text:
        say("      The last thing your bot printed:")
        for line in text[-lines:]:
            say(f"      | {line}")


def command_for(bot, command=None):
    """How to start a bot as a program: launch(address, token) returns the command."""
    if command:
        if "{server}" not in command or "{token}" not in command:
            raise BotError("the command needs {server} and {token} in it, for example: "
                           "--command \"node bot.js {server} {token}\"")

        def launch(server, token):
            whole = command.replace("{server}", server).replace("{token}", token)
            # Windows splits a command by its own rules, where backslashes separate folders.
            return whole if sys.platform == "win32" else shlex.split(whole)
        return launch
    path, _, settings = bot.rpartition("@") if "@" in bot else (bot, "", "")
    program = Path(path).expanduser().resolve() / "run.py"
    if program.is_file() and not settings:
        return lambda server, token: [sys.executable, "-u", str(program),
                                      "--server", server, "--token", token]
    load_bot(bot)       # explain a mistake now rather than in the bot's output
    return lambda server, token: [sys.executable, "-u", "-m", "galactic_sim", "connect", bot,
                                  "--server", server, "--token", token]
