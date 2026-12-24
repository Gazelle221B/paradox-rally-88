// LIVE の HDR 画像を、小窓のビューポートへ貼る。
@group(1) @binding(0) var live_image:texture_2d<f32>;
@group(1) @binding(1) var unused_image:texture_2d<f32>;
@fragment fn live_fs(q:Quad)->@location(0) vec4f{
    let x=max(textureSampleLevel(live_image,linear_sampler,q.uv,0.).rgb*g.film.x,vec3f(0.));
    let mapped=clamp((x*(2.51*x+0.03))/(x*(2.43*x+0.59)+0.14),vec3f(0.),vec3f(1.));
    let rgb=select(pow(mapped,vec3f(0.454545)),mapped,g.film.y>0.5);
    return vec4f(rgb,1.);
}
