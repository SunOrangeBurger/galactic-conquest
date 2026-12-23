// Turns the wire format into what the screen draws, and holds every rule about
// what counts as news. Nothing here touches the page, so it runs under node.

export const REBEL = 'rebel';

/** The only place that knows the names used in the spectator map message. */
export function readMap(raw) {
  const planets = raw.planets.map((p) => ({
    id: p.id, system: p.system_id, yield: p.yield, homeOf: p.homeworld_of ?? null,
  }));
  return {
    systems: raw.systems.map((s) => ({ id: s.id, x: s.x, y: s.y })),
    lanes: raw.lanes.map((l) => ({ a: l.a, b: l.b, blocked: !!l.blocked, nebula: !!l.nebula })),
    hazards: raw.hazards ?? [],
    coreRadius: raw.core_radius ?? 0,
    planets,
    // The number on every badge. Fixed for the match, unlike rank.
    civs: raw.civs.map((c, i) => ({ id: c.id, name: c.name, number: i + 1 })),
    tickSeconds: raw.tick_seconds,
    totalTicks: raw.total_ticks,
    delayTicks: raw.delay_ticks ?? 0,
  };
}

/** The only place that knows the names used in the spectator tick message. */
export function readTick(raw) {
  return {
    tick: raw.tick,
    state: raw.state,
    winner: raw.winner ?? null,
    reason: raw.reason ?? null,
    civs: raw.civs.map((c) => ({
      id: c.id, rank: c.rank, score: c.score, share: c.share, planets: c.planets,
      stability: c.stability, status: c.status,
      deadline: c.strikeback_deadline ?? null, holder: c.homeworld_holder ?? null,
      fellAt: c.fell_at ?? null,
    })),
    owners: new Map(raw.planets.map((p) => [p.id, p.owner ?? null])),
    fleets: raw.fleets.map((f) => ({
      id: f.id, owner: f.owner, kind: f.kind, strength: f.strength,
      system: f.system_id ?? null, from: f.from ?? null, to: f.to ?? null,
      departed: f.departed ?? 0, arrives: f.arrives ?? 0,
    })),
    events: raw.events ?? [],
  };
}

export function formatClock(seconds) {
  const s = Math.max(0, Math.floor(seconds));
  const two = (n) => String(n).padStart(2, '0');
  return `${Math.floor(s / 3600)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}`;
}

export function formatCountdown(seconds) {
  const s = Math.max(0, Math.ceil(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

export function formatAgo(seconds) {
  if (seconds < 10) return 'Just now';
  if (seconds < 60) return `${Math.floor(seconds)} seconds ago`;
  const m = Math.floor(seconds / 60);
  if (m < 60) return `${m} min ago`;
  return `${Math.floor(m / 60)} h ${m % 60} min ago`;
}

export function formatShare(share) {
  const pct = share * 100;
  // Never round up to 100%: that number ends the match.
  if (pct >= 99.95 && share < 1) return '99.9%';
  return `${pct.toFixed(pct === 100 ? 0 : 1)}%`;
}

/** Share of the galaxy's value that no civ holds. */
export function unheld(map, owners) {
  let total = 0, free = 0, rebel = 0;
  for (const p of map.planets) {
    total += p.yield;
    const o = owners.get(p.id) ?? null;
    if (o === null) free += p.yield;
    else if (o === REBEL) rebel += p.yield;
  }
  return total ? { free: free / total, rebel: rebel / total } : { free: 0, rebel: 0 };
}

const planetsWord = (n) => (n === 1 ? 'a planet' : `${n} planets`);

// Text is an array of strings and {civ: id}, so names are never parsed as HTML.
const MAJOR = {
  homeworld_captured: (e) => (e.by && e.by !== REBEL
    ? [{ civ: e.civ }, ' lost its homeworld to ', { civ: e.by }]
    : [{ civ: e.civ }, ' lost its homeworld']),
  homeworld_retaken: (e) => [{ civ: e.civ }, ' retook its homeworld'],
  civ_fallen: (e) => [{ civ: e.civ }, ' has fallen. Its planets are free to claim'],
  civil_war: (e) => ['Civil war: ', { civ: e.civ }, ` lost ${planetsWord(e.planets_lost)} to rebels`],
  broadcast: (e) => [{ civ: e.civ }, ' broadcast the location of its captured homeworld'],
};

/** How long repeat fights between the same two civs share one line. */
const MERGE_TICKS = 12;
const KEEP = 60;

function battleItem(e) {
  const winner = e.winner ?? null;
  if (!winner) {
    const civs = e.sides.map((s) => s.civ).filter((c) => c !== REBEL);
    return { key: `draw:${[...civs].sort()}`, kind: 'draw', civs };
  }
  const taken = winner !== e.defender;
  // With several sides, name the one that mattered most.
  const others = e.sides.filter((s) => s.civ !== winner).sort((a, b) => b.before - a.before);
  if (!others.length) return null;
  const loser = taken && e.defender ? e.defender : others[0].civ;
  return { key: `${taken ? 'took' : 'held'}:${winner}:${loser}`, kind: taken ? 'took' : 'held', winner, loser };
}

const party = (id) => (id === REBEL ? 'rebels' : { civ: id });

function battleText(item) {
  const n = item.count;
  if (item.kind === 'took') return [party(item.winner), ` took ${planetsWord(n)} from `, party(item.loser)];
  if (item.kind === 'held') {
    const start = item.winner === REBEL ? 'Rebels' : party(item.winner);
    return [start, ' held off ', party(item.loser), n > 1 ? `, ${n} times` : ''];
  }
  const names = item.civs.flatMap((c, i) => (i ? [' and ', party(c)] : [party(c)]));
  return [...names, ' destroyed each other in battle'];
}

/** Add a tick's events to the news, newest first. Returns {news, major}. */
export function addNews(news, tick, events) {
  let next = [...news];
  const major = [];
  for (const e of events) {
    const at = e.tick ?? tick;
    if (MAJOR[e.type]) {
      const item = { key: `${e.type}:${e.civ}:${at}`, tick: at, major: true, text: MAJOR[e.type](e) };
      if (next.some((x) => x.key === item.key)) continue;
      next.unshift(item);
      major.push(item);
    } else if (e.type === 'battle') {
      const battle = battleItem(e);
      if (!battle) continue;
      const old = next.find((x) => x.battle === battle.key && at - x.tick <= MERGE_TICKS);
      const item = { ...battle, battle: battle.key, tick: at, count: (old?.count ?? 0) + 1 };
      item.key = old?.key ?? `${battle.key}:${at}`;
      item.text = battleText(item);
      if (old) next = next.filter((x) => x !== old);
      next.unshift(item);
    }
  }
  // Big stories outlive the skirmishes around them.
  next.sort((a, b) => b.tick - a.tick || (b.major ? 1 : 0) - (a.major ? 1 : 0));
  return { news: headlines(next, KEEP / 2).slice(0, KEEP), major };
}

/** What to show: every big story, but only the latest few skirmishes. */
export function headlines(news, skirmishes = 3) {
  let left = skirmishes;
  return news.filter((item) => item.major || left-- > 0);
}

export function describeResult(tick) {
  if (tick.reason === 'domination') return 'Controls 100% of the galaxy';
  if (tick.reason === 'last_standing') return 'The last civilization standing';
  return 'Highest score when the clock ran out';
}
