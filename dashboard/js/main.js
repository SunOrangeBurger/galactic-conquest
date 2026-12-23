import { demoFeed, liveFeed, replayFeed } from './feed.js';
import { Galaxy } from './galaxy.js';
import { spreadOut } from './geometry.js';
import {
  addNews, describeResult, formatAgo, formatClock, formatCountdown, formatShare, headlines, readMap, readTick, unheld,
} from './model.js';
import { assignColors, needsWhiteText } from './palette.js';

const $ = (id) => document.getElementById(id);
const query = new URLSearchParams(location.search);
// The token goes after the #, which browsers never send to a server or its logs.
const secret = new URLSearchParams(location.hash.slice(1));
const number = (name, fallback) => {
  const n = Number(query.get(name));
  return query.has(name) && Number.isFinite(n) && n >= 0 ? n : fallback;
};

const BANNER_MS = 7000;
const UNSTABLE = 300;

const galaxy = new Galaxy($('galaxy'));
const speed = Math.max(0.1, number('speed', 1));
let map = null, tick = null, civs = new Map(), rows = new Map();
let news = [], banners = [], bannerUntil = 0, picked = null, received = 0;

if (query.get('title')) { $('title').textContent = query.get('title'); document.title = query.get('title'); }

/** Builds elements with text nodes only: team names are never read as HTML. */
function el(tag, className, ...children) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  node.append(...children);
  return node;
}

function badge(id) {
  const civ = civs.get(id);
  const node = el('span', 'badge', String(civ?.number ?? '?'));
  node.style.setProperty('--civ', civ?.color ?? '#888');
  if (civ && needsWhiteText(civ.color)) node.classList.add('dark');
  return node;
}

const nameOf = (id) => civs.get(id)?.name ?? 'Unknown';
const rich = (text) => text.flatMap((t) => (typeof t === 'string' ? [t] : [el('span', 'civ', badge(t.civ), nameOf(t.civ))]));

/** Fraction of the current tick that has gone by, for smooth clocks. */
function into() {
  if (tick?.state !== 'running') return 0;
  return Math.min(1, ((performance.now() - received) / 1000) * (speed / map.tickSeconds));
}

const on = {
  map(raw) {
    map = spreadOut(readMap(raw));
    tick = null; news = []; banners = []; picked = null;
    const places = new Map(map.systems.map((s) => [s.id, s]));
    const homes = new Map(map.planets.filter((p) => p.homeOf).map((p) => [p.homeOf, places.get(p.system)]));
    const colors = assignColors(map.civs.map((c) => ({ id: c.id, x: homes.get(c.id)?.x ?? 0, y: homes.get(c.id)?.y ?? 0 })));
    civs = new Map(map.civs.map((c) => [c.id, { ...c, color: colors.get(c.id) }]));
    galaxy.setMap(map, civs);
    buildRows();
    $('banner').hidden = true;
    $('result').hidden = true;
    // The feed can't tell which token we hold, so organizers say so with ?live.
    const late = query.has('live') ? 0 : map.delayTicks * map.tickSeconds;
    $('delay').textContent = query.has('demo') ? 'Demo with made-up data' : query.has('replay') ? 'Recorded match' : late ? `Shown ${late} seconds behind the live match` : 'Live view for organizers';
  },
  tick(raw) {
    const last = tick;
    tick = readTick(raw);
    if (last?.tick !== tick.tick) received = performance.now();
    galaxy.setTick(tick, (map.tickSeconds * 1000) / speed);
    const added = addNews(news, tick.tick, tick.events, last?.owners);
    news = added.news;
    if (last) banners.push(...added.major);
    render();
  },
  trouble(message) {
    $('notice').hidden = !message;
    if (message) $('notice').textContent = tick ? `${message}. Showing tick ${tick.tick.toLocaleString('en')}` : message;
  },
};

function buildRows() {
  rows = new Map(map.civs.map((c) => {
    const row = el('li', 'row');
    const parts = {
      row, rank: el('span', 'rank'), name: el('span', '', c.name), tag: el('em'), share: el('span', 'share'), score: el('span', 'score'),
    };
    row.append(parts.rank, badge(c.id), el('span', 'name', parts.name, parts.tag), parts.share, parts.score);
    row.addEventListener('click', () => pick(c.id));
    return [c.id, parts];
  }));
  $('scores').replaceChildren(...[...rows.values()].map((r) => r.row));
  sizeRows();
}

function sizeRows() {
  if (!map) return;
  const rem = parseFloat(getComputedStyle(document.documentElement).fontSize);
  $('scores').style.setProperty('--rows', map.civs.length);
  const height = Math.min($('scores').clientHeight / map.civs.length, rem * 7.6);
  $('scores').style.setProperty('--row', `${height}px`);
}

/** Click a team to pick it out on the map. Click it again to let go. */
function pick(id) {
  picked = picked === id ? null : id;
  galaxy.pick(picked);
  for (const [civ, r] of rows) r.row.classList.toggle('picked', civ === picked);
}

const PHASES = { waiting: 'Starting soon', running: 'Running', paused: 'Paused', finished: 'Finished' };

