// Counts the colours of a finished picture, then makes a chart of the counts. The lines and words around it are the window's.
// how.x is the chart, how.yz how many places of the picture are looked at, how.w how wide the counts are. They are 256 high.
// The chart itself can be smaller, as small as it is on screen. Made smaller there, lines would get lost.
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> bins: array<atomic<u32>>;
@group(0) @binding(2) var<uniform> how: vec4u;
@group(0) @binding(3) var chart: texture_storage_2d<rgba8unorm, write>;

const WAVE = 0u;
const PARADE = 1u;
const VECTOR = 2u;
const HISTOGRAM = 3u;
// behind the counts of all places: how many there are in a column, or the most that a tone has
const SUMS = 131072u;
const INK = array<vec3f, 3>(vec3f(1.0, 0.36, 0.32), vec3f(0.4, 0.9, 0.38), vec3f(0.36, 0.6, 1.0));

fn luma(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}
fn level(v: f32) -> u32 {
    return u32(round(clamp(v, 0.0, 1.0) * 255.0));
}
fn add(col: u32, row: u32, width: u32) {
    atomicAdd(&bins[row * width + col], 1u);
    atomicAdd(&bins[SUMS + col], 1u);
}

@compute @workgroup_size(8, 8)
fn count(@builtin(global_invocation_id) id: vec3u) {
    if any(id.xy >= how.yz) {
        return;
    }
    let c = textureLoad(picture, (id.xy * 2u + 1u) * textureDimensions(picture) / (2u * how.yz), 0).rgb;
    let width = how.w;
    if how.x == WAVE {
        add(id.x * width / how.y, 255u - level(luma(c)), width);
    } else if how.x == PARADE {
        for (var i = 0u; i < 3u; i++) {
            add(i * 171u + id.x * 170u / how.y, 255u - level(c[i]), width);
        }
    } else if how.x == VECTOR {
        // blue to the right, red up. The strongest colours there can be just fit in
        // a hair more than the middle, or rounding would spread the greys over four places
        let at = vec2f(0.5001) + 0.9 * vec2f((c.b - luma(c)) / 1.8556, (luma(c) - c.r) / 1.5748);
        let p = min(vec2u(at * 256.0), vec2u(255u));
        atomicAdd(&bins[p.y * width + p.x], 1u);
    } else {
        for (var i = 0u; i < 3u; i++) {
            let v = level(c[i]);
            let n = atomicAdd(&bins[i * 256u + v], 1u) + 1u;
            // black bars and burnt skies would press everything else flat
            if v > 0u && v < 255u {
                atomicMax(&bins[SUMS], n);
            }
        }
    }
}

// a single pixel can be seen, many are brighter
fn glow(n: u32, all: f32) -> f32 {
    return select(0.0, 0.22 + 0.78 * pow(min(f32(n) / max(all, 1.0), 1.0), 0.35), n > 0u);
}

// The most of all places that become one of the chart. Video has 220 tones, spread over 256 some are left out: such a gap
// between two neighbours is closed.
fn most(lo: vec2u, hi: vec2u) -> u32 {
    var n = 0u;
    for (var y = lo.y; y < hi.y; y++) {
        for (var x = lo.x; x < hi.x; x++) {
            let i = y * how.w + x;
            n = max(n, atomicLoad(&bins[i]));
            if how.x != VECTOR && y > 0u && y < 255u {
                n = max(n, min(atomicLoad(&bins[i - how.w]), atomicLoad(&bins[i + how.w])));
            }
        }
    }
    return n;
}

@compute @workgroup_size(8, 8)
fn paint(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(chart);
    if any(id.xy >= size) {
        return;
    }
    let all = vec2u(how.w, 256u);
    let lo = id.xy * all / size;
    let hi = max((id.xy + 1u) * all / size, lo + 1u);
    var ink = vec3f(0.0);
    if how.x == HISTOGRAM {
        let top = f32(max(atomicLoad(&bins[SUMS]), 1u));
        for (var i = 0u; i < 3u; i++) {
            var n = 0u;
            for (var v = lo.x / 2u; v < max(hi.x / 2u, lo.x / 2u + 1u); v++) {
                n = max(n, atomicLoad(&bins[i * 256u + v]));
                if v > 1u && v < 254u {
                    n = max(n, min(atomicLoad(&bins[i * 256u + v - 1u]), atomicLoad(&bins[i * 256u + v + 1u])));
                }
            }
            let high = min(sqrt(f32(n) / top), 1.0) * f32(size.y);
            ink += select(vec3f(0.0), INK[i] * 0.62, f32(size.y - 1u - id.y) < high);
        }
    } else if how.x == VECTOR {
        let p = (vec2f(lo + hi) * 0.5) / 256.0 - 0.5;
        let hue = vec3f(-1.5748 * p.y, 0.4681 * p.y - 0.1873 * p.x, 1.8556 * p.x);
        // a colour lies on one place, a cloud of them on thousands
        ink = clamp(0.62 + 1.1 * hue, vec3f(0.0), vec3f(1.0)) * glow(most(lo, hi), f32(how.y * how.z) / 256.0);
    } else {
        // where a small chart has a gap and a part of the parade in one, the part counts
        var sum = 0u;
        for (var x = lo.x; x < hi.x; x++) {
            sum = max(sum, atomicLoad(&bins[SUMS + x]));
        }
        let one = glow(most(lo, hi), f32(sum));
        ink = select(vec3f(0.86), INK[min(lo.x / 171u, 2u)], how.x == PARADE) * one;
    }
    ink = min(ink, vec3f(1.0));
    textureStore(chart, id.xy, vec4f(ink, max(ink.r, max(ink.g, ink.b))));
}
