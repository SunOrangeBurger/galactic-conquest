import { REBEL, formatCountdown } from './model.js';
import { needsWhiteText, rgba } from './palette.js';
import { regions, systemHolders, territoryCells, typicalSpacing } from './geometry.js';

const INK = '#f1ede2', GROUND = '#0c0f12', FREE = '#6d7478', LANE = 'rgba(241,237,226,0.17)';
const FONT = 'Archivo, "Arial Narrow", sans-serif';
const FRAME_MS = 1000 / 30;
const FLASH_MS = 3500;

/** Draws the map. `civs` is a Map of id to {number, color}. */
export class Galaxy {
  constructor(canvas) {
    this.canvas = canvas;
    this.ctx = canvas.getContext('2d');
    this.ground = document.createElement('canvas');
    this.still = matchMedia('(prefers-reduced-motion: reduce)');
    this.flashes = [];
    this.picked = null;
    this.lastFrame = 0;
    new ResizeObserver(() => { this.resize(); }).observe(canvas);
    const loop = (now) => {
      requestAnimationFrame(loop);
      if (now - this.lastFrame < FRAME_MS - 2) return;
      this.lastFrame = now;
      if (this.tick) this.draw(now);
    };
    requestAnimationFrame(loop);
  }

  setMap(map, civs) {
    this.map = map;
    this.civs = civs;
    this.tick = null;
    this.flashes = [];
    this.at = new Map(map.systems.map((s) => [s.id, s]));
    this.spacing = typicalSpacing(map.systems);
    this.reach = this.spacing * 1.15;
    this.cells = territoryCells(map.systems, this.reach);
    this.bySystem = new Map(map.systems.map((s) => [s.id, []]));
    this.homes = new Map();
    for (const p of map.planets) {
      this.bySystem.get(p.system)?.push(p);
      if (p.homeOf) this.homes.set(p.homeOf, p);
    }
    this.resize();
  }

  /** `tickMs` is how long this tick will stay on screen. */
  setTick(tick, tickMs) {
    // The same tick again only means the match was paused or resumed.
    if (this.tick?.tick !== tick.tick) this.since = performance.now();
    this.tick = tick;
    this.tickMs = tickMs;
    for (const e of tick.events) {
      const s = this.at.get(e.system);
      // Skip backlog sent on page load, which has already happened.
      if (!s || (e.tick ?? tick.tick) < tick.tick - 1) continue;
      const big = e.type !== 'battle';
      this.flashes.push({ x: s.x, y: s.y, start: this.since, big });
    }
    if (this.flashes.length > 60) this.flashes.splice(0, this.flashes.length - 60);
    this.paintGround();
  }

  pick(id) {
    this.picked = id;
    if (this.tick) this.paintGround();
  }

  resize() {
    if (!this.map) return;
    const { clientWidth: w, clientHeight: h } = this.canvas;
    if (!w || !h) return;
    const ratio = Math.min(devicePixelRatio || 1, 2);
    for (const c of [this.canvas, this.ground]) { c.width = w * ratio; c.height = h * ratio; }
    const rem = parseFloat(getComputedStyle(document.documentElement).fontSize);
    const xs = this.map.systems.map((s) => s.x), ys = this.map.systems.map((s) => s.y);
    const pad = this.reach * 1.03;
    const minX = Math.min(...xs) - pad, maxX = Math.max(...xs) + pad;
    const minY = Math.min(...ys) - pad, maxY = Math.max(...ys) + pad;
    const bottom = rem * 4.5; // The legend sits here.
    const scale = Math.min(w / (maxX - minX), (h - bottom) / (maxY - minY));
    this.view = {
      ratio, scale,
      x: w / 2 - ((minX + maxX) / 2) * scale,
      y: (h - bottom) / 2 - ((minY + maxY) / 2) * scale,
    };
    // One unit for every mark, so the map reads the same at any size or team count.
    this.unit = this.spacing * scale;
    if (this.tick) this.paintGround();
  }

  px(p) { return { x: p.x * this.view.scale + this.view.x, y: p.y * this.view.scale + this.view.y }; }

  color(id) { return id === REBEL ? INK : this.civs.get(id)?.color ?? FREE; }

