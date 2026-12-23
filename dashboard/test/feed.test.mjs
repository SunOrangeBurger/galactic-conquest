import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import test from 'node:test';
import { liveFeed } from '../js/feed.js';

/** Runs the live feed against scripted responses until `until` is true. */
async function run(script, until) {
  const asked = [], seen = { maps: 0, ticks: [], troubles: [] };
  const server = createServer((req, res) => {
    asked.push({ url: req.url, auth: req.headers.authorization });
    const [status, body] = script(req.url, asked.length);
    res.writeHead(status, { 'content-type': 'application/json' });
    res.end(body ? JSON.stringify(body) : undefined);
  });
  await new Promise((ready) => { server.listen(0, '127.0.0.1', ready); });
  const stop = new AbortController();
  const check = () => { if (until(seen, asked)) stop.abort(); };
  await liveFeed({ base: `http://127.0.0.1:${server.address().port}`, token: 'abc', signal: stop.signal }, {
    map: () => { seen.maps++; check(); },
    tick: (t) => { seen.ticks.push(t); check(); },
    trouble: (m) => { if (m) seen.troubles.push(m); check(); },
  });
  server.closeAllConnections();
  server.close();
  return { asked, seen };
}
const tick = (n, events = []) => ({ tick: n, state: 'running', events });

test('loads the map, then asks for each tick after the last', async () => {
  const { asked, seen } = await run((url) => {
    if (url === '/map') return [200, {}];
    if (url === '/tick') return [200, tick(5)];
    return [200, tick(Number(url.split('=')[1]) + 1)];
  }, (s) => s.ticks.length === 3);
  assert.deepEqual(asked.map((a) => a.url), ['/map', '/tick', '/tick?after=5', '/tick?after=6']);
  assert.ok(asked.every((a) => a.auth === 'Bearer abc'));
  assert.equal(seen.maps, 1);
});

test('notices a pause without repeating the news', async () => {
  const { seen } = await run((url, n) => {
    if (url === '/map') return [200, {}];
    if (url === '/tick') return [200, { ...tick(5, [{ type: 'battle' }]), state: n > 2 ? 'paused' : 'running' }];
    return [204];
  }, (s) => s.ticks.length === 2);
  assert.equal(seen.ticks[1].state, 'paused');
  assert.deepEqual(seen.ticks[1].events, []);
});

test('reports a lost server and carries on from the same tick', async () => {
  const { asked, seen } = await run((url, n) => {
    if (url === '/map') return [200, {}];
    if (url === '/tick') return [200, tick(5)];
    return n === 3 ? [500] : [200, tick(6)];
  }, (s) => s.ticks.length === 2);
  assert.match(seen.troubles[0], /Reconnecting/);
  assert.deepEqual(asked.map((a) => a.url).slice(2), ['/tick?after=5', '/tick?after=5']);
  assert.equal(seen.maps, 1);
});

test('reloads the map when a new match starts', async () => {
  const { seen } = await run((url, n) => {
    if (url === '/map') return [200, {}];
    if (url === '/tick') return [200, tick(n < 4 ? 50 : 0)];
    return [200, tick(1)];
  }, (s) => s.maps === 2 && s.ticks.length === 2);
  assert.deepEqual(seen.ticks.map((t) => t.tick), [50, 0]);
});

test('says so when the token is wrong', async () => {
  const { seen } = await run(() => [401], (s) => s.troubles.length === 1);
  assert.match(seen.troubles[0], /token/);
});
