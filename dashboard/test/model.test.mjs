import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { gunzipSync } from 'node:zlib';
import { addNews, formatClock, formatCountdown, formatShare, headlines, readMap, readTick, unheld } from '../js/model.js';
import { regions, spreadOut, systemHolders, territoryCells } from '../js/geometry.js';
import { PALETTE, assignColors } from '../js/palette.js';
import { createDemo } from '../js/demo.js';

const battle = (tick, winner, defender, loser) => ({
  type: 'battle', tick, system: 'S1', planet: 'P1', winner, captured: winner !== defender,
  sides: [{ owner: winner, before: 900, after: 500 }, { owner: loser, before: 600, after: 0 }],
});
const words = (item) => item.text.map((t) => (typeof t === 'string' ? t : `[${t.civ}]`)).join('');

test('clocks and shares read correctly', () => {
  assert.equal(formatClock(14400), '4:00:00');
  assert.equal(formatClock(-3), '0:00:00');
  assert.equal(formatCountdown(150), '2:30');
  assert.equal(formatCountdown(0.2), '0:01');
  assert.equal(formatShare(0.118), '11.8%');
  assert.equal(formatShare(0.9999), '99.9%');
  assert.equal(formatShare(1), '100%');
});

test('repeat captures between the same civs share one news line', () => {
  let { news } = addNews([], 10, [battle(10, 'A', 'B', 'B')]);
  ({ news } = addNews(news, 14, [battle(14, 'A', 'B', 'B')]));
  assert.equal(news.length, 1);
  assert.equal(words(news[0]), '[A] took 2 planets from [B]');
  ({ news } = addNews(news, 60, [battle(60, 'A', 'B', 'B')]));
  assert.equal(news.length, 2);
});

test('a defender that wins held off the attacker', () => {
  const { news } = addNews([], 5, [battle(5, 'B', 'B', 'A'), battle(5, 'rebels', 'rebels', 'A')]);
  assert.deepEqual(news.map(words).sort(), ['Rebels held off [A]', '[B] held off [A]']);
});

test('a fight over a free planet is not called a capture from the loser', () => {
  const { news } = addNews([], 5, [battle(5, 'A', null, 'B')], new Map([['P1', null]]));
  assert.equal(words(news[0]), '[A] beat [B] to a free planet');
});

test('major news is announced once, even if the server repeats it', () => {
  const fall = { type: 'civ_fallen', tick: 40, civ: 'A', system: 'S1' };
  const first = addNews([], 40, [fall]);
  assert.equal(first.major.length, 1);
  assert.equal(addNews(first.news, 41, [fall]).major.length, 0);
});

test('skirmishes never push major news off the screen', () => {
  let { news } = addNews([], 1, [{ type: 'civil_war', tick: 1, civ: 'A', planets: ['P1'] }]);
  for (let t = 2; t < 200; t++) ({ news } = addNews(news, t, [battle(t, `W${t}`, `L${t}`, `L${t}`)]));
  const shown = headlines(news);
  assert.equal(shown.length, 6);
  assert.equal(words(shown[5]), 'Civil war: [A] lost a planet to rebels');
});

test('territory cells tile the ground between systems', () => {
  const cells = territoryCells([{ x: 0, y: 0 }, { x: 10, y: 0 }, { x: 5, y: 9 }], 20);
  for (const v of cells[0]) assert.ok(Math.hypot(v.x, v.y) <= Math.hypot(v.x - 10, v.y) + 1e-6);
  assert.deepEqual([...new Set(cells[0].map((v) => v.edge))].sort(), [-1, 1, 2]);
});

test('a crowded centre is spread out without reordering anything', () => {
  const systems = Array.from({ length: 80 }, (_, i) => {
    const r = 150 + 800 * (i / 79) ** 2;
    return { id: `S${i}`, x: r * Math.cos(i), y: r * Math.sin(i) };
  });
  const out = spreadOut({ coreRadius: 150, systems, hazards: [] }).systems;
  const radius = (s) => Math.hypot(s.x, s.y);
  for (let i = 1; i < 80; i++) assert.ok(radius(out[i]) > radius(out[i - 1]));
  assert.ok(radius(out[40]) > radius(systems[40]) * 1.3);
  assert.ok(Math.abs(radius(out[79]) - radius(systems[79])) < 1e-6);
});

