"""Plays a few ticks against a badly behaved pretend server."""
import copy
import gzip
import io
import json
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from unittest import mock

from starter_bot.client import Client, ServerError
from starter_bot.main import play
from starter_bot.settings import Settings
from tests.test_strategy import EXAMPLE


class PretendServer(BaseHTTPRequestHandler):
    """Answers with whatever is next in `script`: a tick number or an HTTP error code."""

    def do_GET(self):
        if self.headers["Authorization"] != "Bearer secret":
            return self.reply(401, {"error": "unauthorized"})
        if self.path.startswith("/api/v1/rules"):
            return self.reply(200, {})
        if self.path.startswith("/api/v1/match"):
            return self.reply(200, {"state": "running"})
        step = self.server.script.pop(0)
        if step == "cut off":
            self.send_response(200)
            self.send_header("Content-Length", "1000")
            self.end_headers()
            self.wfile.write(b'{"tick"')
            return self.connection.close()
        if step == "drop":
            return self.connection.close()
        if step == 204:
            self.send_response(204)
            return self.end_headers()
        if step >= 400:
            return self.reply(step, {"error": "rate_limited"})
        state = copy.deepcopy(EXAMPLE)
        state["tick"] = step
        if not self.server.script:
            state["match"]["state"] = "finished"
        self.reply(200, state)

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path == "/api/v1/civ_type":
            self.server.chosen.append(body)
            refusal = self.server.refuse_choice
            return self.reply(409, {"error": refusal}) if refusal else self.reply(200, body)
        self.server.received.append(body)
        if body["tick"] == 15:
            return self.reply(409, {"error": "late_submission"})
        self.reply(200, {"accepted": len(body["actions"])})

    def reply(self, status, data):
        content = json.dumps(data).encode()
        self.send_response(status)
        if self.server.compress and self.headers["Accept-Encoding"] == "gzip":
            content = gzip.compress(content)
            self.send_header("Content-Encoding", "gzip")
            self.server.compressed += 1
        self.send_header("Content-Length", str(len(content)))
        self.end_headers()
        self.wfile.write(content)

    def log_message(self, *_):
        pass


class Answer(io.BytesIO):
    headers = {"Content-Encoding": "gzip"}


class Connection(unittest.TestCase):
    def start(self, script):
        server = ThreadingHTTPServer(("127.0.0.1", 0), PretendServer)
        server.script, server.received = script, []
        server.chosen, server.refuse_choice = [], None
        server.compress, server.compressed = False, 0
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        return server, f"http://127.0.0.1:{server.server_port}"

    @mock.patch("time.sleep")
    def test_keeps_playing_through_trouble(self, _):
        server, address = self.start([14, 503, "drop", 204, 15, 429, 16, 17])
        with self.assertLogs("bot"):
            play(Client(address, "secret"), Settings())
        self.assertEqual([body["tick"] for body in server.received], [14, 15, 16])
        self.assertTrue(all(body["actions"] for body in server.received))

    def test_chooses_its_civilization_before_the_first_state(self):
        server, address = self.start([1, 2])
        with self.assertLogs("bot"):
            play(Client(address, "secret"), Settings(civilization="explorer"))
        self.assertEqual(server.chosen, [{"type": "explorer"}])

    def test_plays_on_after_a_restart_during_the_match(self):
        server, address = self.start([14, 16])
        server.refuse_choice = "match_started"
        with self.assertLogs("bot"):
            play(Client(address, "secret"), Settings())
        self.assertEqual([body["tick"] for body in server.received], [14])

    def test_unpacks_compressed_answers(self):
        server, address = self.start([14, 16])
        server.compress = True
        with self.assertLogs("bot"):
            play(Client(address, "secret"), Settings())
        self.assertEqual([body["tick"] for body in server.received], [14])
        self.assertGreaterEqual(server.compressed, 4)

    @mock.patch("time.sleep")
    def test_asks_again_when_an_answer_is_cut_off(self, _):
        server, address = self.start(["cut off", 14, 16])
        with self.assertLogs("bot"):
            play(Client(address, "secret"), Settings())
        self.assertEqual([body["tick"] for body in server.received], [14])

    def test_understands_a_compressed_refusal(self):
        server, address = self.start([])
        server.compress, server.refuse_choice = True, "match_started"
        with self.assertRaises(ServerError) as refused:
            Client(address, "secret").choose_civilization("explorer")
        self.assertEqual(refused.exception.code, "match_started")
        self.assertEqual(server.compressed, 1)

    @mock.patch("time.sleep")
    def test_asks_again_when_a_compressed_answer_is_damaged(self, _):
        client = Client("http://unused", "secret")
        for damaged in (gzip.compress(b"{}")[:-6], b"\x1f\x8b\x08\x00" + b"\x00" * 6 + b"\xff" * 20):
            answers = [Answer(damaged), Answer(gzip.compress(b'{"fine": 1}'))]
            with self.subTest(damaged), self.assertLogs("bot"), \
                    mock.patch("starter_bot.client._opener.open", side_effect=answers):
                self.assertEqual(client.rules(), {"fine": 1})

    def test_survives_a_rejected_token(self):
        _, address = self.start([])
        client = Client(address, "wrong")

        def fix_token(_):
            client.token = "secret"
        with mock.patch("time.sleep", side_effect=fix_token), self.assertLogs("bot", "ERROR"):
            self.assertEqual(client.rules(), {})


if __name__ == "__main__":
    unittest.main()
