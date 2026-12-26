// The strongest of what lies on the way to the light. Every pass doubles how far has been looked, and light is lost with
// the way, so 8 passes are as good as 256 looks.
fn march(uv: vec2f, part: f32) -> vec4f {
    let far = px(v.length) * part;
    let a = src_at(uv).a;
    let b = src_at(uv - to_uv(towards(v.angle) * far)).a - part * v.fade;
    return vec4f(max(a, b));
}
fn a(uv: vec2f) -> vec4f { return march(uv, 0.5); }
fn b(uv: vec2f) -> vec4f { return march(uv, 0.25); }
fn c(uv: vec2f) -> vec4f { return march(uv, 0.125); }
fn d(uv: vec2f) -> vec4f { return march(uv, 0.0625); }
fn f(uv: vec2f) -> vec4f { return march(uv, 0.03125); }
fn g(uv: vec2f) -> vec4f { return march(uv, 0.015625); }
fn h(uv: vec2f) -> vec4f { return march(uv, 0.0078125); }
fn i(uv: vec2f) -> vec4f { return march(uv, 0.00390625); }
fn under(uv: vec2f) -> vec4f {
    let k = clamp(src_at(uv).a, 0.0, 1.0) * v.colour.a;
    return over(orig_at(uv), vec4f(v.colour.rgb * k, k));
}
