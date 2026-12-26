// `older` runs once for every earlier picture, the oldest first: `src` is the sum so far, the picture comes in the place of
// the mask. e.turn.x is its number, 1 for the one just before now, e.turn.y how many there are.
fn faded() -> f32 {
    return pow(v.stay, e.turn.x);
}
fn older(uv: vec2f) -> vec4f {
    let c = textureSampleLevel(mask, smp, uv, 0.0) * faded();
    let first = e.turn.x >= e.turn.y;
    let sum = textureSampleLevel(src, smp, uv, 0.0);
    switch v.kind {
        case 1u: {
            return select(max(sum, c), c, first);
        }
        case 2u: {
            // darkness is what stays, so count how much is missing to white
            let dark = vec4f((textureSampleLevel(mask, smp, uv, 0.0).a - textureSampleLevel(mask, smp, uv, 0.0).rgb) * faded(), c.a);
            return select(max(sum, dark), dark, first);
        }
        default: {
            return select(sum + c, c, first);
        }
    }
}
fn done(uv: vec2f) -> vec4f {
    let c = orig_at(uv);
    let sum = src_at(uv);
    switch v.kind {
        case 1u: {
            return max(c, sum);
        }
        case 2u: {
            let a = max(c.a, sum.a);
            return vec4f(max(min(c.rgb, vec3f(a) - sum.rgb), vec3f(0.0)), a);
        }
        default: {
            var all = 1.0;
            for (var i = 1; i <= 32; i++) {
                if f32(i) <= round(v.copies) {
                    all += pow(v.stay, f32(i));
                }
            }
            return (c + sum) / all;
        }
    }
}
