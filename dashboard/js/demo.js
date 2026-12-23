// A made-up match in the spectator format, for building and rehearsing the
// screen without a server. It borrows the spec's numbers so that matches look
// plausible, but it is NOT the game engine and says nothing about balance.

const NAMES = [
  'Orbital Decay', 'Null Pointers', 'Red Giants', 'Kessler Syndrome', 'Event Horizon',
  'Segfault Squadron', 'Lagrange Point', 'Dark Matter', 'Apogee', 'Cosmic Ray Tracers',
  'Deep Field', 'Escape Velocity', 'The Three Body Problem', 'Perihelion', 'Stack Overflow',
  'Nebula Nomads', 'Tidal Lock', 'Delta V', 'Gravity Assist', 'Sudo Make Me a Star',
];
const YIELDS = [[0.4, 4], [0.75, 8], [0.95, 14], [1, 24]];
const REBEL = 'rebels';

function random(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const gap = (a, b) => Math.hypot(a.x - b.x, a.y - b.y);

function distToSegment(p, a, b) {
  const dx = b.x - a.x, dy = b.y - a.y;
  const t = Math.max(0, Math.min(1, ((p.x - a.x) * dx + (p.y - a.y) * dy) / (dx * dx + dy * dy)));
  return Math.hypot(p.x - a.x - t * dx, p.y - a.y - t * dy);
}

function buildGalaxy(rng, teams) {
  const count = teams * 10, core = 110, radius = 1000;
  const spacing = 1450 / Math.sqrt(count);
  const systems = [];
  for (let tries = 0, room = spacing; systems.length < count; tries++) {
    if (tries % 4000 === 3999) room *= 0.9;
    const t = Math.sqrt(rng());
    const r = core * 1.5 + t * (radius - core * 1.5);
    const arm = Math.floor(rng() * 4);
    const wobble = (rng() + rng() + rng() - 1.5) * 0.55;
    const angle = arm * (Math.PI / 2) + (r / radius) * 3.4 + wobble;
    const p = { x: Math.round(Math.cos(angle) * r), y: Math.round(Math.sin(angle) * r) };
    if (systems.every((s) => gap(s, p) > room)) systems.push({ id: `S${systems.length}`, ...p });
  }

  const hazards = [];
  for (let i = 0; i < Math.round(count / 20); i++) {
    const at = systems[Math.floor(rng() * count)], a = rng() * Math.PI * 2;
    hazards.push({
      kind: i % 2 ? 'nebula' : 'void',
      x: Math.round(at.x * 0.9 + Math.cos(a) * spacing), y: Math.round(at.y * 0.9 + Math.sin(a) * spacing),
      radius: Math.round(spacing * (i % 2 ? 0.75 : 0.35)),
    });
  }

  const lanes = [], linked = new Set();
  const link = (i, j) => {
    const key = i < j ? `${i}:${j}` : `${j}:${i}`;
    if (i === j || linked.has(key)) return;
    if (distToSegment({ x: 0, y: 0 }, systems[i], systems[j]) < core) return;
    linked.add(key);
    const touches = (kind) => hazards.some((h) => h.kind === kind && distToSegment(h, systems[i], systems[j]) < h.radius);
    lanes.push({ i, j, a: systems[i].id, b: systems[j].id, blocked: touches('void'), nebula: touches('nebula') });
  };
  systems.forEach((s, i) => systems.map((o, j) => [gap(s, o), j]).sort((a, b) => a[0] - b[0])
    .slice(1, 4).forEach(([, j]) => link(i, j)));

  // Join up any islands with the shortest open lane between them.
  for (;;) {
    const seen = new Set([0]), queue = [0];
    while (queue.length) {
      const i = queue.pop();
      for (const l of lanes) {
        const o = l.blocked ? -1 : l.i === i ? l.j : l.j === i ? l.i : -1;
        if (o >= 0 && !seen.has(o)) { seen.add(o); queue.push(o); }
      }
    }
    if (seen.size === count) break;
    let best = null;
    for (const i of seen) {
      for (let j = 0; j < count; j++) {
        if (seen.has(j) || distToSegment({ x: 0, y: 0 }, systems[i], systems[j]) < core) continue;
        const d = gap(systems[i], systems[j]);
        if (!best || d < best.d) best = { d, i, j };
      }
    }
    const old = lanes.find((l) => (l.i === best.i && l.j === best.j) || (l.i === best.j && l.j === best.i));
    if (old) old.blocked = false;
    else { link(best.i, best.j); lanes[lanes.length - 1].blocked = false; }
  }

  // Homes: keep picking the system farthest from every home so far.
  const homes = [systems.reduce((m, s, i) => (Math.hypot(s.x, s.y) > Math.hypot(systems[m].x, systems[m].y) ? i : m), 0)];
  while (homes.length < teams) {
    let best = 0, far = -1;
    systems.forEach((s, i) => {
      const d = Math.min(...homes.map((h) => gap(s, systems[h])));
      if (d > far) { far = d; best = i; }
    });
    homes.push(best);
  }

  const planets = [];
  systems.forEach((s, i) => {
    const normal = Math.sqrt(-2 * Math.log(1 - rng())) * Math.cos(rng() * Math.PI * 2);
    const n = Math.max(2, Math.min(8, Math.round(5 + normal * 1.5)));
    const home = homes.indexOf(i);
    let values;
    if (home >= 0) {
      values = Array(n - 1).fill(3);
      for (let left = 28 - 3 * (n - 1); left > 0; left--) values[Math.floor(rng() * (n - 1))]++;
      values.unshift(14);
    } else {
      values = Array.from({ length: n }, () => { const r = rng(); return YIELDS.find(([p]) => r <= p)[1]; });
    }
    values.forEach((y, k) => planets.push({
      id: `P${planets.length}`, system: s.id, yield: y,
      homeworld_of: home >= 0 && k === 0 ? `C${home + 1}` : null,
    }));
  });
  return { systems, lanes, hazards, core, planets, homes };
}

export function createDemo({ seed = 7, teams = 12, totalTicks = 2880, delayTicks = 10 } = {}) {
  const rng = random(seed);
  const g = buildGalaxy(rng, teams);
  const index = new Map(g.systems.map((s, i) => [s.id, i]));
  const near = g.systems.map(() => []);
  for (const l of g.lanes) {
    if (l.blocked) continue;
    const time = Math.max(1, Math.min(6, Math.round(gap(g.systems[l.i], g.systems[l.j]) / 75))) + (l.nebula ? 2 : 0);
    near[l.i].push({ to: l.j, time });
    near[l.j].push({ to: l.i, time });
  }
  const planets = g.planets.map((p) => ({ ...p, at: index.get(p.system), owner: null, pop: 0, fort: 0 }));
  const local = g.systems.map((_, i) => planets.filter((p) => p.at === i));
  const totalYield = planets.reduce((n, p) => n + p.yield, 0);
  const names = NAMES.map((n) => [rng(), n]).sort((a, b) => a[0] - b[0]).map((x) => x[1]);

  const civs = g.homes.map((h, i) => {
    const id = `C${i + 1}`, home = planets.find((p) => p.homeworld_of === id);
    Object.assign(home, { owner: id, pop: 3000, fort: 1200 });
    return {
      id, name: names[i % names.length], home, credits: 300, people: 0, tech: 0, stability: 1000, low: 0,
      status: 'active', deadline: null, fellAt: null, broadcast: false, score: 0, share: 0,
      // Temperament: how much goes to people, and how good a fight must look.
      care: 0.02 + rng() * 0.3, nerve: 1.05 + rng() * 0.6,
    };
  });
  const byId = new Map(civs.map((c) => [c.id, c]));
  let fleets = [], nextFleet = 1, tick = 0, state = 'running', winner = null, reason = null;
  const addFleet = (owner, at, strength, kind = 'war') => {
    fleets.push({ id: `F${nextFleet++}`, owner, kind, strength, at, to: null, departed: 0, arrives: 0, rest: 0 });
  };
  for (const c of civs) { addFleet(c.id, c.home.at, 1000); addFleet(c.id, c.home.at, 0, 'scout'); }

  const garrison = (p) => p.pop * 0.05 * (p.owner === REBEL ? 2 : 1);
  const defence = (p) => (garrison(p) + (p.homeworld_of === p.owner ? p.fort : 0)) * 1.25
    + fleets.reduce((n, f) => n + (f.owner === p.owner && f.at === p.at && f.to === null ? f.strength : 0), 0);

  /** First step towards the nearest system that `wanted` accepts. */
  function route(from, wanted, limit = 60) {
    const seen = new Set([from]);
    let edge = near[from].map((n) => ({ at: n.to, first: n }));
    for (let looked = 0; edge.length && looked < limit;) {
      const next = [];
      for (const e of edge) {
        if (seen.has(e.at)) continue;
        seen.add(e.at); looked++;
        if (wanted(e.at)) return e.first;
        for (const n of near[e.at]) if (!seen.has(n.to)) next.push({ at: n.to, first: e.first });
      }
      edge = next;
    }
    return null;
  }

  function step() {
    tick++;
    const events = [];
    const say = (type, at, rest) => events.push({ type, tick, system: g.systems[at].id, ...rest });

    for (const f of fleets) if (f.to !== null && f.arrives <= tick) { f.at = f.to; f.to = null; }

    // Fleets that meet join up, so that armies grow large enough to matter.
    const docked = new Map();
    fleets = fleets.filter((f) => {
      if (f.kind !== 'war' || f.to !== null) return true;
      const key = `${f.owner}:${f.at}`, first = docked.get(key);
      if (first) first.strength += f.strength;
      else docked.set(key, f);
      return !first;
    });

    const attacks = new Map();
    for (const c of civs) {
      if (c.status === 'fallen') continue;
      const mine = fleets.filter((f) => f.owner === c.id && f.kind === 'war' && f.to === null);
      let claimed = false;
      for (const f of mine) {
        if (f.rest > tick && c.status === 'active') continue;
        const here = local[f.at];
        const lost = c.status === 'strikeback';
        const free = here.find((p) => p.owner === null);
        const target = here.filter((p) => p.owner && p.owner !== c.id && f.strength > defence(p) * c.nerve)
          .sort((a, b) => (b === c.home) - (a === c.home) || (b.homeworld_of ? 1 : 0) - (a.homeworld_of ? 1 : 0) || b.yield - a.yield)[0];
        if (target && (lost ? target === c.home : !free)) {
          if (!attacks.has(target)) attacks.set(target, []);
          attacks.get(target).push(f);
          continue;
        }
        if (free && !lost) {
          if (!claimed && c.credits >= 150) {
            c.credits -= 150; free.owner = c.id; free.pop = free.yield * 14; claimed = true;
          }
          continue;
        }
        const go = lost
          ? route(f.at, (i) => i === c.home.at, 400)
          : route(f.at, (i) => local[i].some((p) => p.owner === null), 12)
            ?? route(f.at, (i) => local[i].some((p) => p.owner && p.owner !== c.id && f.strength > defence(p) * c.nerve), 40);
        if (go && (lost || f.strength > 300 || rng() < 0.2)) Object.assign(f, { to: go.to, from: f.at, departed: tick, arrives: tick + go.time });
      }
      for (const f of fleets) {
        if (f.owner !== c.id || f.kind !== 'scout' || f.to !== null || rng() > 0.4 || !near[f.at].length) continue;
        const n = near[f.at][Math.floor(rng() * near[f.at].length)];
        Object.assign(f, { to: n.to, from: f.at, departed: tick, arrives: tick + n.time });
      }
    }

    for (const [p, launched] of attacks) {
      // A fleet may have died defending elsewhere in this system already.
      const attackers = launched.filter((f) => fleets.includes(f));
      if (!attackers.length) continue;
      const defender = p.owner, sides = new Map();
      sides.set(defender, defence(p));
      for (const f of attackers) sides.set(f.owner, (sides.get(f.owner) ?? 0) + f.strength);
      const order = [...sides].sort((a, b) => b[1] - a[1]);
      const [win, w] = order[0];
      const rest = order.slice(1).reduce((n, [, s]) => n + s ** 1.5, 0);
      const left = Math.max(1, w ** 1.5 - rest) ** (2 / 3);
      for (const f of attackers) Object.assign(f, { strength: f.owner === win ? f.strength * (left / Math.max(1, w)) : -1, rest: tick + 8 });
      for (const f of fleets) {
        if (f.owner === defender && f.at === p.at && f.to === null && f.kind === 'war') f.strength = win === defender ? f.strength * (left / Math.max(1, w)) : -1;
      }
      fleets = fleets.filter((f) => f.strength >= 0);
      const isHome = p.homeworld_of && byId.get(p.homeworld_of).status !== 'fallen';
      say('battle', p.at, {
        planet: p.id, winner: win, captured: win !== defender,
        sides: order.map(([civ, s]) => ({ owner: civ, before: Math.round(s), after: civ === win ? Math.round(left) : 0 })),
      });
      if (win === defender) {
        const kept = w > 0 ? left / w : 0;
        p.pop *= kept; p.fort *= kept;
        continue;
      }
      p.owner = win; p.pop /= 2; p.fort = 0;
      if (!isHome) continue;
      const victim = byId.get(p.homeworld_of);
      if (win === victim.id) {
        Object.assign(victim, { status: 'active', deadline: null });
        say('homeworld_retaken', p.at, { civ: victim.id });
      } else if (victim.status === 'active') {
        Object.assign(victim, { status: 'strikeback', deadline: tick + 30 });
        say('homeworld_captured', p.at, { civ: victim.id, by: win });
      }
    }

    for (const c of civs) {
      if (c.status !== 'strikeback') continue;
      if (!c.broadcast && c.tech >= 5000 && tick > c.deadline - 24) {
        c.broadcast = true;
        say('retaliation_broadcast', c.home.at, { civ: c.id, planet: c.home.id });
      }
      if (tick >= c.deadline) {
        Object.assign(c, { status: 'fallen', fellAt: tick, deadline: null });
        fleets = fleets.filter((f) => f.owner !== c.id);
        for (const p of planets) if (p.owner === c.id) p.owner = null;
        say('civ_fallen', c.home.at, { civ: c.id });
      }
    }

    for (const p of planets) {
      if (!p.owner) continue;
      const cap = p.yield * 70;
      if (p.pop < cap) p.pop = Math.min(cap, p.pop + cap * 0.05);
      if (p.homeworld_of === p.owner) p.fort = Math.min(1200, p.fort + 240);
    }
    for (const c of civs) {
      if (c.status === 'fallen') continue;
      const own = planets.filter((p) => p.owner === c.id);
      const income = own.reduce((n, p) => n + p.yield * Math.min(1, p.pop / (p.yield * 70)), 0) * 0.45;
      c.credits += income * (1 - c.care);
      c.people += income * c.care * 0.75;
      c.tech += income * c.care * 0.25;
      if (c.credits > 400 && own.length) {
        const spend = c.credits - 200;
        c.credits = 200;
        const docks = fleets.filter((f) => f.owner === c.id && f.kind === 'war' && f.to === null);
        const wars = fleets.filter((f) => f.owner === c.id && f.kind === 'war').length;
        if (docks.length && (wars >= 2 + own.length / 8 || rng() < 0.7)) docks[Math.floor(rng() * docks.length)].strength += spend / 5;
        else addFleet(c.id, own[Math.floor(rng() * own.length)].at, spend / 5);
      }
      const over = Math.max(0, own.length - (8 + Math.sqrt(c.people / 2)));
      if (c.status === 'strikeback') continue;
      c.stability = Math.max(0, Math.min(1000, c.stability + (over > 0 ? -Math.min(30, over * 2) : 10)));
      c.low = c.stability < 300 ? c.low + 1 : 0;
      if (c.low >= 20) {
        const s = g.systems[c.home.at];
        const lost = own.filter((p) => p !== c.home).sort((a, b) => gap(g.systems[b.at], s) - gap(g.systems[a.at], s))
          .slice(0, Math.max(1, Math.floor(own.length * 0.2)));
        for (const p of lost) p.owner = REBEL;
        Object.assign(c, { stability: 500, low: 0 });
        if (lost.length) say('civil_war', c.home.at, { civ: c.id, planets: lost.map((p) => p.id) });
      }
    }

    settle();
    return events;
  }

  function settle() {
    const curve = (v, k) => (1000 * v) / (v + k);
    for (const c of civs) {
      const own = planets.filter((p) => p.owner === c.id);
      const value = own.reduce((n, p) => n + p.yield, 0);
      const strength = fleets.filter((f) => f.owner === c.id).reduce((n, f) => n + f.strength, 0) + own.reduce((n, p) => n + garrison(p), 0);
      c.count = own.length;
      c.share = value / totalYield;
      c.score = c.status === 'fallen' ? 0
        : 900 * c.share * teams + 0.04 * curve(strength, 1000) + 0.03 * curve(value, 14) + 0.03 * curve(own.reduce((n, p) => n + p.pop, 0), 2000);
    }
    const ranked = [...civs].sort((a, b) => (a.status === 'fallen') - (b.status === 'fallen')
      || (b.fellAt ?? 0) - (a.fellAt ?? 0) || b.score - a.score || (a.id < b.id ? -1 : 1));
    ranked.forEach((c, i) => { c.rank = i + 1; });
    const alive = civs.filter((c) => c.status !== 'fallen');
    const full = alive.find((c) => c.share === 1);
    if (full || alive.length <= 1 || tick >= totalTicks) {
      state = 'finished';
      winner = ranked[0].id;
      reason = full ? 'full_control' : alive.length <= 1 ? 'last_standing' : 'clock';
    }
  }
  settle();

  return {
    map: {
      systems: g.systems, core_radius: g.core, hazards: g.hazards,
      lanes: g.lanes.filter((l) => !l.blocked).map(({ a, b, nebula }) => ({ a, b, nebula })),
      planets: g.planets,
      civs: civs.map(({ id, name }) => ({ id, name })),
      tick_seconds: 5, total_ticks: totalTicks, delay_ticks: delayTicks,
    },
    step,
    get finished() { return state === 'finished'; },
    snapshot(events = [], as = state) {
      return {
        tick, state: as, result: winner && { winner, reason }, events,
        civs: civs.map((c) => ({
          id: c.id, rank: c.rank, civ_score: Math.round(c.score * 1000) / 1000, galaxy_share: c.share * 100,
          stability: Math.round(c.stability), status: c.status, strikeback_ends_tick: c.deadline,
          homeworld_owner: c.home.owner,
        })),
        planets: planets.map((p) => ({ id: p.id, owner: p.owner })),
        fleets: fleets.map((f) => ({
          id: f.id, owner: f.owner, kind: f.kind, strength: Math.round(f.strength),
          ...(f.to === null ? { system: g.systems[f.at].id }
            : { system: null, from: g.systems[f.from].id, to: g.systems[f.to].id, departed_tick: f.departed, arrives_tick: f.arrives }),
        })),
      };
    },
  };
}
