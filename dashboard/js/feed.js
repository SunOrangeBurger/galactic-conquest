// Three sources for the same two messages: the match server, a recording, and
// the built-in demo. Each calls on.map(raw) once per match, on.tick(raw) per
// update, and on.trouble(message or null) when the connection breaks or heals.

const wait = (ms) => new Promise((done) => { setTimeout(done, ms); });

class Rejected extends Error {}

export async function liveFeed({ base, token, signal }, on) {
  const get = async (path) => {
    const response = await fetch(`${base}/${path}`, {
      headers: token ? { Authorization: `Bearer ${token}` } : {},
      cache: 'no-store',
      // The server holds a request for up to 30 seconds when nothing is new.
      signal: AbortSignal.timeout(40000),
    });
    if (response.status === 204) return null;
    if (response.status === 401 || response.status === 403) throw new Rejected();
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    return response.json();
  };

  for (let last = null, delay = 1000; !signal?.aborted;) {
    try {
      if (last === null) on.map(await get('map'));
      let tick = await get(last === null ? 'tick' : `tick?after=${last}`);
      if (!tick) {
        // Nothing new. Ask for the current state, in case the match was paused.
        tick = await get('tick');
        if (tick && tick.tick === last) tick.events = [];
      }
      on.trouble(null);
      delay = 1000;
      if (!tick) { await wait(1000); continue; }
      if (last !== null && tick.tick < last) { last = null; continue; } // A new match has started.
      on.tick(tick);
      const same = tick.tick === last;
      last = tick.tick;
      if (same || tick.state === 'finished') await wait(2000);
    } catch (error) {
      on.trouble(error instanceof Rejected
        ? 'The server rejected the spectator token'
        : 'Lost the match server. Reconnecting');
      await wait(delay);
      delay = Math.min(delay * 1.5, 5000);
    }
  }
}

/** A recording is a text file: the map on line 1, then one tick per line. */
export async function replayFeed({ url, speed, start }, on) {
  let lines;
  try {
    const response = await fetch(url);
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    const body = url.endsWith('.gz')
      ? new Response(response.body.pipeThrough(new DecompressionStream('gzip')))
      : response;
    lines = (await body.text()).split('\n').filter((l) => l.trim());
  } catch {
    on.trouble(`Could not open the recording ${url}`);
    return;
  }
  const map = JSON.parse(lines[0]);
  on.map(map);
  let earlier = [];
  for (const line of lines.slice(1)) {
    const tick = JSON.parse(line);
    if (tick.tick < start && line !== lines[lines.length - 1]) {
      earlier = earlier.concat(tick.events ?? []).slice(-60);
      continue;
    }
    on.tick({ ...tick, events: earlier.concat(tick.events ?? []) });
    earlier = [];
    await wait((map.tick_seconds * 1000) / speed);
  }
}

export async function demoFeed({ seed, teams, start, speed, length, hold }, on) {
  const { createDemo } = await import('./demo.js');
  const demo = createDemo({ seed, teams, totalTicks: length });
  on.map(demo.map);
  let events = [];
  for (let i = 0; i < start && !demo.finished; i++) events = events.concat(demo.step()).slice(-120);
  on.tick(demo.snapshot(events, hold ?? undefined));
  while (!hold && !demo.finished) {
    await wait((demo.map.tick_seconds * 1000) / speed);
    on.tick(demo.snapshot(demo.step()));
  }
}
