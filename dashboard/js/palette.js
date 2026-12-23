// Twenty hues, ordered so that any first N are as far apart as possible.
// Chosen by a farthest-point search in OKLab over normal, protan and deutan
// vision. Twenty hues can't all be told apart by a colour-blind viewer, so the
// civ's number is always printed beside its colour.
export const PALETTE = [
  '#e2b40a', '#5e3cf0', '#cf025e', '#e28bea', '#66fdee',
  '#bdfa2f', '#de7519', '#79d28d', '#a45b9f', '#eae4ae',
  '#b7cefd', '#9e78fc', '#2aa654', '#ee6e8f', '#a05001',
  '#a005c2', '#3389cc', '#31766f', '#68abb6', '#e345dc',
];

const linear = (v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);

export function rgb(hex) {
  return [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
}

export function rgba(hex, alpha) {
  return `rgba(${rgb(hex).join(',')},${alpha})`;
}

/** True when white text reads better than black on this fill. */
export function needsWhiteText(hex) {
  const [r, g, b] = rgb(hex).map((v) => linear(v / 255));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b < 0.18;
}

function lab(hex) {
  const [r, g, b] = rgb(hex).map((v) => linear(v / 255));
  const l = Math.cbrt(0.4122 * r + 0.5363 * g + 0.0515 * b);
  const m = Math.cbrt(0.2119 * r + 0.6807 * g + 0.1074 * b);
  const s = Math.cbrt(0.0883 * r + 0.2817 * g + 0.63 * b);
  return [0.2105 * l + 0.7936 * m - 0.0041 * s, 1.978 * l - 2.4286 * m + 0.4506 * s, 0.0259 * l + 0.7828 * m - 0.8087 * s];
}

const distance = (a, b) => Math.hypot(...a.map((v, i) => v - b[i]));

/**
 * Give each civ a colour, keeping similar colours away from neighbouring homes.
 * `homes` is [{id, x, y}] and the result depends only on it, so every screen
 * and every reload agrees.
 */
export function assignColors(homes) {
  const list = [...homes].sort((a, b) => (a.id < b.id ? -1 : 1));
  const n = list.length;
  const colors = list.map((_, i) => PALETTE[i % PALETTE.length]);
  const labs = colors.map(lab);
  const near = list.map((a) => list.map((b) => 1 / (1 + ((a.x - b.x) ** 2 + (a.y - b.y) ** 2))));
  const cost = (i, own, skip) => {
    let sum = 0;
    for (let j = 0; j < n; j++) {
      if (j === i || j === skip) continue;
      sum += near[i][j] / (0.02 + distance(own, labs[j]));
    }
    return sum;
  };
  for (let pass = 0, moved = true; moved && pass < 20; pass++) {
    moved = false;
    for (let i = 0; i < n; i++) {
      for (let j = i + 1; j < n; j++) {
        const now = cost(i, labs[i], j) + cost(j, labs[j], i);
        const then = cost(i, labs[j], j) + cost(j, labs[i], i);
        if (then < now - 1e-12) {
          [labs[i], labs[j]] = [labs[j], labs[i]];
          [colors[i], colors[j]] = [colors[j], colors[i]];
          moved = true;
        }
      }
    }
  }
  return new Map(list.map((c, i) => [c.id, colors[i]]));
}
