// The renderer knows how the camera shook and puts into e.turn how to undo it: moved in canvas heights of the whole picture,
// turned, and the logarithm of the size.
fn steady(uv: vec2f) -> vec4f {
    let high = (e.all.w - e.all.y) * e.size.y;
    let mid = (e.all.xy + e.all.zw) * 0.5;
    let p = (uv - mid) * e.size / high - e.turn.xy;
    let at = mid + rotated(p * exp(e.turn.w), -e.turn.z) * high / e.size;
    let edge = min(at - e.rect.xy, e.rect.zw - at) * e.size;
    return src_at(at) * clamp(min(edge.x, edge.y) + 1.0, 0.0, 1.0);
}
