// The GPU passes of a frame; cpu.rs is the reference for what each computes.
// Vertices arrive already projected to (supersampled) pixels: x, y and a linear depth.

struct U {
    size: vec2<f32>,   // supersampled w, h
    dlo: f32,          // depth mapped to 0 in the depth buffer
    dscale: f32,       // 1 / (dhi - dlo)
    bg: vec4<f32>,     // background rgb, shadow strength
    clip: vec4<f32>,   // axis (-1: none), at, above (1/0), ghost alpha
    misc: vec4<f32>,   // contact scale, ss, shadow on (1/0), unused
    outline: vec4<f32>, // inner contour rgb, pixels per depth unit
};
@group(0) @binding(0) var<uniform> u: U;

struct Pass {
    dir: vec2<i32>,
    radius: i32,
    pad: i32,
};
@group(1) @binding(0) var t0: texture_2d<f32>;
@group(1) @binding(1) var t1: texture_2d<f32>;
@group(1) @binding(2) var t2: texture_2d<f32>;
@group(1) @binding(3) var t3: texture_2d<f32>;
@group(1) @binding(4) var<uniform> p: Pass;

const FAR: f32 = 1e30;
const NEAR_FAR: f32 = 1e29;

fn ndc(px: vec3<f32>) -> vec4<f32> {
    return vec4<f32>(px.x / u.size.x * 2.0 - 1.0, 1.0 - px.y / u.size.y * 2.0, clamp((px.z - u.dlo) * u.dscale, 0.0, 1.0), 1.0);
}

struct Targets {
    @location(0) color: vec4<f32>,
    @location(1) lin: vec4<f32>,
};

// ---- triangles: colour, linear depth, section cut ----

struct TriIn {
    @location(0) px: vec3<f32>,
    @location(1) world: vec3<f32>,
    @location(2) color: vec3<f32>,
};
struct TriOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) d: f32,
};

@vertex
fn vs_tri(i: TriIn) -> TriOut {
    var o: TriOut;
    o.pos = ndc(i.px);
    o.world = i.world;
    o.color = i.color;
    o.d = i.px.z;
    return o;
}

@fragment
fn fs_tri(o: TriOut) -> Targets {
    if u.clip.x >= 0.0 {
        let axis = i32(u.clip.x);
        var c = o.world.x;
        if axis == 1 { c = o.world.y; }
        if axis == 2 { c = o.world.z; }
        if (u.clip.z > 0.5 && c > u.clip.y) || (u.clip.z <= 0.5 && c < u.clip.y) {
            discard;
        }
    }
    return Targets(vec4<f32>(o.color, 1.0), vec4<f32>(o.d, 0.0, 0.0, 0.0));
}

// ---- flat colour: grid lines, edges (as quads), the shadow's footprint ----

struct FlatIn {
    @location(0) px: vec3<f32>,
    @location(1) color: vec3<f32>,
};
struct FlatOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec3<f32>,
};

@vertex
fn vs_flat(i: FlatIn) -> FlatOut {
    var o: FlatOut;
    o.pos = ndc(i.px);
    o.color = i.color;
    return o;
}

@fragment
fn fs_flat(o: FlatOut) -> Targets {
    return Targets(vec4<f32>(o.color, 1.0), vec4<f32>(0.0));
}

// A line instance as a quad: half its thickness each side, lengthened by as much at each end.
struct LineIn {
    @location(0) a: vec3<f32>,
    @location(1) b: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) tb: vec2<f32>,  // thickness, bias
};

@vertex
fn vs_line(i: LineIn, @builtin(vertex_index) k: u32) -> FlatOut {
    let d = i.b.xy - i.a.xy;
    let len = length(d);
    var u = vec2<f32>(1.0, 0.0);
    if len > 1e-6 {
        u = d / len;
    }
    let r = i.tb.x * 0.5;
    let n = vec2<f32>(-u.y, u.x) * r;
    // Corners: 0 a+n, 1 b+n, 2 b-n, 3 a+n, 4 b-n, 5 a-n.
    var at_b = k == 1u || k == 2u || k == 4u;
    var side = 1.0;
    if k == 2u || k == 4u || k == 5u {
        side = -1.0;
    }
    var p = i.a.xy - u * r;
    var z = i.a.z;
    if at_b {
        p = i.b.xy + u * r;
        z = i.b.z;
    }
    var o: FlatOut;
    o.pos = ndc(vec3<f32>(p + n * side, z - i.tb.y));
    o.color = i.color;
    return o;
}

@fragment
fn fs_mask(o: FlatOut) -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 0.0, 0.0, 0.0);
}

// ---- full-frame passes ----

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

// One box blur along `p.dir`, clipped at the borders, divided by the full width.
@fragment
fn fs_blur(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let c = vec2<i32>(pos.xy);
    let dims = vec2<i32>(textureDimensions(t0));
    var s = 0.0;
    for (var k = -p.radius; k <= p.radius; k++) {
        let q = c + p.dir * k;
        if q.x >= 0 && q.y >= 0 && q.x < dims.x && q.y < dims.y {
            s += textureLoad(t0, q, 0).x;
        }
    }
    return vec4<f32>(s / f32(2 * p.radius + 1), 0.0, 0.0, 0.0);
}

// The background, darkened by the blurred shadow mask (t0).
@fragment
fn fs_bg(@builtin(position) pos: vec4<f32>) -> Targets {
    var c = u.bg.rgb;
    if u.misc.z > 0.5 {
        c = c * (1.0 - u.bg.w * textureLoad(t0, vec2<i32>(pos.xy), 0).x);
    }
    return Targets(vec4<f32>(c, 1.0), vec4<f32>(FAR, 0.0, 0.0, 0.0));
}

