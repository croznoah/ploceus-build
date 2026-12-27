// The machine beside the headline: it runs, comes apart along its axis while it runs, and goes back.
import { coast, draw, load, ready, reduced, turnable, whileSeen } from './models.js';

const still = () => reduced() || document.body.classList.contains('still');

// Where each part goes: along the axis, and out from it (mm). What is not here stays.
const APART = {
  'hardware:cover': [-196], cover: [-166], bell: [-122], shaft: [-122], north: [-86, 6], south: [-86, 6],
  stator: [-50], coil: [-50, 17], bearing_back: [-22], frame: [6], bearing_front: [22],
  sun: [32], planet: [32], ring: [62], carrier: [92], bearing_out: [112], cap: [138],
  'hardware:cap': [158], output: [172], 'hardware:output': [190],
};
const LONG = 228;  // half of it, apart
const HALF = 40;   // and together
const WIDE = 42;   // from the axis to the outside
const FACE = .62;  // how far its front is turned to whoever looks

// One round: together, coming apart, apart, going back (s).
const TIMES = [2.6, 2.6, 5.2, 2.2];
const ROUND = TIMES.reduce((a, b) => a + b);
const TURNS = 13;  // how long its motion takes to come round

const ease = k => k < .5 ? 4 * k ** 3 : 1 - (2 - 2 * k) ** 3 / 2;
const clamp = k => Math.max(0, Math.min(1, k));

// How far apart it is, 0..1 and not yet eased, at a time.
function open(time) {
  const t = time % ROUND, [a, b, c, d] = TIMES;
  return t < a ? 0 : t < a + b ? (t - a) / b : t < a + b + c ? 1 : 1 - (t - a - b - c) / d;
}

function hero() {
  const view = document.querySelector('.float canvas'), words = document.querySelector('.intro');
  const thing = { yaw: 0, pitch: 0, spin: 0, left: 9 };
  let time = 0, came = 0, px = 0, py = 0, sx = 0, sy = 0, model;
  addEventListener('pointermove', e => {
    if (e.pointerType !== 'mouse') return;
    px = e.clientX / (innerWidth || 1) - .5;
    py = e.clientY / (innerHeight || 1) - .5;
  }, { passive: true });

  load('actuator').then(m => {
    for (const mesh of m.meshes) {
      const [along = 0, out = 0] = APART[mesh.name] ?? APART[mesh.name.replace(/\[?\d+\]?$/, '')] ?? [];
      const x = (mesh.lo[0] + mesh.hi[0]) / 2, y = (mesh.lo[1] + mesh.hi[1]) / 2, far = Math.hypot(x, y) || 1;
      mesh.apart = [x / far * out, y / far * out, along];
      // The outermost leave first, and come back last.
      mesh.wait = .3 * (1 - Math.abs(along) / 196);
    }
    model = m;
  }, console.warn);

  turnable(view, (x, y) => model && Math.abs(x - thing.x) < thing.w && Math.abs(y - thing.y) < thing.h ? thing : undefined);
  whileSeen(view, (dt, w, h) => {
    if (!model) return;
    const go = still() ? 0 : dt, soft = 1 - Math.exp(-dt * 4);
    time += go;
    came = reduced() ? 1 : Math.min(1, came + dt / 1.2);
    sx += ((still() ? 0 : px) - sx) * soft;
    sy += ((still() ? 0 : py) - sy) * soft;
    coast(thing, dt);
    // Left alone for a while, turned by hand it goes back to how it looks best.
    thing.left = thing.held ? 0 : thing.left + dt;
    if (thing.left > 2.5 && !thing.spin) {
      const back = Math.exp(-dt * 1.4);
      thing.yaw = (thing.yaw - Math.round(thing.yaw / (2 * Math.PI)) * 2 * Math.PI) * back;
      thing.pitch *= back;
    }

    // It fills what is beside the words, or on a narrow page what is over them. (Where it has little
    // width it lies aslant, for its length.)
    const beside = w >= 900, wide = beside ? w * .5 : w;
    thing.x = beside ? w * .235 : 0;
    const k = reduced() ? 1 : open(time), whole = ease(k);
    const top = view.getBoundingClientRect().top, from = 84, to = beside ? h - 48 : words.getBoundingClientRect().top - top - 6;
    const high = to - from, slant = wide < 760 ? .74 : .5;
    const fit = long => {
      const l = long * Math.cos(FACE), r = WIDE * (1 + .3 * long / LONG);
      return Math.min(wide * .47 / (l * Math.cos(slant) + r * (Math.sin(slant) + .5)), high / 2 / (l * Math.sin(slant) + r * Math.cos(slant)), 4.4);
    };
    const a = fit(HALF) * .92, b = fit(LONG) * (beside ? 1.17 : 1.06), scale = a + (b - a) * whole;
    const reach = 62 + (LONG + 8 - 62) * whole;
    thing.y = h / 2 - (from + to) / 2;
    thing.w = (HALF + (LONG - HALF) * whole) * scale;
    thing.h = WIDE * scale * 1.3;
    const on = 1 - (1 - came) ** 4;
    draw(view, w, h, {
      model, reach, r: reach * scale * (.8 + .2 * on), x: thing.x - sx * 24, y: thing.y + sy * 16 + (1 - on) * 90,
      yaw: TURN, pitch: FACE - thing.yaw - sx * .3 + (1 - on) * .7, roll: slant - Math.PI / 2 - thing.pitch * .8 + Math.sin(time * .5) * .02,
      phase: time / TURNS,
      apart: m => m.apart.map(v => v * ease(clamp((k - m.wait) / .7))),
    });
  });
}

// Which side of it is up: the one its light comes from.
const TURN = 2.2;

if (ready) hero();
