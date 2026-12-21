// Те же формулы, что в cpu.rs: менять вместе. Совпадение проверяет tests/backends.rs.

struct Instance {
    rect: vec4f,
    radii: vec4f,
    matrix: vec4f,
    place: vec4f,
    color: vec4f,
    extra: vec4f,
    source: vec4f,
    gradient: vec4f,
    scissor: vec4f,
    clip_rect: vec4f,
    clip_radii: vec4f,
    clip_matrix: vec4f,
    clip_place: vec4f,
}

@group(0) @binding(0) var<uniform> viewport: vec4f;
@group(0) @binding(1) var<storage, read> instances: array<Instance>;
@group(0) @binding(2) var ramps: texture_2d<f32>;
@group(1) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(1) var smooth_sampler: sampler;

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) local: vec2f,
    @location(1) @interpolate(flat) index: u32,
}

@vertex
fn vs_main(@builtin(vertex_index) corner: u32, @builtin(instance_index) index: u32) -> Vertex {
    let it = instances[index];
    var pad = 1.0 / it.place.w;
    if it.place.z == 2.0 {
        pad += it.extra.x * 3.0;
    }
    let unit = vec2f(f32(corner & 1u), f32(corner >> 1u));
    let local = it.rect.xy - pad + unit * (it.rect.zw + pad * 2.0);
    let device = vec2f(
        it.matrix.x * local.x + it.matrix.z * local.y + it.place.x,
        it.matrix.y * local.x + it.matrix.w * local.y + it.place.y,
    );
    var out: Vertex;
    out.position = vec4f(device.x / viewport.x * 2.0 - 1.0, 1.0 - device.y / viewport.y * 2.0, 0.0, 1.0);
    out.local = local;
    out.index = index;
    return out;
}

/// Доля точки экрана внутри прямоугольника со скруглёнными углами.
fn coverage(p: vec2f, rect: vec4f, radii: vec4f, unit: f32) -> f32 {
    let lo = p - rect.xy;
    let hi = rect.zw - lo;
    let right = lo.x > hi.x;
    let bottom = lo.y > hi.y;
    let radius = select(select(radii.x, radii.y, right), select(radii.w, radii.z, right), bottom);
    let near = min(lo, hi);
    let d = radius - near;
    if radius > 0.0 && d.x > 0.0 && d.y > 0.0 {
        return clamp(0.5 - (length(d) - radius) * unit, 0.0, 1.0);
    }
    let part = clamp(min(lo * unit, vec2f(0.5)) + min(hi * unit, vec2f(0.5)), vec2f(0.0), vec2f(1.0));
    return part.x * part.y;
}

fn erf(x: vec2f) -> vec2f {
    let s = sign(x);
    let a = abs(x);
    var y = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    y *= y;
    return s - s / (y * y);
}

fn shadow(point: vec2f, rect: vec4f, radius: f32, sigma: f32) -> f32 {
    let half = rect.zw * 0.5;
    let p = point - rect.xy - half;
    let start = clamp(-3.0 * sigma, p.y - half.y, p.y + half.y);
    let end = clamp(3.0 * sigma, p.y - half.y, p.y + half.y);
    let step = (end - start) / 4.0;
    var y = start + step * 0.5;
    var value = 0.0;
    for (var i = 0; i < 4; i++) {
        let delta = min(half.y - radius - abs(p.y - y), 0.0);
        let curved = half.x - radius + sqrt(max(0.0, radius * radius - delta * delta));
        let part = erf((p.x + vec2f(-curved, curved)) * (0.70710678 / sigma));
        let weight = exp(-(y * y) / (2.0 * sigma * sigma)) / (2.5066283 * sigma);
        value += (part.y - part.x) * 0.5 * weight * step;
        y += step;
    }
    return clamp(value, 0.0, 1.0);
}

@fragment
fn fs_main(v: Vertex) -> @location(0) vec4f {
    let it = instances[v.index];
    let at = v.position.xy;
    let inside = at.x > it.scissor.x && at.y > it.scissor.y && at.x < it.scissor.z && at.y < it.scissor.w;
    let unit = it.place.w;
    var alpha = 0.0;
    if it.place.z == 2.0 {
        alpha = shadow(v.local, it.rect, it.radii.x, it.extra.x);
    } else {
        alpha = coverage(v.local, it.rect, it.radii, unit);
    }
    if it.place.z == 1.0 {
        let inner = vec4f(it.rect.xy + it.extra.xy, it.rect.zw - it.extra.xy - it.extra.zw);
        if inner.z > 0.0 && inner.w > 0.0 {
            let e = it.extra;
            let sides = vec4f(max(e.x, e.y), max(e.z, e.y), max(e.z, e.w), max(e.x, e.w));
            alpha = max(alpha - coverage(v.local, inner, max(it.radii - sides, vec4f(0.0)), unit), 0.0);
        }
    }
    var color = it.color;
    if it.gradient.x > 0.0 {
        var t = 0.0;
        if it.gradient.x == 1.0 {
            let d = it.source.zw - it.source.xy;
            t = dot(v.local - it.source.xy, d) / max(dot(d, d), 1e-6);
        } else {
            t = length((v.local - it.source.xy) / it.source.zw);
        }
        let texel = vec2i(i32(round(clamp(t, 0.0, 1.0) * 255.0)), i32(it.gradient.y));
        color = textureLoad(ramps, texel, 0) * it.gradient.z;
    }
    let uv = it.source.xy + clamp((v.local - it.rect.xy) / it.rect.zw, vec2f(0.0), vec2f(1.0)) * it.source.zw;
    let texel = textureSampleLevel(image, smooth_sampler, uv, 0.0);
    if it.place.z == 3.0 {
        color *= texel;
    }
    if it.clip_place.z > 0.0 {
        let p = vec2f(
            it.clip_matrix.x * at.x + it.clip_matrix.z * at.y + it.clip_place.x,
            it.clip_matrix.y * at.x + it.clip_matrix.w * at.y + it.clip_place.y,
        );
        alpha *= coverage(p, it.clip_rect, it.clip_radii, it.clip_place.w);
    }
    return select(vec4f(0.0), color * alpha, inside);
}