// Ghosts (t2 colour, t3 depth) blended over the solid parts (t0, t1) where they are nearer;
// the depth buffer gets the nearer of the two, for the ghosts' edges.
struct CompOut {
    @location(0) color: vec4<f32>,
    @location(1) lin: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

@fragment
fn fs_composite(@builtin(position) pos: vec4<f32>) -> CompOut {
    let q = vec2<i32>(pos.xy);
    let ca = textureLoad(t0, q, 0).rgb;
    let la = textureLoad(t1, q, 0).x;
    let cg = textureLoad(t2, q, 0).rgb;
    let lg = textureLoad(t3, q, 0).x;
    var c = ca;
    if lg < la {
        c = ca * (1.0 - u.clip.w) + cg * u.clip.w;
    }
    let m = min(la, lg);
    var z = 1.0;
    if m < NEAR_FAR {
        z = clamp((m - u.dlo) * u.dscale, 0.0, 1.0);
    }
    var o: CompOut;
    o.color = vec4<f32>(c, 1.0);
    o.lin = vec4<f32>(m, 0.0, 0.0, 0.0);
    o.depth = z;
    return o;
}

fn depth_at(q: vec2<i32>) -> f32 {
    return textureLoad(t1, q, 0).x;
}

// Screen-space contact shading of the colour (t0) from the solid parts' depth (t1).
@fragment
fn fs_contact(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let q = vec2<i32>(pos.xy);
    let x = q.x;
    let y = q.y;
    let w = i32(u.size.x);
    let h = i32(u.size.y);
    let c = textureLoad(t0, q, 0).rgb;
    let z = depth_at(q);
    if z >= NEAR_FAR {
        return vec4<f32>(c, 1.0);
    }
    let scale = u.misc.x;
    let ss = i32(u.misc.y);
    var radii = array<i32, 3>(h / 100, h / 36, h / 16);
    var shade = 0.0;
    for (var k = 0; k < 3; k++) {
        let r = radii[k];
        if x < r || y < r || x + r >= w || y + r >= h {
            continue;
        }
        var ds = array<vec2<i32>, 4>(vec2<i32>(r, 0), vec2<i32>(0, r), vec2<i32>(r, r), vec2<i32>(-r, r));
        for (var j = 0; j < 4; j++) {
            let a = depth_at(q - ds[j]);
            let b = depth_at(q + ds[j]);
            if a < NEAR_FAR && b < NEAR_FAR {
                let reach = max(z - a, z - b) * scale / f32(r);
                let fade = clamp(2.0 - reach, 0.0, 1.0);
                shade += clamp((2.0 * z - a - b) * scale / f32(r), 0.0, 1.0) * fade;
            }
        }
    }
    var line = 0.0;
    if x >= ss && y >= ss && x + ss < w && y + ss < h {
        var ds = array<vec2<i32>, 4>(vec2<i32>(ss, 0), vec2<i32>(0, ss), vec2<i32>(ss, ss), vec2<i32>(-ss, ss));
        for (var j = 0; j < 4; j++) {
            let a = depth_at(q - ds[j]);
            let b = depth_at(q + ds[j]);
            if a < NEAR_FAR {
                line = max(line, clamp((z - a) * scale / f32(4 * ss) - 1.0, 0.0, 1.0));
            }
            if b < NEAR_FAR {
                line = max(line, clamp((z - b) * scale / f32(4 * ss) - 1.0, 0.0, 1.0));
            }
        }
    }
    return vec4<f32>(c * (1.0 - 0.035 * shade) * (1.0 - 0.22 * line), 1.0);
}

// A depth step (cpu.rs `step`): `a` much nearer, `b` carrying on as `z` does.
fn is_step(z: f32, a: f32, b: f32, ss: i32, scale: f32) -> bool {
    if a >= NEAR_FAR || b >= NEAR_FAR {
        return false;
    }
    let near = (z - a) * scale;
    let far = abs(b - z) * scale;
    return near > 2.0 * f32(ss) && far < 0.25 * near;
}

// Inner contours of a silhouette (cpu.rs `inner_contours`): colour (t0), depth (t1).
@fragment
fn fs_outline(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let q = vec2<i32>(pos.xy);
    let w = i32(u.size.x);
    let h = i32(u.size.y);
    let c = textureLoad(t0, q, 0).rgb;
    let z = depth_at(q);
    let ss = i32(u.misc.y);
    if z >= NEAR_FAR || q.x < ss || q.y < ss || q.x >= w - ss || q.y >= h - ss {
        return vec4<f32>(c, 1.0);
    }
    let scale = u.outline.w;
    var ds = array<vec2<i32>, 4>(vec2<i32>(ss, 0), vec2<i32>(0, ss), vec2<i32>(ss, ss), vec2<i32>(-ss, ss));
    for (var j = 0; j < 4; j++) {
        let a = depth_at(q - ds[j]);
        let b = depth_at(q + ds[j]);
        if is_step(z, a, b, ss, scale) || is_step(z, b, a, ss, scale) {
            return vec4<f32>(u.outline.rgb, 1.0);
        }
    }
    return vec4<f32>(c, 1.0);
}

// Box-filter `ss x ss` supersamples (t0) into one output pixel.
@fragment
fn fs_down(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let ss = i32(u.misc.y);
    let base = vec2<i32>(pos.xy) * ss;
    var acc = vec3<f32>(0.0);
    for (var dy = 0; dy < ss; dy++) {
        for (var dx = 0; dx < ss; dx++) {
            acc += textureLoad(t0, base + vec2<i32>(dx, dy), 0).rgb;
        }
    }
    return vec4<f32>(acc / f32(ss * ss), 1.0);
}