  dim(id) { return this.picked && this.picked !== id ? 0.22 : 1; }

  planetSpots(system) {
    const list = this.bySystem.get(system.id);
    const ring = list.filter((p) => !p.homeOf);
    const c = this.px(system), r = this.unit * (ring.length < list.length ? 0.36 : 0.27);
    return ring.map((p, i) => {
      const a = (i / ring.length) * Math.PI * 2 - Math.PI / 2;
      return { p, x: c.x + Math.cos(a) * r, y: c.y + Math.sin(a) * r, r: this.unit * (0.036 + 0.012 * Math.sqrt(p.yield)) };
    });
  }

  /** Everything that only changes once per tick. */
  paintGround() {
    if (!this.view) return;
    const ctx = this.ground.getContext('2d'), { map, tick, unit } = this;
    ctx.setTransform(this.view.ratio, 0, 0, this.view.ratio, 0, 0);
    ctx.clearRect(0, 0, this.canvas.clientWidth, this.canvas.clientHeight);
    const holders = systemHolders(map, tick.owners);

    // Territory
    this.cells.forEach((cell, i) => {
      const { owner, share } = holders[i];
      if (!owner || !cell.length) return;
      const pts = cell.map((v) => this.px(v));
      ctx.beginPath();
      pts.forEach((p, k) => (k ? ctx.lineTo(p.x, p.y) : ctx.moveTo(p.x, p.y)));
      ctx.closePath();
      const strength = owner === REBEL ? 0.1 : 0.2 + 0.3 * share;
      ctx.fillStyle = rgba(this.color(owner), strength * this.dim(owner));
      ctx.fill();
    });
    // Borders, only where the holder changes
    this.cells.forEach((cell, i) => {
      const { owner } = holders[i];
      if (!owner) return;
      ctx.strokeStyle = rgba(this.color(owner), 0.95 * this.dim(owner));
      ctx.lineWidth = Math.max(1, unit * 0.03);
      ctx.setLineDash(owner === REBEL ? [unit * 0.08, unit * 0.06] : []);
      const c = this.px(map.systems[i]);
      cell.forEach((v, k) => {
        if (v.edge >= 0 && holders[v.edge].owner === owner) return;
        const a = this.px(v), b = this.px(cell[(k + 1) % cell.length]);
        // Pull each border inwards a little, so neighbours' lines sit side by side.
        const inset = 0.035;
        ctx.beginPath();
        ctx.moveTo(a.x + (c.x - a.x) * inset, a.y + (c.y - a.y) * inset);
        ctx.lineTo(b.x + (c.x - b.x) * inset, b.y + (c.y - b.y) * inset);
        ctx.stroke();
      });
    });
    ctx.setLineDash([]);

    // Lanes
    ctx.lineWidth = Math.max(1, unit * 0.018);
    for (const l of map.lanes) {
      const a = this.px(this.at.get(l.a)), b = this.px(this.at.get(l.b));
      ctx.strokeStyle = LANE;
      ctx.beginPath(); ctx.moveTo(a.x, a.y); ctx.lineTo(b.x, b.y); ctx.stroke();
    }

    // Hazards
    for (const h of map.hazards) {
      const c = this.px(h), r = h.radius * this.view.scale;
      ctx.save();
      ctx.beginPath(); ctx.arc(c.x, c.y, r, 0, Math.PI * 2);
      if (h.kind === 'nebula') {
        ctx.clip();
        ctx.strokeStyle = 'rgba(241,237,226,0.2)';
        ctx.lineWidth = Math.max(1, unit * 0.014);
        for (let d = -r * 2; d < r * 2; d += unit * 0.13) {
          ctx.beginPath(); ctx.moveTo(c.x + d - r, c.y + r); ctx.lineTo(c.x + d + r, c.y - r); ctx.stroke();
        }
      } else {
        ctx.fillStyle = 'rgba(12,15,18,0.75)'; ctx.fill();
        ctx.setLineDash([unit * 0.06, unit * 0.06]);
        ctx.strokeStyle = 'rgba(241,237,226,0.45)'; ctx.lineWidth = Math.max(1, unit * 0.02); ctx.stroke();
      }
      ctx.restore();
    }

    // The black hole
    const core = this.px({ x: 0, y: 0 }), coreR = map.coreRadius * this.view.scale;
    ctx.beginPath(); ctx.arc(core.x, core.y, coreR * 0.8, 0, Math.PI * 2);
    ctx.fillStyle = '#000'; ctx.fill();
    ctx.lineWidth = coreR * 0.05; ctx.strokeStyle = INK; ctx.stroke();

    // Planets
    for (const s of map.systems) {
      for (const { p, x, y, r } of this.planetSpots(s)) {
        const owner = tick.owners.get(p.id) ?? null;
        ctx.globalAlpha = owner ? this.dim(owner) : 1;
        ctx.beginPath(); ctx.arc(x, y, r, 0, Math.PI * 2);
        if (owner === REBEL) {
          ctx.fillStyle = GROUND; ctx.fill();
          ctx.lineWidth = Math.max(1.2, unit * 0.025); ctx.strokeStyle = INK; ctx.stroke();
        } else {
          ctx.fillStyle = owner ? this.color(owner) : FREE; ctx.fill();
          ctx.lineWidth = Math.max(0.8, unit * 0.014); ctx.strokeStyle = GROUND; ctx.stroke();
        }
      }
    }
    ctx.globalAlpha = 1;

    // Homeworlds carry their original civ's number for the whole match.
    for (const [civ, p] of this.homes) {
      const owner = tick.owners.get(p.id) ?? null;
      this.plate(ctx, this.px(this.at.get(p.system)), civ, unit * 0.5, owner === civ, this.dim(owner ?? civ));
    }

    // Number every block of territory, so colour is never the only clue.
    for (const { owner, members } of regions(this.cells, holders)) {
      if (owner === REBEL) continue;
      const spots = members.filter((i) => !this.bySystem.get(map.systems[i].id).some((p) => p.homeOf));
      if (!spots.length) continue;
      const cx = members.reduce((n, i) => n + map.systems[i].x, 0) / members.length;
      const cy = members.reduce((n, i) => n + map.systems[i].y, 0) / members.length;
      const at = spots.map((i) => map.systems[i]).sort((a, b) => Math.hypot(a.x - cx, a.y - cy) - Math.hypot(b.x - cx, b.y - cy))[0];
      const size = unit * Math.min(1.05, 0.36 + members.length * 0.06);
      const c = this.px(at);
      ctx.globalAlpha = this.dim(owner);
      ctx.font = `800 ${size}px ${FONT}`;
      ctx.textAlign = 'center'; ctx.textBaseline = 'middle'; ctx.lineJoin = 'round';
      ctx.lineWidth = size * 0.2; ctx.strokeStyle = GROUND;
      const label = String(this.civs.get(owner)?.number ?? '');
      ctx.strokeText(label, c.x, c.y + size * 0.05);
      ctx.fillStyle = '#fff'; ctx.fillText(label, c.x, c.y + size * 0.05);
      ctx.globalAlpha = 1;
    }
  }

