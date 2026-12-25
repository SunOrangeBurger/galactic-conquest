"""Talks to the game server. You shouldn't need to change this file."""
import json
import logging
import time
import urllib.error
import urllib.request

log = logging.getLogger("bot")

# The game server is on the local network, so a college web proxy must not be used.
_opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))


class ServerError(Exception):
    """The server answered, but said no. `code` is the reason it gave."""

    def __init__(self, status, code):
        super().__init__(f"{status} {code}")
        self.status = status
        self.code = code


class Client:
    def __init__(self, server, token):
        self.server = server.rstrip("/")
        self.token = token

    def rules(self):
        return self._keep_trying("GET", "/api/v1/rules")

    def choose_civilization(self, name):
        """Only works before the match starts, and before you ask for the first state."""
        return self._keep_trying("POST", "/api/v1/civ_type", {"type": name})

    def state(self, after=None):
        """Wait for the next tick and return the state, or None if no tick has opened yet."""
        query = "" if after is None else f"?after={after}"
        return self._keep_trying("GET", "/api/v1/state" + query)

    def match_state(self):
        """Is the match waiting, running, paused or finished?"""
        return self._keep_trying("GET", "/api/v1/match")["state"]

    def send(self, tick, actions):
        """Send orders once. If this fails, the next tick matters more than trying again."""
        return self._request("POST", "/api/v1/actions", {"tick": tick, "actions": actions}, timeout=4)

    def _keep_trying(self, method, path, body=None):
        """Ask until the server answers, waiting a little longer after each failure."""
        wait = 0.5
        while True:
            try:
                return self._request(method, path, body, timeout=40)
            except ServerError as error:
                if error.status in (401, 403):
                    log.error("The server didn't accept your token. Check it for typos. "
                              "Trying again in 5 seconds.")
                    wait = 5
                elif error.status in (408, 429) or error.status >= 500:
                    log.warning("The server is busy (%s). Trying again.", error)
                else:
                    raise
            except (OSError, ValueError) as error:
                log.warning("Can't reach %s (%s). Trying again.", self.server, error)
            time.sleep(wait)
            wait = min(wait * 2, 5)

    def _request(self, method, path, body=None, timeout=10):
        request = urllib.request.Request(
            self.server + path, method=method,
            data=None if body is None else json.dumps(body).encode(),
            headers={"Authorization": f"Bearer {self.token}", "Content-Type": "application/json"})
        try:
            with _opener.open(request, timeout=timeout) as response:
                content = response.read()
        except urllib.error.HTTPError as error:
            raise ServerError(error.code, _error_code(error.read())) from None
        return json.loads(content) if content else None


def _error_code(content):
    """Find the error code in a refused request."""
    try:
        return json.loads(content)["error"]
    except (ValueError, KeyError, TypeError):
        return "unknown_error"
