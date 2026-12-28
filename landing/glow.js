// Behind the features, the hero's dithered light: a shape and colors of its own for each, and one turns
// into the next as they change. One fragment per square, as in mesh.js.

// Each feature's inks, from the dimmest. (Its shape is the case of the same number in `shape`.)
const INKS = [
  [[42, 27, 88], [96, 64, 196], [168, 138, 250]],
  [[14, 38, 90], [36, 96, 208], [118, 176, 250]],
  [[8, 54, 58], [18, 126, 122], [112, 212, 194]],
  [[80, 46, 8], [188, 120, 20], [250, 198, 86]],
  [[98, 14, 30], [208, 46, 52], [250, 126, 98]],
  [[104, 36, 10], [222, 88, 30], [250, 174, 88]],
  [[12, 60, 32], [34, 138, 76], [132, 218, 142]],
];
const SIDE = 4.5, TURN = 450; // A square's side, in pixels; how fast one turns into another, in ms.

const VERTEX = `#version 300 es
void main() {
  gl_Position = vec4(gl_VertexID == 1 ? 3. : -1., gl_VertexID == 2 ? 3. : -1., 0., 1.);
}`;
const FRAGMENT = `#version 300 es
precision highp float;
uniform vec2 size;
uniform float t, narrow, there, much[7];
uniform vec3 ink[3];
uniform vec4 words; // Where they are: left, top, right and bottom, in squares.
out vec4 color;

float bayer8(ivec2 cell) {
  int rank = 0;
  for (int i = 0; i < 3; ++i) {
    int x = (cell.x >> i) & 1, y = (cell.y >> i) & 1;
    rank = 4 * rank + 2 * (x ^ y) + y;
  }
  return (float(rank) + .5) / 64.;
}

// How bright it is at uv (down from the top left), 0 to 1. p is that from the middle, in heights.
float shape(int k, vec2 uv, vec2 p) {
  float wide = size.x / size.y;
  if (k == 0) { // Two soft clouds, talking across the page.
    vec2 a = (uv - vec2(.10 + .03 * sin(t), .98)) * vec2(min(wide, 1.2), 1.), b = (uv - vec2(.92, .03 + .03 * cos(t))) * vec2(min(wide, 1.2), 1.);
    return exp(-dot(a, a) * 9.) + .8 * exp(-dot(b, b) * 11.);
  }
  if (k == 1) { // Ridges with a twist.
    float rib = .5 + .5 * sin(uv.x * mix(34., 15., narrow) + 7. * uv.y + t * 1.5);
    return smoothstep(.55, 1.05, uv.y + .12 * sin(uv.x * 5. - t)) * (.3 + .7 * rib) + .5 * smoothstep(.3, -.05, uv.y) * rib * uv.x;
  }
  if (k == 2) { // Holes in rows.
    vec2 g = fract(p * 7. + vec2(t * .12, 0.)) - .5;
    float hole = smoothstep(.40, .26, length(g));
    return hole * (smoothstep(.55, 1., uv.y + .25 * uv.x - .1) + smoothstep(.5, 0., uv.y + .5 * (1. - uv.x)));
  }
  if (k == 3) { // Three arcs going round.
    vec2 d = p - mix(vec2(.22, 0.), vec2(0., .1), narrow);
    float r = (length(d) - mix(.62, .40, narrow)) / .13;
    return exp(-r * r) * smoothstep(-.3, 1., cos(3. * atan(d.y, d.x) - 2.4 * t));
  }
  if (k == 4) { // A band under load, worst in one place.
    float off = (uv.y - .92 + .62 * uv.x + .05 * sin(uv.x * 6. + t)) / .20;
    vec2 d = (uv - vec2(.05, .92)) * vec2(min(wide, 1.2), 1.);
    return exp(-off * off) * .5 + exp(-dot(d, d) * 14.) * (.5 + .2 * sin(2.6 * t));
  }
  if (k == 5) { // Heat, rising.
    float x = uv.x * mix(9., 4., narrow);
    float high = .30 + .10 * sin(x + t) + .07 * sin(2.3 * x - 1.7 * t) + .05 * sin(4.1 * x + 2.3 * t);
    return pow(clamp((uv.y - 1. + high) / high, 0., 1.), 1.4) * 1.1;
  }
  // Laid down in layers.
  float layer = floor((1. - uv.y) * 26.), end = .96 - layer * .085 + .06 * sin(layer * 2.4 + t);
  return smoothstep(end + .05, end - .25, uv.x) * step(.22, fract((1. - uv.y) * 26.)) * .75
       + smoothstep(.72, 1.1, uv.x) * smoothstep(.35, 0., uv.y);
}

void main() {
  vec2 uv = vec2(gl_FragCoord.x, size.y - gl_FragCoord.y) / size;
  vec2 p = (uv - .5) * vec2(size.x / size.y, 1.);
  float field = 0.;
  for (int k = 0; k < 7; k++) if (much[k] > .002) field += much[k] * shape(k, uv, p);
  // It is gone where the section ends.
  field *= smoothstep(0., .10, uv.y) * smoothstep(1., .93, uv.y);
  field = min(field * 1.5, 2.99) * there;
  // Behind the words no more than a fifth of the squares are lit, and those dimly.
  vec2 at = uv * size;
  float off = length(max(max(words.xy - at, at - words.zw), 0.));
  field = mix(min(field * .25, .2), field, smoothstep(3., 26., off));
  int i = int(field);
  if (field - float(i) > bayer8(ivec2(gl_FragCoord.xy))) i++;
  color = vec4(i == 0 ? vec3(16, 15, 17) / 255. : ink[i - 1], 1.);
}`;

