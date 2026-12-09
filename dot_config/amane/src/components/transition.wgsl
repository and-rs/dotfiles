fn interleaved_gradient(cell: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(cell, vec2<f32>(0.06711056, 0.00583715))));
}

const BAYER = array<u32, 16>(0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5);

fn bayer(cell: vec2<u32>) -> f32 {
    return (f32(BAYER[(cell.y & 3u) * 4u + (cell.x & 3u)]) + 0.5) / 16.0;
}

fn white_noise(cell: vec2<f32>) -> f32 {
    let p = fract(cell.xyx * 0.1031);
    let mixed = p + dot(p, p.yzx + 33.33);
    return fract((mixed.x + mixed.y) * mixed.z);
}

const DIAGONAL = 0.70710678;
const GRADIENTS = array<vec2<f32>, 8>(
    vec2<f32>(1.0, 0.0), vec2<f32>(DIAGONAL, DIAGONAL),
    vec2<f32>(0.0, 1.0), vec2<f32>(-DIAGONAL, DIAGONAL),
    vec2<f32>(-1.0, 0.0), vec2<f32>(-DIAGONAL, -DIAGONAL),
    vec2<f32>(0.0, -1.0), vec2<f32>(DIAGONAL, -DIAGONAL),
);

fn simplex_corner(cell: vec2<f32>, offset: vec2<f32>) -> f32 {
    let gradient = GRADIENTS[u32(white_noise(cell) * 8.0)];
    // Fade by distance from the corner, independent of direction.
    let falloff = max(0.5 - dot(offset, offset), 0.0);
    let weight = falloff * falloff;
    return weight * weight * dot(gradient, offset);
}

fn simplex_noise(point: vec2<f32>) -> f32 {
    // Skew into a square grid to locate the triangle, then unskew its corners.
    let skew = 0.3660254;
    let unskew = 0.21132487;
    let cell = floor(point + (point.x + point.y) * skew);
    let first = point - cell + (cell.x + cell.y) * unskew;
    let middle = select(vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), first.x > first.y);
    let second = first - middle + unskew;
    let third = first - 1.0 + 2.0 * unskew;
    return 70.0 * (simplex_corner(cell, first)
        + simplex_corner(cell + middle, second)
        + simplex_corner(cell + 1.0, third));
}

fn refracted_light(point: vec2<f32>, phase: f32, depth: f32) -> f32 {
    let kx = vec4<f32>(0.57, 0.18, -0.78, 1.24);
    let ky = vec4<f32>(0.15, 1.17, 0.83, -1.31);
    let amplitude = vec4<f32>(0.89, 0.66, 0.51, 0.13);
    let offset = phase * vec4<f32>(0.75, -0.82, 0.91, -1.43) + vec4<f32>(0.2, 2.1, 4.5, 1.3);

    // Approximate the refracted rays described in GPU Gems, chapter 2, for near-vertical sunlight.
    // A ray's hit point is displaced by the wave slope.
    // Estimate where the ray entered the water, then measure how tightly nearby rays converge.
    let slope = amplitude * sin(kx * point.x + ky * point.y + offset);
    let surface = point + vec2<f32>(dot(slope, kx), dot(slope, ky));
    let wave = cos(kx * surface.x + ky * surface.y + offset);
    let curvature = amplitude * wave;
    let xx = 1.0 - dot(curvature, kx * kx);
    let yy = 1.0 - dot(curvature, ky * ky);
    let xy = -dot(curvature, kx * ky);
    let determinant = xx * yy - xy * xy;
    let area = abs(determinant);
    let feather = clamp(0.6 * fwidth(determinant), 0.05, 0.35);
    let core = 1.0 - smoothstep(0.0, 0.28 + feather, area);
    let halo = 1.0 - smoothstep(0.12, 0.9, area);
    let caustics = 0.55 * core + 0.45 * halo;

    // The longest wave shapes the broad shafts. Both layers share the same projected surface.
    let shafts = smoothstep(0.08, 0.92, wave.x + 0.15 * wave.y);
    return 0.74 * caustics * exp(-0.66 * depth) + 0.24 * shafts * exp(-2.0 * depth);
}

fn underwater(point: vec2<f32>, depth: f32, progress: f32, accent: vec3<f32>) -> vec3<f32> {
    let phase = progress * 4.0;
    let spread = mix(0.72, 1.25, depth);
    let pool_floor = vec2<f32>((point.x - 0.5 * size.x) / spread, point.y * 1.65) / 12.0;
    let light = refracted_light(pool_floor, phase, depth);
    return mix(accent, vec3<f32>(1.0), light);
}

@fragment
fn main(input: Corner) -> @location(0) vec4<f32> {
    let accent = values[0];
    let progress = values[1].x;
    let radius = min(values[1].y, 0.5 * min(size.x, size.y));
    let effect = u32(values[1].z);
    let point = input.uv * size;
    let edge = abs(point - 0.5 * size) - (0.5 * size - radius);
    let distance = length(max(edge, vec2<f32>(0.0))) + min(max(edge.x, edge.y), 0.0) - radius;
    let coverage = 1.0 - smoothstep(-0.5, 0.5, distance);
    let envelope = smoothstep(0.0, 0.13, progress) * (1.0 - smoothstep(0.74, 1.0, progress));
    let opacity = accent.a * coverage * envelope * values[1].w;
    if effect == 4u {
        let water = underwater(point, input.uv.y, progress, accent.rgb);
        return vec4<f32>(water, opacity);
    }

    let noise_offset = values[2].yz;
    let cell = floor(point / 2.0) + noise_offset;
    var threshold = 0.0;

    switch effect {
        case 0u: { threshold = white_noise(cell); }
        case 1u: { threshold = interleaved_gradient(cell); }
        case 2u: { threshold = bayer(vec2<u32>(cell)); }
        case 3u: {
            let cell_size = values[2].x;
            let noise = simplex_noise(point / cell_size + noise_offset);
            // Spread the thresholds so the pattern changes throughout the sweep.
            threshold = smoothstep(-0.62, 0.62, noise);
        }
        default: {}
    }
    let sweep = progress * 1.24;
    let blend = smoothstep(threshold, threshold + 0.24, sweep);
    let trail = 1.0 - smoothstep(threshold + 0.17, threshold + 0.42, sweep);
    return vec4<f32>(accent.rgb, opacity * blend * trail);
}
