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

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let resolution = vec2<f32>(uniforms.width, uniforms.height);
    let uv = pos.xy / resolution * 2.0 - 1.0;
    let aspect = uniforms.width / max(uniforms.height, 1.0);
    let p = vec2<f32>(uv.x * aspect, uv.y);

    let t = uniforms.time * uniforms.speed * (0.8 + uniforms.intensity + uniforms.audio_level * 0.06);
    let v1 = sin(p.x * 3.0 + t);
    let v2 = sin(p.y * 4.0 + t * 1.3);
    let v3 = sin((p.x + p.y) * 2.5 + t * 0.7);
    let v4 = sin(length(p) * 5.0 - t * 1.5);
    let plasma = (v1 + v2 + v3 + v4) * 0.25 + 0.5;

    let color = vec3<f32>(
        0.5 + 0.5 * sin(plasma * 6.28 + t),
        0.5 + 0.5 * sin(plasma * 6.28 + t + 2.0),
        0.5 + 0.5 * sin(plasma * 6.28 + t + 4.0),
    );

    return vec4<f32>(color, 1.0);
}
