// Draws the meshes in models/ (written by tools/landing-models). One WebGL context draws every
// view in turn and each is copied to its own 2D canvas, so a page can have as many as it likes.

// They look as they do in the app: what follows is `fs_mesh` of ui/src/viewer.rs, with
// its lights, which stay with the design as it is turned, and its camera.
const VERTEX = `#version 300 es
precision highp float;
layout(location=0) in vec3 at;
layout(location=1) in vec3 normal;
uniform mat4 pose, view;
uniform float scale;
out vec3 P, N;
void main() {
  vec4 p = pose * vec4(at * scale, 1.);
  P = p.xyz;
  N = mat3(pose) * normal;
  gl_Position = view * p;
}`;

const FRAGMENT = `#version 300 es
precision highp float;
in vec3 P, N;
uniform vec3 color, eye;
out vec4 ink;

vec3 linear(vec3 c) { return mix(pow((c + .055) / 1.055, vec3(2.4)), c / 12.92, lessThanEqual(c, vec3(.04045))); }
vec3 srgb(vec3 c) { return mix(1.055 * pow(c, vec3(1. / 2.4)) - .055, c * 12.92, lessThanEqual(c, vec3(.0031308))); }

void main() {
  vec3 n = normalize(N);
  vec3 hemi = mix(vec3(.76, .78, .82), vec3(1.), .5 * n.z + .5) * 1.6;
  vec3 key = normalize(vec3(1., -1.4, 2.)), fill = normalize(vec3(-1.5, 1., .6));
  float lit = max(dot(n, key), 0.);
  vec3 c = linear(color) * (hemi + 2.2 * lit + .7 * max(dot(n, fill), 0.)) / 3.14159;
  vec3 h = normalize(key + normalize(eye - P));
  c += pow(max(dot(n, h), 0.), 9.) * .16 * lit;
  ink = vec4(srgb(clamp(c, 0., 1.)), 1.);
}`;

// The dark line along each edge, a pixel wide, in front of the faces it is between. (The app mixes it
// in as light, at .55: as much as this on what is already a colour.)
const EDGE = VERTEX.replace('gl_Position = view * p;', 'gl_Position = view * p;\n  gl_Position.z -= .002 * gl_Position.w;');
const INK = `#version 300 es
precision highp float;
out vec4 ink;
void main() { ink = vec4(vec3(.02), .29); }`;

const mul = (a, b) => {
  const o = new Float32Array(16);
  for (let c = 0; c < 4; c++)
    for (let r = 0; r < 4; r++)
      o[c * 4 + r] = a[r] * b[c * 4] + a[4 + r] * b[c * 4 + 1] + a[8 + r] * b[c * 4 + 2] + a[12 + r] * b[c * 4 + 3];
  return o;
};
const move = (x, y, z) => new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, z, 1]);
const turnX = a => { const c = Math.cos(a), s = Math.sin(a); return new Float32Array([1, 0, 0, 0, 0, c, s, 0, 0, -s, c, 0, 0, 0, 0, 1]); };
const turnZ = a => { const c = Math.cos(a), s = Math.sin(a); return new Float32Array([c, s, 0, 0, -s, c, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]); };
const STILL = move(0, 0, 0);
// How wide the app's camera sees.
const FOV = 32 * Math.PI / 180;

const canvas = document.createElement('canvas');
const gl = canvas.getContext('webgl2', { alpha: true, antialias: true, powerPreference: 'high-performance' });
export const ready = Boolean(gl);

function link(vertex, fragment) {
  const p = gl.createProgram();
  for (const [type, src] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]]) {
    const s = gl.createShader(type);
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) console.warn(gl.getShaderInfoLog(s));
    gl.attachShader(p, s);
  }
  gl.linkProgram(p);
  const at = {};
  for (let i = 0; i < gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS); i++) {
    const { name } = gl.getActiveUniform(p, i);
    at[name] = gl.getUniformLocation(p, name);
  }
  return { p, at };
}

let main, edge;
if (gl) {
  main = link(VERTEX, FRAGMENT);
  edge = link(EDGE, INK);
  gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
  gl.enable(gl.DEPTH_TEST);
}

const rgb = hex => [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16) / 255);

// Where a model sits, and how far it reaches from there.
function measure(model) {
  const lo = [1e9, 1e9, 1e9], hi = [-1e9, -1e9, -1e9];
  for (const m of model.meshes)
    for (let i = 0; i < 3; i++) {
      lo[i] = Math.min(lo[i], m.lo[i]);
      hi[i] = Math.max(hi[i], m.hi[i]);
    }
  model.middle = lo.map((l, i) => (l + hi[i]) / 2);
  model.radius = Math.hypot(...lo.map((l, i) => hi[i] - l)) / 2;
  return model;
}