  /** A numbered homeworld: solid while its own civ holds it, hollow once lost. */
  plate(ctx, c, civ, size, solid, alpha) {
    const info = this.civs.get(civ);
    if (!info) return;
    ctx.globalAlpha = alpha;
    ctx.beginPath(); ctx.roundRect(c.x - size / 2, c.y - size / 2, size, size, size * 0.2);
    ctx.fillStyle = solid ? info.color : GROUND; ctx.fill();
    ctx.lineWidth = size * 0.09; ctx.strokeStyle = solid ? GROUND : info.color; ctx.stroke();
    ctx.font = `800 ${size * 0.66}px ${FONT}`;
    ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
    ctx.fillStyle = !solid || needsWhiteText(info.color) ? '#fff' : GROUND;
    ctx.fillText(info.number, c.x, c.y + size * 0.04);
    ctx.globalAlpha = 1;
  }

  draw(now) {
    if (!this.view) return;
    const { ctx, tick, unit } = this;
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, this.canvas.width, this.canvas.height);
    ctx.drawImage(this.ground, 0, 0);
    ctx.setTransform(this.view.ratio, 0, 0, this.view.ratio, 0, 0);
    const running = tick.state === 'running';
    const into = running ? Math.min(1, (now - this.since) / this.tickMs) : 0;

