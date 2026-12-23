import assert from 'node:assert/strict';
import test from 'node:test';
import { addNews, formatClock, formatCountdown, formatShare, headlines, readMap, readTick, unheld } from '../js/model.js';
import { regions, systemHolders, territoryCells } from '../js/geometry.js';
import { PALETTE, assignColors } from '../js/palette.js';
import { createDemo } from '../js/demo.js';

const battle = (tick, winner, defender, loser) => ({
  type: 'battle', tick, system_id: 'S1', winner, defender,
  sides: [{ civ: winner, before: 900, after: 500 }, { civ: loser, before: 600, after: 0 }],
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
  const { news } = addNews([], 5, [battle(5, 'B', 'B', 'A'), battle(5, 'rebel', 'rebel', 'A')]);
  assert.deepEqual(news.map(words).sort(), ['Rebels held off [A]', '[B] held off [A]']);
});

test('major news is announced once, even if the server repeats it', () => {
  const fall = { type: 'civ_fallen', tick: 40, civ: 'A', system_id: 'S1' };
  const first = addNews([], 40, [fall]);
  assert.equal(first.major.length, 1);
  assert.equal(addNews(first.news, 41, [fall]).major.length, 0);
});

test('skirmishes never push major news off the screen', () => {
  let { news } = addNews([], 1, [{ type: 'civil_war', tick: 1, civ: 'A', planets_lost: 1 }]);
  for (let t = 2; t < 200; t++) ({ news } = addNews(news, t, [battle(t, `W${t}`, `L${t}`, `L${t}`)]));
  const shown = headlines(news);
  assert.equal(shown.length, 4);
  assert.equal(words(shown[3]), 'Civil war: [A] lost a planet to rebels');
});

test('territory cells tile the ground between systems', () => {
  const cells = territoryCells([{ x: 0, y: 0 }, { x: 10, y: 0 }, { x: 5, y: 9 }], 20);
  for (const v of cells[0]) assert.ok(Math.hypot(v.x, v.y) <= Math.hypot(v.x - 10, v.y) + 1e-6);
  assert.deepEqual([...new Set(cells[0].map((v) => v.edge))].sort(), [-1, 1, 2]);
});

test('colours are distinct, stable and independent of civ order', () => {
  const homes = Array.from({ length: 20 }, (_, i) => ({ id: `C${i}`, x: Math.cos(i) * 900, y: Math.sin(i * 2) * 900 }));
  const colors = assignColors(homes);
  assert.equal(new Set(colors.values()).size, PALETTE.length);
  assert.deepEqual([...assignColors([...homes].reverse())].sort(), [...colors].sort());
});

for (const teams of [8, 20]) {
  test(`every tick of a ${teams}-team demo match is drawable`, () => {
    const demo = createDemo({ seed: 2, teams, totalTicks: 900 });
    const map = readMap(demo.map);
    const planets = new Set(map.planets.map((p) => p.id)), systems = new Set(map.systems.map((s) => s.id));
    const cells = territoryCells(map.systems, 90);
    while (!demo.finished) {
      const tick = readTick(demo.snapshot(demo.step()));
      assert.deepEqual(tick.civs.map((c) => c.rank).sort((a, b) => a - b), tick.civs.map((_, i) => i + 1));
      for (const c of tick.civs) {
        assert.ok(Number.isFinite(c.score) && c.share >= 0 && c.share <= 1, `${c.id} at tick ${tick.tick}`);
        assert.equal(c.status === 'strikeback', c.deadline !== null);
      }
      for (const id of tick.owners.keys()) assert.ok(planets.has(id));
      for (const f of tick.fleets) assert.ok(f.system ? systems.has(f.system) : systems.has(f.from) && systems.has(f.to));
      if (tick.tick % 100) continue;
      const { free, rebel } = unheld(map, tick.owners);
      const held = tick.civs.reduce((n, c) => n + c.share, 0);
      assert.ok(Math.abs(held + free + rebel - 1) < 1e-9);
      const holders = systemHolders(map, tick.owners);
      const placed = regions(cells, holders).reduce((n, r) => n + r.members.length, 0);
      assert.equal(placed, holders.filter((h) => h.owner).length);
    }
    assert.ok(demo.snapshot().winner);
  });
}
