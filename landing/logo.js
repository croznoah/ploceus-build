// The mark as the app's welcome screen shows it (ui/src/mark.rs): it comes together from the ground up,
// then turns a little to and fro. Its shapes are those of ui/assets/tour/logo.weave.
const calm = matchMedia('(prefers-reduced-motion: reduce)');
const svg = document.querySelector('.mark');

// A square with round corners, anticlockwise from the right end of its top edge.
const corner = (x, y, from) => Array.from({ length: 9 }, (_, i) => {
  const a = (from + i * 11.25) * Math.PI / 180;
  return [x + 27 * Math.cos(a), y + 27 * Math.sin(a)];
});
const left = [...corner(-33, 33, 90), ...corner(-33, -33, 180)];
const box = (x, y, r) => [[x + r, y + r], [x - r, y + r], [x - r, y - r], [x + r, y - r]];

// Each part: its outline (and hole), from which height to which, its color and when it comes. `over`:
// what is under that is inside another.
const PARTS = [
  { rings: [[...left, ...corner(33, -33, 270), ...corner(33, 33, 0)]], z: [0, 9], color: '#f3f4f6', wait: 0 },
  { rings: [[[11.06, 60], ...left, [2.14, -60], [3.82, -58.36], [18.75, -43.43], [20.07, -40.78], [20.07, -19.9], [20.74, -16.88], [22.73, -14.25], [29.02, -7.96], [29.02, 38.44], [28.24, 41.95], [26.37, 44.77], [12.42, 58.69]]], z: [9, 16], color: '#feca21', wait: .16 },
  { rings: [[[29.3, 22.55], [29.3, 5.65], [56.2, 5.98]]], z: [9, 20], color: '#56575b', wait: .52 },
  { rings: [[[29.3, 5.51], [29.3, -7.95], [55.78, 5.62]]], z: [9, 20], color: '#393a3d', wait: .6 },
  { rings: [[[29.02, 34.48], [-3.46, 34.48], [-59.77, -24.53], [20.07, -24.53], [20.07, -19.9], [20.74, -16.88], [22.73, -14.25], [29.02, -7.96]], box(4.5, 15.91, 7.3).reverse()], z: [16, 23], color: '#242629', wait: .34 },
  { rings: [box(4.5, 15.91, 7)], z: [16, 25], color: '#ffffff', wait: .74, over: 23 },
];

const unit = v => { const l = Math.hypot(...v); return v.map(x => x / l); };
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const out = k => 1 - (1 - Math.max(0, Math.min(1, k))) ** 3;
const KEY = unit([1, -1.4, 2]), FILL = unit([-1.5, 1, .6]);
const light = c => c <= .04045 ? c / 12.92 : ((c + .055) / 1.055) ** 2.4;
const shown = c => Math.round(255 * Math.min(1, c <= .0031308 ? c * 12.92 : 1.055 * c ** (1 / 2.4) - .055));

// A face's color, lit as the app lights it.
function lit(color, n, to) {
  const key = Math.max(dot(n, KEY), 0), up = .5 * n[2] + .5;
  const shine = Math.max(dot(n, unit(KEY.map((v, i) => v + to[i]))), 0) ** 9 * .16 * key;
  return `rgb(${color.map((c, i) => shown(c * ((([.76, .78, .82][i]) * (1 - up) + up) * 1.6 + 2.2 * key + .7 * Math.max(dot(n, FILL), 0)) / Math.PI + shine))})`;
}

const path = parent => parent.appendChild(document.createElementNS('http://www.w3.org/2000/svg', 'path'));
svg.replaceChildren();
for (const part of PARTS) {
  part.color = [1, 3, 5].map(i => light(parseInt(part.color.slice(i, i + 2), 16) / 255));
  part.g = svg.appendChild(document.createElementNS('http://www.w3.org/2000/svg', 'g'));
  part.sides = part.rings.flatMap(ring => ring.map((a, i) => {
    const b = ring[(i + 1) % ring.length];
    return { a, b, n: unit([b[1] - a[1], a[0] - b[0], 0]), path: path(part.g) };
  }));
  part.top = path(part.g);
  part.top.setAttribute('class', 'top');
}

// `s` seconds after it began.
function paint(s) {
  const yaw = (-106 + 7 * Math.sin(s * .55) - 26 * (1 - out(s / 2))) * Math.PI / 180, pitch = Math.PI / 3;
  const to = [Math.cos(pitch) * Math.cos(yaw), Math.cos(pitch) * Math.sin(yaw), Math.sin(pitch)];
  const right = [-Math.sin(yaw), Math.cos(yaw), 0];
  const up = [to[1] * right[2] - to[2] * right[1], to[2] * right[0] - to[0] * right[2], to[0] * right[1] - to[1] * right[0]];
  const away = 265, eye = to.map((v, i) => v * away + [0, 0, 12][i]);
  const at = (x, y, z) => {
    const p = [x, y, z - 12], k = 348 * 2 / (away - dot(p, to));
    return `${(dot(p, right) * k).toFixed(2)} ${(-dot(p, up) * k).toFixed(2)}`;
  };
  for (const { rings, z, color, wait, over = 0, g, sides, top } of PARTS) {
    const k = out((s - .15 - wait) / .85), fall = (1 - k) * (40 + 150 * wait);
    const high = z[1] + fall, low = Math.min(high, Math.max(z[0] + fall, over));
    g.setAttribute('opacity', Math.min(1, k * 2.5));
    for (const { a, b, n, path } of sides) {
      const faces = dot(n, [eye[0] - a[0], eye[1] - a[1], 0]) > 0;
      path.setAttribute('d', faces ? `M${at(...a, low)}L${at(...b, low)}L${at(...b, high)}L${at(...a, high)}Z` : '');
      if (!faces) continue;
      const c = lit(color, n, to);
      path.setAttribute('fill', c);
      path.setAttribute('stroke', c);
    }
    top.setAttribute('d', rings.map(ring => `M${ring.map(p => at(...p, high)).join('L')}Z`).join(''));
    top.setAttribute('fill', lit(color, [0, 0, 1], to));
  }
}

const still = () => document.body.classList.contains('still');
let s = 0, last = 0, seen = false, asked = 0;
function frame(now) {
  asked = 0;
  // (It comes together whatever else is stopped, and then stops too.)
  if (s < 2 || !still()) s += Math.min((now - last) / 1000, .05);
  last = now;
  paint(s);
  ask();
}
const ask = () => { if (seen && !asked) asked = requestAnimationFrame(frame); };
if (calm.matches) paint(2);
else {
  paint(0);
  new IntersectionObserver(([e]) => { seen = e.isIntersecting; last = performance.now(); ask(); }, { threshold: .4 }).observe(svg);
}
