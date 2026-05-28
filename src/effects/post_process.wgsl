struct PostUniforms {
    blur: f32,
    glow: f32,
    texel_x: f32,
    texel_y: f32,
    audio_level: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 3.0,  1.0),
    );

    let pos = positions[vertex_index];
    var output: VertexOutput;
    output.position = vec4<f32>(pos, 0.0, 1.0);
    output.uv = pos * 0.5 + vec2<f32>(0.5, 0.5);
    return output;
}

@group(0) @binding(0)
var scene_sampler: sampler;

@group(0) @binding(1)
var scene_texture: texture_2d<f32>;

@group(0) @binding(2)
var<uniform> post: PostUniforms;

fn sample_scene(uv: vec2<f32>) -> vec3<f32> {
    return textureSample(scene_texture, scene_sampler, uv).rgb;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let uv = input.uv;
    let blur = post.blur;
    let glow = post.glow + post.audio_level * 0.25;
    let tx = post.texel_x;
    let ty = post.texel_y;

    var color = sample_scene(uv);

    if blur > 0.0 {
        var blurred = vec3<f32>(0.0);
        var weight = 0.0;

        for (var y: i32 = -2; y <= 2; y = y + 1) {
            for (var x: i32 = -2; x <= 2; x = x + 1) {
                let offset = vec2<f32>(f32(x) * tx, f32(y) * ty) * blur;
                let w = 1.0 / (1.0 + abs(f32(x)) + abs(f32(y)));
                blurred = blurred + sample_scene(uv + offset) * w;
                weight = weight + w;
            }
        }

        color = blurred / weight;
    }

    if glow > 0.0 {
        let luminance = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
        let bloom = max(luminance - 0.45, 0.0) * glow;
        color = color + vec3<f32>(bloom);
    }

    return vec4<f32>(color, 1.0);
}