function render() {
  const phase = $('phase');
  phase.textContent = PHASES[tick.state] ?? tick.state;
  phase.parentElement.classList.toggle('halted', tick.state !== 'running');
  $('tick').textContent = `Tick ${tick.tick.toLocaleString('en')} of ${map.totalTicks.toLocaleString('en')}`;

  for (const c of tick.civs) {
    const r = rows.get(c.id);
    if (!r) continue;
    r.row.style.setProperty('--place', c.rank - 1);
    r.rank.textContent = c.rank;
    r.row.classList.toggle('strikeback', c.status === 'strikeback');
    r.row.classList.toggle('fallen', c.status === 'fallen');
    const shaky = c.status === 'active' && c.stability < UNSTABLE && tick.state !== 'finished';
    if (c.status === 'strikeback') {
      const time = el('time');
      time.dataset.deadline = c.deadline;
      r.tag.replaceChildren('Homeworld lost, ', time);
    } else r.tag.textContent = shaky ? 'Unstable, civil war risk' : '';
    r.tag.hidden = !r.tag.textContent;
    r.share.textContent = c.status === 'fallen' ? 'Fallen' : formatShare(c.share);
    r.score.textContent = c.status === 'fallen' ? '' : Math.round(c.score).toLocaleString('en');
  }
  const { free, rebel } = unheld(map, tick.owners);
  $('unclaimed').textContent = `Free planets ${formatShare(free)}, rebels ${formatShare(rebel)} of the galaxy`;

  renderStrikebacks();
  renderNews();
  renderResult();
  renderClocks();
}

function renderStrikebacks() {
  const lost = tick.civs.filter((c) => c.status === 'strikeback').sort((a, b) => a.deadline - b.deadline);
  $('strikebacks').classList.toggle('tight', lost.length > 2);
  $('strikebacks').replaceChildren(...lost.map((c) => {
    const time = el('time');
    time.dataset.deadline = c.deadline;
    const holder = civs.has(c.holder) ? `Held by ${civs.get(c.holder).number} ${nameOf(c.holder)}` : 'Homeworld lost';
    return el('div', 'strike', badge(c.id), el('b', '', nameOf(c.id)), el('small', '', holder), time);
  }));
}

function renderNews() {
  const list = $('news');
  list.replaceChildren(...headlines(news).map((item) => {
    const ago = tick.state === 'finished' ? null : (tick.tick - item.tick) * map.tickSeconds;
    const when = el('time', '', ago === null ? `Tick ${item.tick.toLocaleString('en')}` : formatAgo(ago));
    return el('li', item.major ? 'major' : '', el('span', '', ...rich(item.text)), when);
  }));
  // Drop stories that would be cut off halfway.
  if (getComputedStyle(list).overflow === 'hidden') {
    const floor = list.getBoundingClientRect().bottom + 1;
    while (list.lastChild && list.lastChild.getBoundingClientRect().bottom > floor) list.lastChild.remove();
  }
}

function renderResult() {
  const box = $('result');
  box.hidden = tick.state !== 'finished' || !tick.winner;
  if (box.hidden) return;
  const others = [...tick.civs].sort((a, b) => a.rank - b.rank).filter((c) => c.id !== tick.winner).slice(0, 2);
  box.replaceChildren(
    el('div', 'winner', badge(tick.winner), el('strong', '', `${nameOf(tick.winner)} wins`)),
    el('p', '', describeResult(tick)),
    el('ol', '', ...others.map((c) => el('li', '', badge(c.id), el('span', '', nameOf(c.id)),
      el('span', '', c.status === 'fallen' ? `${ordinal(c.rank)}, fallen` : ordinal(c.rank))))),
  );
}

const ordinal = (n) => ({ 2: 'Second', 3: 'Third' }[n] ?? `No. ${n}`);

function renderClocks() {
  if (!tick) return;
  const part = into();
  const running = tick.state === 'finished' ? 0 : map.totalTicks - tick.tick - part;
  $('clock').textContent = formatClock(running * map.tickSeconds + (part ? 0.999 : 0));
  for (const node of document.querySelectorAll('[data-deadline]')) {
    node.textContent = formatCountdown((node.dataset.deadline - tick.tick - part) * map.tickSeconds);
  }
  const now = performance.now(), box = $('banner');
  if (tick.state === 'finished') { banners = []; box.hidden = true; return; }
  if (now < bannerUntil) return;
  // In a burst, skip ahead. The news list still has every story.
  if (banners.length > 3) banners = banners.slice(-3);
  const next = banners.shift();
  box.hidden = !next;
  if (!next) return;
  box.replaceChildren(...rich(next.text));
  bannerUntil = now + BANNER_MS;
}

setInterval(renderClocks, 200);
new ResizeObserver(sizeRows).observe($('scores'));
addEventListener('resize', () => { if (tick) renderNews(); });
document.fonts?.ready.then(() => { if (tick) { galaxy.paintGround(); renderNews(); } });

if (query.has('demo')) {
  demoFeed({
    seed: number('seed', 7), teams: Math.min(20, Math.max(2, number('teams', 12))), start: number('start', 0),
    length: number('length', 2880), speed, hold: query.get('hold'),
  }, on);
} else if (query.has('replay')) {
  replayFeed({ url: query.get('replay'), speed, start: number('start', 0) }, on);
} else {
  liveFeed({ base: query.get('server') ?? '/api/v1/spectate', token: secret.get('token') }, on);
}
