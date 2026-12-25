// LIVE の HDR 画像を、小窓のビューポートへ貼る。
@group(1) @binding(0) var live_image:texture_2d<f32>;
@group(1) @binding(1) var unused_image:texture_2d<f32>;
@fragment fn live_fs(q:Quad)->@location(0) vec4f{
    let x=max(textureSampleLevel(live_image,linear_sampler,q.uv,0.).rgb*g.film.x,vec3f(0.));
    let mapped=aces(x);
    let rgb=select(to_srgb(mapped),mapped,g.film.y>0.5);
    return vec4f(rgb,1.);
}
