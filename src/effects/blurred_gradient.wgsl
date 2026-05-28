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

fn blob(uv: vec2<f32>, center: vec2<f32>, radius: f32) -> f32 {
    let d = distance(uv, center);
    return smoothstep(radius, 0.0, d);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let resolution = vec2<f32>(uniforms.width, uniforms.height);
    let uv = pos.xy / resolution;

    let t = uniforms.time * uniforms.speed * (0.5 + uniforms.intensity * 0.5 + uniforms.audio_level * 0.08);

    let c1 = vec2<f32>(
        0.5 + 0.25 * sin(t * 0.7),
        0.5 + 0.25 * cos(t * 0.9),
    );

    let c2 = vec2<f32>(
        0.5 + 0.3 * cos(t * 0.5 + 2.0),
        0.5 + 0.3 * sin(t * 0.6 + 1.0),
    );

    let pulse = uniforms.audio_level * 0.04;
    let b1 = blob(uv, c1, 0.45 + pulse);
    let b2 = blob(uv, c2, 0.35 + pulse * 0.7);

    let color_a = vec3<f32>(0.18, 0.08, 0.45);
    let color_b = vec3<f32>(0.95, 0.25, 0.55);
    let color_c = vec3<f32>(0.1, 0.75, 0.95);

    let color = color_a + b1 * color_b + b2 * color_c;

    return vec4<f32>(color, 1.0);
}
