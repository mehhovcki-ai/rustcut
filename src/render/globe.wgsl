// Pictures of everything around a camera, shader.wgsl is in front of this. There u goes once around and v from straight up to straight
// down. Some of the values of a layer mean something else here:
// ax, depth, mask: three rows of a turn, from the way one looks to the world
// iris: what is seen (see model/globe.rs), how wide, and how many looks a pixel takes in each direction

const HALF = 3.14159265;

fn turned(d: vec3f) -> vec3f {
    return vec3f(dot(l.ax.xyz, d), dot(l.depth.xyz, d), dot(l.mask.xyz, d));
}
// where a direction is in the picture, and back
fn there(d: vec3f) -> vec2f {
    return vec2f(atan2(d.x, d.z) / (2.0 * HALF) + 0.5, asin(clamp(d.y / max(length(d), 1e-9), -1.0, 1.0)) / HALF + 0.5);
}
fn way(uv: vec2f) -> vec3f {
    let a = (uv - 0.5) * vec2f(2.0 * HALF, HALF);
    return vec3f(cos(a.y) * sin(a.x), sin(a.y), cos(a.y) * cos(a.x));
}
// its left and its right edge are the same place, and the sampler does not know that
fn round_at(at: vec2f) -> vec4f {
    let u = fract(at.x);
    let edge = 1.0 / l.texel.x;
    if u >= edge && u <= 1.0 - edge {
        return picture(vec2f(u, at.y));
    }
    let x = select(u + edge, u - 1.0 + edge, u > 0.5) / (2.0 * edge);
    return mix(picture(vec2f(1.0 - edge, at.y)), picture(vec2f(edge, at.y)), x);
}

@fragment fn globe_f(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let size = l.origin.zw;
    let n = i32(l.iris.z);
    let view = i32(l.iris.x);
    var sum = vec3f(0.0);
    for (var i = 0; i < n * n; i++) {
        let px = pos.xy + (vec2f(f32(i % n), f32(i / n)) + 0.5) / f32(n) - 0.5;
        var d = vec3f(0.0, 0.0, 1.0);
        if view == 3 {
            d = way(px / size);
        } else {
            let p = (px - size * 0.5) / (max(size.x, size.y) * 0.5) * l.iris.y;
            if view == 0 {
                d = vec3f(p, 1.0);
            } else {
                // twice as far from the middle is not twice the angle, so all of it fits on a plane and circles stay circles
                let r = max(length(p), 1e-6);
                let a = 2.0 * atan(r);
                d = vec3f(p / r * sin(a), cos(a));
            }
        }
        sum += round_at(there(turned(d))).rgb;
    }
    return vec4f(sum / f32(n * n), 1.0);
}

// A flat thing that stands somewhere around: it was drawn in the middle of the canvas, and is as large there as it is here.
@fragment fn panel_f(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let size = l.origin.zw;
    let d = turned(way(pos.xy / size));
    if d.z < 0.02 {
        return vec4f(0.0);
    }
    let at = d.xy / d.z * size.y / HALF / size + 0.5;
    if any(at < vec2f(0.0)) || any(at > vec2f(1.0)) {
        return vec4f(0.0);
    }
    return textureSampleLevel(t0, smp, at, 0.0);
}