    // Fleets
    const docked = new Map();
    for (const f of tick.fleets) {
      if (f.system) {
        const key = `${f.system}:${f.owner}:${f.kind}`, had = docked.get(key);
        docked.set(key, had ? { ...had, strength: had.strength + f.strength } : f);
        continue;
      }
      const from = this.at.get(f.from), to = this.at.get(f.to);
      if (!from || !to) continue;
      const span = Math.max(1, f.arrives - f.departed);
      const t = Math.max(0, Math.min(1, (tick.tick + (this.still.matches ? 0 : into) - f.departed) / span));
      const a = this.px(from), b = this.px(to);
      this.ship(ctx, a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t, Math.atan2(b.y - a.y, b.x - a.x), f);
    }
    const perSystem = new Map();
    for (const f of docked.values()) {
      const n = perSystem.get(f.system) ?? 0;
      perSystem.set(f.system, n + 1);
      const s = this.at.get(f.system);
      if (!s) continue;
      const c = this.px(s), a = -Math.PI / 4 + n * 0.75;
      this.ship(ctx, c.x + Math.cos(a) * unit * 0.45, c.y + Math.sin(a) * unit * 0.45, -Math.PI / 2, f);
    }

    // Battles are a quick ring; major news is a wide one.
    this.flashes = this.flashes.filter((f) => now - f.start < FLASH_MS);
    for (const f of this.flashes) {
      const age = (now - f.start) / FLASH_MS, c = this.px(f);
      const grow = this.still.matches ? 0.5 : 1 - (1 - age) ** 3;
      ctx.beginPath(); ctx.arc(c.x, c.y, unit * (0.35 + grow * (f.big ? 2.2 : 0.35)), 0, Math.PI * 2);
      ctx.strokeStyle = `rgba(255,255,255,${(1 - age) * 0.95})`;
      ctx.lineWidth = unit * (f.big ? 0.09 : 0.045);
      ctx.stroke();
    }

    // Lost homeworlds: a beating ring and the time left
    for (const c of tick.civs) {
      if (c.status !== 'strikeback') continue;
      const home = this.homes.get(c.id);
      if (!home) continue;
      const p = this.px(this.at.get(home.system));
      const beat = this.still.matches || !running ? 0 : (Math.sin(now / 220) + 1) / 2;
      ctx.beginPath(); ctx.arc(p.x, p.y, unit * (0.52 + beat * 0.12), 0, Math.PI * 2);
      ctx.strokeStyle = INK; ctx.lineWidth = unit * 0.07; ctx.stroke();
      const text = formatCountdown((c.deadline - tick.tick - into) * this.map.tickSeconds);
      const size = unit * 0.42;
      ctx.font = `800 ${size}px ${FONT}`;
      const w = ctx.measureText(text).width + size * 0.6, top = p.y + unit * 0.72;
      ctx.fillStyle = INK;
      ctx.beginPath(); ctx.roundRect(p.x - w / 2, top, w, size * 1.25, size * 0.15); ctx.fill();
      ctx.fillStyle = GROUND; ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
      ctx.fillText(text, p.x, top + size * 0.68);
    }
  }

  ship(ctx, x, y, heading, f) {
    const scout = f.kind === 'scout';
    const r = this.unit * (scout ? 0.07 : 0.09 + Math.min(0.13, Math.sqrt(f.strength) * 0.0016));
    ctx.save();
    ctx.globalAlpha = this.dim(f.owner);
    ctx.translate(x, y); ctx.rotate(heading + Math.PI / 2);
    ctx.beginPath(); ctx.moveTo(0, -r); ctx.lineTo(r * 0.8, r * 0.85); ctx.lineTo(0, r * 0.45); ctx.lineTo(-r * 0.8, r * 0.85); ctx.closePath();
    ctx.lineJoin = 'round';
    ctx.lineWidth = this.unit * 0.05; ctx.strokeStyle = scout ? GROUND : '#fff'; ctx.stroke();
    ctx.fillStyle = this.color(f.owner); ctx.fill();
    ctx.restore();
  }
}
