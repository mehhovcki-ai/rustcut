// Who stays is known for a smaller picture, as lines: how opaque a pixel is by how bright it is. So the edge follows every hair of
// the picture as it is here. `mask` holds these lines in all passes but the last, e.turn.xy says whether the picture is mirrored.
// Then what shone through at the edge goes: the less of a pixel stays, the more it gets the colour of what surely stays close by.
// Taking out the colour behind instead, as the green screen does, needs a matte that is exact, and left bright lines here.

fn stays(uv: vec2f) -> f32 {
    let q = (uv - e.all.xy) / (e.all.zw - e.all.xy);
    let line = textureSampleLevel(mask, smp, mix(q, 1.0 - q, e.turn.xy), 0.0).rg;
    let m = clamp(line.x * dot(pure(orig_at(uv)), vec3f(1.0 / 3.0)) + line.y, 0.0, 1.0);
    return select(m, 1.0 - m, v.keep == 1u);
}

// the colours that surely stay, and how much of them there is
fn inside(uv: vec2f) -> vec4f {
    let c = orig_at(uv);
    return vec4f(pure(c), 1.0) * c.a * smoothstep(0.9, 1.0, stays(uv));
}
fn spread(uv: vec2f, way: vec2f) -> vec4f {
    var sum = vec4f(0.0);
    var all = 0.0;
    for (var i = -16; i <= 16; i++) {
        let k = bell(f32(i) / 17.0);
        sum += k * src_at(uv + to_uv(way * f32(i) / 16.0 * px(0.03)));
        all += k;
    }
    return sum / all;
}
fn across(uv: vec2f) -> vec4f {
    return spread(uv, vec2f(1.0, 0.0));
}
fn down(uv: vec2f) -> vec4f {
    return spread(uv, vec2f(0.0, 1.0));
}

// the colour of what stays close by, and what stays. A hair far from everything keeps its own
fn again(uv: vec2f) -> vec4f {
    let near = src_at(uv);
    return vec4f(mix(pure(orig_at(uv)), near.rgb / max(near.a, 1e-4), smoothstep(0.0, 0.05, near.a)), stays(uv));
}

// the edge moves by taking the least or the most around
fn thin(uv: vec2f) -> vec4f {
    var m = src_at(uv);
    if v.shrink != 0.0 {
        for (var i = 0; i < 48; i++) {
            let s = src_at(uv + to_uv(flower(i, 48.0) * px(abs(v.shrink)))).a;
            m.a = select(max(m.a, s), min(m.a, s), v.shrink > 0.0);
        }
    }
    return m;
}

fn cut_out(uv: vec2f) -> vec4f {
    let c = orig_at(uv);
    let near = src_at(uv);
    var m = near.a;
    if v.soft > 0.0 {
        var all = 1.0;
        for (var i = 0; i < 48; i++) {
            let at = flower(i, 48.0);
            let k = bell(length(at));
            m += k * src_at(uv + to_uv(at * px(v.soft))).a;
            all += k;
        }
        m /= all;
    }
    let a = m * c.a;
    if v.view == 1u {
        return vec4f(vec3f(a), 1.0);
    }
    return vec4f(mix(pure(c), near.rgb, v.spill * (1.0 - m)) * a, a);
}
