// One fragment per square. Nearest-neighbor scaling keeps the Bayer grid still
// and costs the same on a phone at 3x device resolution as it does at 1x.
(() => {
  const canvas = document.querySelector('.mesh');
  const toggle = document.querySelector('#motion');
  const gl = canvas.getContext('webgl2', { alpha: false, antialias: false, depth: false });
  if (!gl) return;
  canvas.addEventListener('webglcontextlost', () => {
    canvas.hidden = true;
    toggle.hidden = true;
  });

  const vertex = `#version 300 es
    void main() {
      vec2 p = vec2(gl_VertexID == 1 ? 3. : -1., gl_VertexID == 2 ? 3. : -1.);
      gl_Position = vec4(p, 0., 1.);
    }`;
  const fragment = `#version 300 es
    precision highp float;
    uniform vec2 size;
    uniform float phase;
    uniform float anchor;
    uniform float narrow;
    out vec4 color;

    // Analogous palette, with the deep red ends darkened to the page color.
    const vec3 ink[6] = vec3[6](
      vec3(16, 15, 17), vec3(122, 16, 28), vec3(232, 56, 44),
      vec3(255, 143, 43), vec3(255, 221, 176), vec3(16, 15, 17)
    );

    // The offset of each bit pair gives one quadrant of the Bayer matrix.
    float bayer8(ivec2 cell) {
      int rank = 0;
      for (int i = 0; i < 3; ++i) {
        int x = (cell.x >> i) & 1, y = (cell.y >> i) & 1;
        rank = 4 * rank + 2 * (x ^ y) + y;
      }
      return (float(rank) + .5) / 64.;
    }

    vec2 point(vec2 p, vec2 center, float stop) {
      vec2 d = (p - center) / .70;
      float w = 1. / (.015 + dot(d, d));
      return vec2(stop, 1.) * w * w;
    }

    void main() {
      vec2 uv = vec2(gl_FragCoord.x / size.x, 1. - gl_FragCoord.y / size.y);
      // Center the bright part under the buttons, including on narrow screens.
      vec2 p = vec2(uv.x, uv.y - anchor);
      float a = phase + 6.2831853 * (p.x + .25 * p.y);
      p.y += .062 * sin(a) + .029 * sin(2. * a + 1.1);
      p.x += .045 * cos(phase + 7. * p.y);
      vec2 mesh = point(p, vec2(.44, -.21), 0.)
                + point(p, vec2(.56, .50), 0.)
                + point(p, vec2(.0, -.15), 1.)
                + point(p, vec2(.14, .135), 3.84)
                + point(p, vec2(.78, .19), 2.)
                + point(p, vec2(1.02, .025), 3.86);
      float field = mesh.x / mesh.y;
      // Leave a quiet area for the headline at every phase.
      float edge = smoothstep(.10, .56, abs(uv.x - .5));
      float fall = mix(.29, .075, narrow) * edge;
      float y = uv.y - anchor + fall + .034 * sin(a) * edge;
      field *= smoothstep(-.075, .12, y) * (1. - smoothstep(.12, .54, p.y));
      field *= smoothstep(0., .13, uv.y) * (1. - smoothstep(.78, .99, uv.y));
      // Cumulative OKLab distances between the fixed swatches, normalized
      // to 4 at the lightest one. Use the OKLab interpolation fraction as
      // coverage so every cell stays exactly one ink.
      const float stop[6] = float[6](0., 1.1430, 2.2982, 3.1153, 4., 7.4697);
      int i = 0;
      for (int j = 1; j < 5; j++) {
        if (field >= stop[j]) i = j;
      }
      float coverage = (field - stop[i]) / (stop[i+1] - stop[i]);
      if (coverage > bayer8(ivec2(gl_FragCoord.xy))) i++;
      color = vec4(ink[i] / 255., 1.);
    }`;

  const program = gl.createProgram();
  for (const [type, src] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]]) {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, src);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    console.warn(gl.getProgramInfoLog(program));
    canvas.hidden = true;
    return;
  }
  gl.useProgram(program);
  const phase = gl.getUniformLocation(program, 'phase');
  const anchor = gl.getUniformLocation(program, 'anchor');
  const narrow = gl.getUniformLocation(program, 'narrow');
  const size = gl.getUniformLocation(program, 'size');
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  let visible = false, paused = false, time = 0, last = 0, request;

  function paint() {
    gl.uniform1f(phase, time * 2 * Math.PI / 23000);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  function frame(now) {
    if (now - last >= 1000 / 30) {
      time += now - last;
      last = now;
      paint();
    }
    request = requestAnimationFrame(frame);
  }

  function sync() {
    cancelAnimationFrame(request);
    toggle.hidden = canvas.hidden || reduced.matches;
    if (visible && !paused && !document.hidden && !reduced.matches) {
      last = performance.now();
      request = requestAnimationFrame(frame);
    }
  }

  toggle.addEventListener('click', () => {
    paused = !paused;
    document.body.classList.toggle('still', paused); // (The designs over it stop too.)
    toggle.setAttribute('aria-label', paused ? 'Play animation' : 'Pause animation');
    toggle.querySelector('use').setAttribute('href', '#icon-' + (paused ? 'play' : 'pause'));
    sync();
  });
  reduced.addEventListener('change', sync);
  document.addEventListener('visibilitychange', sync);
  new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    sync();
  }).observe(canvas);
  const under = document.querySelector('.intro .actions');
  function resize() {
    canvas.width = Math.round(canvas.clientWidth / 4.5);
    canvas.height = Math.round(canvas.clientHeight / 4.5);
    gl.viewport(0, 0, canvas.width, canvas.height);
    gl.uniform2f(size, canvas.width, canvas.height);
    gl.uniform1f(narrow, Math.max(0, Math.min(1, (990 - canvas.clientWidth) / 500)));
    gl.uniform1f(anchor, (under.getBoundingClientRect().bottom - canvas.getBoundingClientRect().top) / canvas.clientHeight);
    paint();
  }
  new ResizeObserver(resize).observe(canvas);
  resize();
})();
