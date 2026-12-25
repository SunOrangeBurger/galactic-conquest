"""Connects a test bot to the server. Python's standard library is enough."""

import http.client
import json
import socket
import sys
import time
import zlib


def play(decide):
    """Usage: <bot>.py HOST:PORT TOKEN. Calls decide(state, rules) every tick."""
    host, token = sys.argv[1:3]
    connection = http.client.HTTPConnection(host, timeout=60)

    def connect():
        connection.connect()
        # Without this, every message waits 40 ms for an acknowledgement.
        connection.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

    def call(method, path, body=None):
        headers = {"Authorization": f"Bearer {token}"}
        for attempt in range(5):
            try:
                data = json.dumps(body) if body is not None else None
                if connection.sock is None:
                    connect()
                connection.request(method, "/api/v1" + path, data, headers)
                response = connection.getresponse()
                text = response.read()
                return response.status, json.loads(text) if text else None
            except (OSError, http.client.HTTPException):
                connection.close()
                time.sleep(0.5)
        sys.exit(f"can't reach {host}")

    status, rules = call("GET", "/rules")
    if status != 200:
        sys.exit(f"refused: {status} {rules}")
    # Any type will do, but not the same one for every bot.
    types = [t["name"] for t in rules["civ_types"]]
    call("POST", "/civ_type", {"type": types[zlib.crc32(token.encode()) % len(types)]})
    tick = 0
    while True:
        status, state = call("GET", f"/state?after={tick}")
        if status == 204:
            continue
        if status != 200:
            time.sleep(1)
            continue
        if state["match"]["state"] == "finished" or state["you"]["status"] == "fallen":
            return
        tick = state["tick"]
        call("POST", "/actions", {"tick": tick, "actions": decide(state, rules)})
