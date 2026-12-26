// The new picture comes in over the old one, which gives way a little and gets darker.
fn slide(uv: vec2f) -> vec4f {
    let w = way_of(v.way);
    let into = uv - w * (now() - 1.0);
    let gone = uv - w * now() * v.along;
    var old = old_at(gone) * inside(gone, 1.0);
    // how far this pixel is from the new picture, in canvas heights
    let out = max(max(-into, into - 1.0), vec2f(0.0)) * e.size / e.size.y;
    let shadow = exp(-12.0 * length(out)) * 0.7 * smoothstep(0.0, 0.1, clock()) * (1.0 - smoothstep(0.9, 1.0, clock()));
    old = vec4f(old.rgb * (1.0 - v.shade * max(shadow, 0.6 * clamp(now(), 0.0, 1.0))), old.a);
    return cross(old, new_at(into), inside(into, 1.0));
}