test('colours are distinct, stable and independent of civ order', () => {
  const homes = Array.from({ length: 20 }, (_, i) => ({ id: `C${i}`, x: Math.cos(i) * 900, y: Math.sin(i * 2) * 900 }));
  const colors = assignColors(homes);
  assert.equal(new Set(colors.values()).size, PALETTE.length);
  assert.deepEqual([...assignColors([...homes].reverse())].sort(), [...colors].sort());
});

/** Everything the page relies on, checked for every tick of a match. */
function checkMatch(rawMap, rawTicks) {
  const map = spreadOut(readMap(rawMap));
  const planets = new Set(map.planets.map((p) => p.id)), systems = new Set(map.systems.map((s) => s.id));
  assert.equal(map.planets.filter((p) => p.homeOf).length, map.civs.length);
  for (const p of map.planets) assert.ok(systems.has(p.system) && p.yield > 0);
  for (const l of map.lanes) assert.ok(systems.has(l.a) && systems.has(l.b));
  const cells = territoryCells(map.systems, 90), known = new Set([...map.civs.map((c) => c.id), 'rebels', null]);
  let news = [], tick = null, major = 0;
  for (const raw of rawTicks) {
    const before = tick?.owners;
    tick = readTick(raw);
    assert.deepEqual(tick.civs.map((c) => c.rank).sort((a, b) => a - b), tick.civs.map((_, i) => i + 1));
    for (const c of tick.civs) {
      assert.ok(Number.isFinite(c.score) && c.share >= 0 && c.share <= 1, `${c.id} at tick ${tick.tick}`);
      assert.equal(c.status === 'strikeback', Number.isFinite(c.deadline));
      assert.ok(known.has(c.holder));
    }
    assert.equal(tick.owners.size, planets.size);
    for (const [id, owner] of tick.owners) assert.ok(planets.has(id) && known.has(owner));
    for (const f of tick.fleets) {
      assert.ok(f.system ? systems.has(f.system) : systems.has(f.from) && systems.has(f.to) && f.arrives > f.departed);
    }
    for (const e of tick.events) assert.ok(systems.has(e.system));
    const added = addNews(news, tick.tick, tick.events, before);
    news = added.news;
    major += added.major.length;
    for (const item of news) for (const t of item.text) assert.ok(typeof t === 'string' ? !t.includes('undefined') : known.has(t.civ));
    if (tick.tick % 100) continue;
    const { free, rebel } = unheld(map, tick.owners);
    assert.ok(Math.abs(tick.civs.reduce((n, c) => n + c.share, 0) + free + rebel - 1) < 1e-3);
    const holders = systemHolders(map, tick.owners);
    const placed = regions(cells, holders).reduce((n, r) => n + r.members.length, 0);
    assert.equal(placed, holders.filter((h) => h.owner).length);
  }
  assert.equal(tick.state, 'finished');
  assert.ok(tick.winner);
  return { news, major };
}

for (const teams of [8, 20]) {
  test(`every tick of a ${teams}-team demo match is drawable`, () => {
    const demo = createDemo({ seed: 2, teams, totalTicks: 900 });
    const ticks = function* () { while (!demo.finished) yield demo.snapshot(demo.step()); };
    assert.ok(checkMatch(demo.map, ticks()).major > 0);
  });
}

/** A match recorded from the engine: [map, ...ticks]. */
const recording = (name) => gunzipSync(readFileSync(new URL(`../../docs/examples/${name}`, import.meta.url)))
  .toString().trim().split('\n').map((l) => JSON.parse(l));

for (const name of ['spectate-match.jsonl.gz', 'spectate-drama.jsonl.gz']) {
  test(`every tick of the engine's ${name} is drawable`, () => {
    const [map, ...ticks] = recording(name);
    const { major } = checkMatch(map, ticks);
    const expected = ticks.flatMap((t) => t.events).filter((e) => e.type !== 'battle').length;
    assert.equal(major, expected);
  });
}

test('a civ without a display name gets a readable one', () => {
  const [map] = recording('spectate-match.jsonl.gz');
  const named = (name) => readMap({ ...map, civs: [{ id: 'team_01', name }] }).civs[0].name;
  assert.equal(named('Null Pointers'), 'Null Pointers');
  assert.equal(named('team_01'), 'Team 01');
  assert.equal(named(undefined), 'Team 01');
});
