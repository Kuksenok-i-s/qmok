struct Uniforms {
    time: f32,
    width: f32,
    height: f32,
    intensity: f32,
    speed: f32,
    audio_level: f32,
    _pad: f32,
};

@group(0) @binding(0)
var<uniform> uniforms: Uniforms;

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> @builtin(position) vec4<f32> {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 3.0,  1.0),
    );

    let pos = positions[vertex_index];
    return vec4<f32>(pos, 0.0, 1.0);
}

/// Мягкое кольцо: яркое ядро + затухающий bloom-ореол вокруг радиуса `radius`.
/// `halo_gain` приглушает ореол (bloom), не трогая яркое ядро линии.
fn ring(dist: f32, radius: f32, line_w: f32, glow_w: f32, halo_gain: f32) -> f32 {
    let d = abs(dist - radius);
    let core = smoothstep(line_w, 0.0, d);
    let halo = exp(-(d * d) / (glow_w * glow_w));
    return core + halo * 0.55 * halo_gain;
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let resolution = vec2<f32>(uniforms.width, uniforms.height);
    let aspect = uniforms.width / max(uniforms.height, 1.0);
    let p = pos.xy / resolution - 0.5;
    let pc = vec2<f32>(p.x * aspect, p.y);
    let dist = length(pc);

    // Движение нарочно медленное: маленький множитель времени.
    let t = uniforms.time * uniforms.speed * 0.35;

    // Плавное «дыхание» + сглаженный уровень аудио задают такт.
    let breathe = sin(t);
    let audio = uniforms.audio_level;
    let pulse = breathe * 0.45 + audio * 1.1;

    let amp = 0.045 + uniforms.intensity * 0.05;

    // На высокой интенсивности (>1.0) очень жёстко гасим bloom, чтобы кольца не выгорали.
    let bloom_atten = clamp(1.0 - max(uniforms.intensity - 1.0, 0.0) * 1.7, 0.05, 1.0);

    // Внутренний круг колеблется в такт, внешний — в противофазе.
    let inner_r = 0.20 + amp * pulse;
    let outer_r = 0.38 - amp * pulse;

    let line_w = 0.018;
    let glow_w = (0.075 + audio * 0.05) * mix(1.0, bloom_atten, 0.6);

    let inner_ring = ring(dist, inner_r, line_w, glow_w, bloom_atten);
    let outer_ring = ring(dist, outer_r, line_w, glow_w, bloom_atten);

    // Светлые, почти пастельные цвета колец.
    let inner_color = vec3<f32>(0.78, 0.92, 1.0);
    let outer_color = vec3<f32>(1.0, 0.86, 0.94);

    // Мерцание яркости в такт; audio-составляющую тоже гасим при высокой интенсивности.
    let inner_glow = 0.65 + audio * 0.9 * bloom_atten + max(breathe, 0.0) * 0.2;
    let outer_glow = 0.65 + audio * 0.9 * bloom_atten + max(-breathe, 0.0) * 0.2;

    // Тёмный радиальный фон, чтобы светлые кольца и bloom читались.
    let bg = mix(vec3<f32>(0.05, 0.06, 0.10), vec3<f32>(0.01, 0.01, 0.03), dist);

    var color = bg;
    color = color + inner_color * inner_ring * inner_glow;
    color = color + outer_color * outer_ring * outer_glow;

    return vec4<f32>(color, 1.0);
}