// Puts it in `stage`. What it returns turns it into feature `i`'s, `how` much of it there: 0 to 1.
export function glow(stage) {
  const canvas = document.createElement('canvas');
  const gl = canvas.getContext('webgl2', { alpha: false, antialias: false, depth: false });
  if (!gl) return () => {};
  const program = gl.createProgram();
  for (const [type, text] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]]) {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, text);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    console.warn(gl.getProgramInfoLog(program));
    return () => {};
  }
  gl.useProgram(program);
  canvas.className = 'glow';
  canvas.setAttribute('aria-hidden', 'true');
  canvas.addEventListener('webglcontextlost', () => canvas.remove());
  stage.prepend(canvas);

  const at = Object.fromEntries(['size', 't', 'narrow', 'there', 'much', 'ink', 'words'].map(n => [n, gl.getUniformLocation(program, n)]));
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  const much = new Float32Array(INKS.length);
  let on = 0, there = 0, drawn = 0, time = 0, last = 0, seen = false, asked = 0;
  much[0] = 1;

  // Where feature `on`'s title and subtitle are.
  function measure() {
    const text = stage.querySelectorAll('article')[on].firstElementChild, all = canvas.getBoundingClientRect();
    const box = text.getBoundingClientRect(), k = canvas.height / all.height;
    gl.uniform4f(at.words, (box.left - all.left) * k, (text.querySelector('h3').getBoundingClientRect().top - all.top) * k,
      (box.right - all.left) * k, (text.querySelector('p').getBoundingClientRect().bottom - all.top) * k);
  }

  function paint() {
    gl.uniform1f(at.t, time / 2200);
    gl.uniform1fv(at.much, much);
    gl.uniform1f(at.there, drawn = there);
    gl.uniform3fv(at.ink, [0, 1, 2].flatMap(i => [0, 1, 2].map(c => INKS.reduce((sum, inks, k) => sum + much[k] * inks[i][c] / 255, 0))));
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }
  function frame(now) {
    asked = requestAnimationFrame(frame);
    if (now - last < 1000 / 31) return;
    const dt = Math.min(now - last, 100);
    last = now;
    const still = document.body.classList.contains('still');
    if (still && much[on] > .999 && drawn === there) return;
    if (!still) time += dt;
    // (They add up to one all the while, so the colors do too.)
    much.forEach((m, k) => { much[k] += ((k === on) - m) * (1 - Math.exp(-dt / TURN)); });
    paint();
  }
  function sync() {
    cancelAnimationFrame(asked);
    if (!seen || document.hidden) return;
    if (calm.matches) {
      much.forEach((_, k) => { much[k] = +(k === on); });
      paint();
    } else asked = requestAnimationFrame(frame);
  }
  new IntersectionObserver(([e]) => { seen = e.isIntersecting; sync(); }).observe(canvas);
  document.addEventListener('visibilitychange', sync);
  calm.addEventListener('change', sync);
  new ResizeObserver(() => {
    if (!stage.clientHeight) return;
    canvas.style.width = `${document.documentElement.clientWidth}px`;
    canvas.width = Math.round(document.documentElement.clientWidth / SIDE);
    canvas.height = Math.round(stage.clientHeight / SIDE);
    gl.viewport(0, 0, canvas.width, canvas.height);
    gl.uniform2f(at.size, canvas.width, canvas.height);
    gl.uniform1f(at.narrow, +(innerWidth <= 760));
    measure();
    paint();
  }).observe(stage);
  document.fonts.ready.then(measure);
  return (i, how) => {
    if (i === on && how === there) return;
    if (i !== on) {
      on = i;
      measure();
    }
    there = how;
    if (calm.matches) sync();
  };
}