const kept = {};
export function load(name) {
  return kept[name] ??= (async () => {
    const reply = await fetch(`models/${name}.bin`);
    if (!reply.ok) throw new Error(`models/${name}.bin: ${reply.status}`);
    const file = await reply.arrayBuffer();
    const length = new Uint32Array(file, 0, 1)[0];
    const model = JSON.parse(new TextDecoder().decode(new Uint8Array(file, 4, length)));
    const from = 4 + length;
    const buffer = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.bufferData(gl.ARRAY_BUFFER, new Uint8Array(file, from), gl.STATIC_DRAW);
    for (const m of model.meshes) {
      m.scale = model.scale;
      m.vao = gl.createVertexArray();
      gl.bindVertexArray(m.vao);
      gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
      gl.enableVertexAttribArray(0);
      gl.vertexAttribPointer(0, 3, gl.SHORT, true, 12, m.v);
      gl.enableVertexAttribArray(1);
      gl.vertexAttribPointer(1, 3, gl.BYTE, true, 12, m.v + 8);
      const index = gl.createBuffer();
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, index);
      gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint8Array(file, from + m.i, m.count * (m.wide ? 4 : 2)), gl.STATIC_DRAW);
      m.edges = gl.createBuffer();
      gl.bindVertexArray(null);
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, m.edges);
      gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint8Array(file, from + m.e, m.lines * (m.wide ? 4 : 2)), gl.STATIC_DRAW);
      m.index = index;
      m.color = rgb(m.color);
      m.lo = [1e9, 1e9, 1e9];
      m.hi = [-1e9, -1e9, -1e9];
      const at = new Int16Array(file, from + m.v, m.n * 6);
      for (let i = 0; i < at.length; i++) {
        const k = i % 6;
        if (k > 2) continue;
        const x = at[i] / 32767 * m.scale;
        if (x < m.lo[k]) m.lo[k] = x;
        if (x > m.hi[k]) m.hi[k] = x;
      }
      if (m.pose !== undefined) {
        m.turns = new Int16Array(file, from + m.pose, m.poses * 10);
        m.goes = new Float32Array(file, from + m.pose, m.poses * 5);
      }
    }
    return measure(model);
  })();
}

// Where a part is, `k` of the way (0..1) round its motion.
function posed(m, k) {
  const f = (k - Math.floor(k)) * m.poses, a = Math.floor(f) % m.poses, b = (a + 1) % m.poses, t = f - Math.floor(f);
  const q = [0, 1, 2, 3].map(i => m.turns[a * 10 + i]);
  const to = [0, 1, 2, 3].map(i => m.turns[b * 10 + i]);
  const way = q.reduce((s, x, i) => s + x * to[i], 0) < 0 ? -1 : 1;
  const mix = q.map((x, i) => x + (way * to[i] - x) * t), size = Math.hypot(...mix);
  const [x, y, z, w] = mix.map(v => v / size);
  const [px, py, pz] = [2, 3, 4].map(i => m.goes[a * 5 + i] + (m.goes[b * 5 + i] - m.goes[a * 5 + i]) * t);
  return new Float32Array([
    1 - 2 * (y * y + z * z), 2 * (x * y + z * w), 2 * (x * z - y * w), 0,
    2 * (x * y - z * w), 1 - 2 * (x * x + z * z), 2 * (y * z + x * w), 0,
    2 * (x * z + y * w), 2 * (y * z - x * w), 1 - 2 * (x * x + y * y), 0,
    px, py, pz, 1]);
}

/*
 * Draw one on a 2D canvas, `width` by `height` CSS pixels:
 *   { model, x, y, r }         its middle from the canvas's (y up), and its radius, px
 *   { reach }                  what that radius is of it, mm (left out: all of it)
 *   { yaw, pitch, roll }       how it is turned; +z of the design is up
 *   { phase }                  how far round its motion, 0..1
 *   { apart(mesh) }            how far each part is from its place, mm
 */
