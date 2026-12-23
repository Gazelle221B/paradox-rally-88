// 太陽の影1枚を読む。1 が日なた、0 が影。
@group(1) @binding(0) var depth_map: texture_depth_2d;
@group(1) @binding(1) var depth_sampler: sampler_comparison;

fn shade_at(p:vec3f,bias:f32)->f32{
    let q=g.shade*vec4f(p,1.);
    let uv=screen(q);
    let border=max(abs(uv.x-0.5),abs(uv.y-0.5));
    if(border>=0.5){return 1.;}
    let z=q.z-bias;
    let texel=0.61/vec2f(textureDimensions(depth_map));
    var s=textureSampleCompareLevel(depth_map,depth_sampler,uv+texel,z);
    s+=textureSampleCompareLevel(depth_map,depth_sampler,uv-texel,z);
    s+=textureSampleCompareLevel(depth_map,depth_sampler,uv+vec2f(-texel.x,texel.y),z);
    s+=textureSampleCompareLevel(depth_map,depth_sampler,uv+vec2f(texel.x,-texel.y),z);
    // 影の絵の端では、日なたへ、なめらかにつなぐ。
    return mix(s*0.25,1.,smoothstep(0.45,0.495,border));
}
