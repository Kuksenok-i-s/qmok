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

fn hash(p: vec2<f32>) -> f32 {
    let h = dot(p, vec2<f32>(127.1, 311.7));
    return fract(sin(h) * 43758.5453);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let a = hash(i);
    let b = hash(i + vec2<f32>(1.0, 0.0));
    let c = hash(i + vec2<f32>(0.0, 1.0));
    let d = hash(i + vec2<f32>(1.0, 1.0));
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let resolution = vec2<f32>(uniforms.width, uniforms.height);
    let uv = pos.xy / resolution;

    let t = uniforms.time * uniforms.speed * (0.4 + uniforms.intensity * 0.8 + uniforms.audio_level * 0.05);
    let flow = vec2<f32>(
        noise(uv * 3.0 + vec2<f32>(t * 0.2, 0.0)),
        noise(uv * 3.0 + vec2<f32>(0.0, t * 0.25)),
    );

    let warp = 0.35 + uniforms.audio_level * 0.04;
    let warped = uv + (flow - 0.5) * warp;
    let n = noise(warped * 6.0 + t * 0.15);
    let n2 = noise(warped * 12.0 - t * 0.1);

    let color = vec3<f32>(
        0.15 + n * 0.6,
        0.2 + n2 * 0.5,
        0.35 + (n + n2) * 0.25,
    );

    return vec4<f32>(color, 1.0);
}