export function draw(view, width, height, item) {
  const dpr = Math.min(devicePixelRatio || 1, 2);
  const w = Math.round(width * dpr), h = Math.round(height * dpr);
  if (!w || !h) return;
  if (view.width !== w || view.height !== h) [view.width, view.height] = [w, h];
  if (canvas.width < w || canvas.height < h) {
    canvas.width = Math.max(canvas.width, w);
    canvas.height = Math.max(canvas.height, h);
  }
  gl.viewport(0, 0, w, h);
  gl.clearColor(0, 0, 0, 0);
  gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
  const { model, x = 0, y = 0, r, reach = model.radius } = item;
  // Seen as the app shows it: from where it just fits.
  const away = reach / Math.sin(FOV / 2), near = away - reach * 1.2, far = away + reach * 1.2;
  let turned = turnZ(item.yaw ?? 0);
  turned = mul(turnX((item.pitch ?? 0) - Math.PI / 2), turned);
  turned = mul(turnZ(item.roll ?? 0), turned);
  const world = mul(move(0, 0, -away), mul(turned, move(...model.middle.map(v => -v))));
  const across = 2 * r / reach * away / width, up = 2 * r / reach * away / height;
  const proj = new Float32Array([
    across, 0, 0, 0, 0, up, 0, 0,
    -2 * x / width, -2 * y / height, (far + near) / (near - far), -1, 0, 0, 2 * far * near / (near - far), 0]);
  const seen = mul(proj, world), eye = model.middle.map((v, i) => v + turned[i * 4 + 2] * away);
  const poses = model.meshes.map(m => {
    const at = m.pose !== undefined && item.phase !== undefined ? posed(m, item.phase) : STILL;
    return item.apart ? mul(at, move(...item.apart(m))) : at;
  });
  for (const [prog, lines] of [[main, false], [edge, true]]) {
    gl.useProgram(prog.p);
    gl.uniformMatrix4fv(prog.at.view, false, seen);
    if (lines) gl.enable(gl.BLEND);
    else {
      gl.disable(gl.BLEND);
      gl.uniform3f(prog.at.eye, ...eye);
    }
    model.meshes.forEach((m, i) => {
      gl.bindVertexArray(m.vao);
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, lines ? m.edges : m.index);
      gl.uniformMatrix4fv(prog.at.pose, false, poses[i]);
      gl.uniform1f(prog.at.scale, m.scale);
      if (!lines) gl.uniform3fv(prog.at.color, m.color);
      gl.drawElements(lines ? gl.LINES : gl.TRIANGLES, lines ? m.lines : m.count, m.wide ? gl.UNSIGNED_INT : gl.UNSIGNED_SHORT, 0);
    });
  }
  gl.bindVertexArray(null);
  const paper = view.getContext('2d');
  paper.clearRect(0, 0, w, h);
  paper.drawImage(canvas, 0, canvas.height - h, w, h, 0, 0, w, h);
}

const calm = matchMedia('(prefers-reduced-motion: reduce)');
export const reduced = () => calm.matches;

// Calls tick(seconds since it was last drawn, width, height) for as long as the canvas is in view.
export function whileSeen(view, tick) {
  let seen = false, last = 0, asked = 0;
  const frame = now => {
    asked = 0;
    const dt = Math.min((now - last) / 1000, .05);
    last = now;
    tick(dt, view.clientWidth, view.clientHeight);
    ask();
  };
  const ask = () => { if (seen && !asked && !document.hidden) asked = requestAnimationFrame(frame); };
  new IntersectionObserver(([e]) => { seen = e.isIntersecting; last = performance.now(); ask(); }, { rootMargin: '80px' }).observe(view);
  document.addEventListener('visibilitychange', () => { last = performance.now(); ask(); });
}

// Turning by hand. `pick(x, y)` gives what is under the pointer, from the canvas's middle: it gets
// yaw and pitch added to, and keeps the spin it is let go with.
export function turnable(view, pick) {
  let held, at;
  const here = e => {
    const r = view.getBoundingClientRect();
    return [e.clientX - r.left - r.width / 2, r.height / 2 - e.clientY + r.top];
  };
  view.addEventListener('pointerdown', e => {
    held = pick(...here(e));
    if (!held) return;
    at = [e.clientX, e.clientY];
    held.held = true;
    held.spin = 0;
    view.setPointerCapture(e.pointerId);
    view.style.cursor = 'grabbing';
  });
  view.addEventListener('pointermove', e => {
    if (!held) {
      if (e.pointerType === 'mouse') view.style.cursor = pick(...here(e)) ? 'grab' : '';
      return;
    }
    const dx = e.clientX - at[0], dy = e.clientY - at[1];
    at = [e.clientX, e.clientY];
    held.yaw += dx * .01;
    held.pitch = Math.max(-1.4, Math.min(1.5, held.pitch + dy * .008));
    held.spin = held.spin * .6 + dx * .01 * 60 * .4;
  });
  const drop = () => {
    if (held) held.held = false;
    held = null;
    view.style.cursor = '';
  };
  view.addEventListener('pointerup', drop);
  view.addEventListener('pointercancel', drop);
}
// How much further one let go still turns.
export function coast(thing, dt) {
  if (thing.held || !thing.spin) return;
  thing.yaw += thing.spin * dt;
  thing.spin *= Math.exp(-dt * 2.2);
  if (Math.abs(thing.spin) < .01) thing.spin = 0;
}
