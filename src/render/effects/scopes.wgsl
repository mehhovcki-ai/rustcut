// Read the *displayed* full-range preview, before any file encoding or UI.
// scope.x follows Scope in scopes.rs. scope.yz are the sample grid dimensions.
@group(0) @binding(0) var frame: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> bins: array<atomic<u32>>;
@group(0) @binding(2) var<uniform> scope: vec4u;
@group(0) @binding(3) var chart: texture_storage_2d<rgba8unorm, write>;

const WAVE = 0u;
const PARADE = 1u;
const VECTOR = 2u;
const HIST = 3u;
const FALSE_COLOUR = 4u;
const CLIPPING = 5u;
const SIZE = vec2u(512, 256);
const GREY = vec3f(0.2126, 0.7152, 0.0722);
const RGB = array<vec3f, 3>(vec3f(1, .32, .25), vec3f(.28, 1, .6), vec3f(.3, .64, 1));
const BARS = array<vec3f, 6>(vec3f(1,0,0), vec3f(0,1,0), vec3f(0,0,1), vec3f(0,1,1), vec3f(1,0,1), vec3f(1,1,0));

fn pixel(uv: vec2f) -> vec3f {
    let n = textureDimensions(frame);
    return textureLoad(frame, min(vec2u(uv * vec2f(n)), n - 1u), 0).rgb;
}

fn at(p: vec2u) -> u32 {
    return p.y * SIZE.x + p.x;
}

fn height(v: f32) -> u32 {
    // Leave room for the line even at the ends of the scale.
    return 252u - u32(round(clamp(v, 0., 1.) * 249.));
}

fn chroma(rgb: vec3f) -> vec2f {
    let luma = dot(rgb, GREY);
    // Cb to the right, Cr up. Reserve the outside 5% for the targets.
    return vec2f(.5) + .9 * (rgb.br - luma) / vec2f(1.8556, -1.5748);
}

@compute @workgroup_size(8, 8)
fn count(@builtin(global_invocation_id) id: vec3u) {
    if any(id.xy >= scope.yz) { return; }
    let uv = (vec2f(id.xy) + .5) / vec2f(scope.yz);
    let rgb = pixel(uv);
    switch scope.x {
        case WAVE: {
            let p = vec2u(u32(uv.x * 512.), height(dot(rgb, GREY)));
            atomicAdd(&bins[at(p)], 1u);
        }
        case PARADE: {
            for (var c = 0u; c < 3u; c++) {
                let x = u32((uv.x + f32(c)) * 170.);
                atomicAdd(&bins[at(vec2u(x, height(rgb[c])))], 1u);
            }
        }
        case VECTOR: {
            atomicAdd(&bins[at(vec2u(chroma(rgb) * vec2f(SIZE)))], 1u);
        }
        case HIST: {
            for (var c = 0u; c < 3u; c++) {
                let i = 256u * c + u32(round(rgb[c] * 255.));
                let n = atomicAdd(&bins[i], 1u) + 1u;
                atomicMax(&bins[768u], n);
            }
        }
        default: {}
    }
}

fn distribution(p: vec2u, uv: vec2f) -> vec3f {
    let axis = abs(uv - .5);
    let grid = abs(fract(uv * 4. + .5) - .5);
    var bg = vec3f(.055, .065, .08);
    if scope.x == VECTOR {
        if axis.x < .0025 || axis.y < .003 || abs(length(axis) - .45) < .0025 {
            bg += .16;
        }
        // Six reference boxes for 75% colour bars.
        for (var i = 0u; i < 6u; i++) {
            let a = BARS[i];
            let d = abs(uv - chroma(.75 * a));
            if abs(max(d.x, d.y) - .021) < .003 {
                bg += .1 + .55 * a;
            }
        }
    } else if grid.x < .006 || grid.y < .009 {
        bg += .105;
    }
    if scope.x == HIST {
        let peak = f32(max(1u, atomicLoad(&bins[768u])));
        var bars = vec3f(0.);
        for (var c = 0u; c < 3u; c++) {
            let n = atomicLoad(&bins[256u * c + p.x / 2u]);
            if uv.y >= 1. - sqrt(f32(n) / peak) {
                bars[c] = .86;
            }
        }
        return bg + bars;
    }
    var ink = vec3f(.82, 1., .94);
    if scope.x == PARADE {
        ink = RGB[min(2u, p.x / 170u)];
        if p.x % 170u < 2u { bg += .26; }
    }
    // Thicken narrow traces so they survive a small inspector panel.
    var n = 0u;
    let dx = select(0, 2, scope.x == VECTOR);
    for (var x = -dx; x <= dx; x++) {
        for (var y = -1; y <= 1; y++) {
            let q = clamp(vec2i(p) + vec2i(x, y), vec2i(0), vec2i(SIZE) - 1);
            n = max(n, atomicLoad(&bins[at(vec2u(q))]));
        }
    }
    if n > 0u {
        bg += ink * min(1., .32 + .115 * log2(f32(n)));
    }
    return bg;
}

fn exposure(y: f32) -> vec3f {
    if y < .03 { return vec3f(.32, .12, .68); }
    if y < .1 { return vec3f(.05, .43, .95); }
    if y >= .97 { return vec3f(1., .15, .12); }
    if y >= .9 { return vec3f(1., .88, .2); }
    if y >= .4 && y <= .45 { return vec3f(.24, .89, .42); }
    return vec3f(y);
}

fn warning(p: vec2u, y: f32) -> vec3f {
    // Don't miss isolated clipped pixels when scaling down. Examine all
    // source pixels in each tile, including the last row and column.
    let n = textureDimensions(frame);
    let first = p * n / SIZE;
    let end = max(first + 1u, (p + 1u) * n / SIZE);
    var low = false;
    var high = false;
    for (var row = first.y; row < end.y; row++) {
        for (var col = first.x; col < end.x; col++) {
            let rgb = textureLoad(frame, vec2u(col, row), 0).rgb;
            if scope.x == CLIPPING {
                low = low || any(rgb <= vec3f(0.));
                high = high || any(rgb >= vec3f(1.));
            } else {
                let value = dot(rgb, GREY) * 255.;
                low = low || value < 15.999;
                high = high || value > 235.001;
            }
        }
    }
    // Opposite stripe directions distinguish low and high without colour.
    let up = (p.x + p.y) % 12u < 5u;
    let down = (p.x + 264u - p.y) % 12u < 5u;
    if low && high { return select(vec3f(.66, .16, .95), vec3f(1.), up || down); }
    if low { return select(vec3f(.09, .45, 1.), vec3f(.04, .18, .45), up); }
    if high { return select(vec3f(.97, .23, .08), vec3f(1., .78, .45), down); }
    return vec3f(.12 + .72 * y);
}

@compute @workgroup_size(8, 8)
fn paint(@builtin(global_invocation_id) id: vec3u) {
    let p = id.xy;
    let uv = (vec2f(p) + .5) / vec2f(SIZE);
    var c: vec3f;
    if scope.x < FALSE_COLOUR {
        c = distribution(p, uv);
    } else {
        let y = dot(pixel(uv), GREY);
        if scope.x == FALSE_COLOUR {
            c = exposure(y);
        } else {
            c = warning(p, y);
        }
    }
    textureStore(chart, p, vec4f(c, 1.));
}
