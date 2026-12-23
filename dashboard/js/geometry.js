// Territory shapes. Each system owns the ground nearest to it, out to a limit.

/** Clip a convex polygon to the points nearer the origin than (dx, dy). */
function clip(poly, dx, dy, label) {
  const limit = (dx * dx + dy * dy) / 2;
  const side = (p) => p.x * dx + p.y * dy - limit;
  const out = [];
  for (let i = 0; i < poly.length; i++) {
    const a = poly[i], b = poly[(i + 1) % poly.length];
    const sa = side(a), sb = side(b);
    if (sa <= 0) out.push(a);
    if ((sa <= 0) !== (sb <= 0)) {
      const t = sa / (sa - sb);
      const x = a.x + (b.x - a.x) * t, y = a.y + (b.y - a.y) * t;
      // Leaving the half-plane starts the new edge; entering resumes the old one.
      out.push({ x, y, edge: sa <= 0 ? label : a.edge });
    }
  }
  return out;
}

/**
 * One polygon per system. `edge` on a vertex is the index of the system across
 * the side that starts there, or -1 where the cell meets empty space.
 */
export function territoryCells(systems, reach) {
  return systems.map((s, i) => {
    let poly = Array.from({ length: 20 }, (_, k) => {
      const a = (k / 20) * Math.PI * 2;
      return { x: Math.cos(a) * reach, y: Math.sin(a) * reach, edge: -1 };
    });
    systems.forEach((o, j) => {
      const dx = o.x - s.x, dy = o.y - s.y;
      if (i !== j && Math.hypot(dx, dy) < reach * 2) poly = clip(poly, dx, dy, j);
    });
    return poly.map((p) => ({ x: p.x + s.x, y: p.y + s.y, edge: p.edge }));
  });
}

/**
 * Move everything outwards from the black hole until systems are spread evenly.
 * The engine packs them towards the centre, too tightly to read on a screen.
 * Directions, order and lanes stay the same; only distances stretch.
 */
export function spreadOut(map) {
  const radii = map.systems.map((s) => Math.hypot(s.x, s.y)).sort((a, b) => a - b);
  const core = map.coreRadius, edge = radii[radii.length - 1];
  const middle = (radii[Math.floor(radii.length / 2)] - core) / (edge - core);
  if (!(middle > 0 && middle < 1)) return map;
  const even = (Math.sqrt((core ** 2 + edge ** 2) / 2) - core) / (edge - core);
  const power = Math.max(0.45, Math.min(1, Math.log(even) / Math.log(middle)));
  const move = (p) => {
    const r = Math.hypot(p.x, p.y);
    if (r <= core || r >= edge) return p;
    const k = (core + (edge - core) * ((r - core) / (edge - core)) ** power) / r;
    return { ...p, x: p.x * k, y: p.y * k };
  };
  return { ...map, systems: map.systems.map(move), hazards: map.hazards.map(move) };
}

/** Typical gap between a system and its nearest neighbour. */
export function typicalSpacing(systems) {
  if (systems.length < 2) return 100;
  const gaps = systems.map((s, i) => Math.min(
    ...systems.filter((_, j) => j !== i).map((o) => Math.hypot(o.x - s.x, o.y - s.y)),
  )).sort((a, b) => a - b);
  return gaps[Math.floor(gaps.length / 2)];
}

/** Who holds the most value in each system, and how much of it. */
export function systemHolders(map, owners) {
  const sums = new Map(map.systems.map((s) => [s.id, { total: 0, by: new Map() }]));
  for (const p of map.planets) {
    const sum = sums.get(p.system);
    if (!sum) continue;
    sum.total += p.yield;
    const o = owners.get(p.id);
    if (o) sum.by.set(o, (sum.by.get(o) ?? 0) + p.yield);
  }
  return map.systems.map((s) => {
    const { total, by } = sums.get(s.id);
    let owner = null, best = 0;
    for (const [id, v] of by) if (v > best || (v === best && id < owner)) { owner = id; best = v; }
    return { owner, share: total ? best / total : 0 };
  });
}

/** Connected blocks of cells under one owner, largest first. */
export function regions(cells, holders) {
  const seen = new Set(), found = [];
  cells.forEach((_, start) => {
    const owner = holders[start].owner;
    if (!owner || seen.has(start)) return;
    const members = [], queue = [start];
    seen.add(start);
    while (queue.length) {
      const i = queue.pop();
      members.push(i);
      for (const { edge } of cells[i]) {
        if (edge >= 0 && !seen.has(edge) && holders[edge].owner === owner) { seen.add(edge); queue.push(edge); }
      }
    }
    found.push({ owner, members });
  });
  return found.sort((a, b) => b.members.length - a.members.length);
}
