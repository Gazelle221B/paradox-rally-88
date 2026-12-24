// 通常は4倍の深度の最初の値をその場で読む。比較用の等倍でも同じ座標を使う。
@group(1) @binding(0) var sharp: texture_2d<f32>;
@group(1) @binding(1) var z_buffer: texture_depth_multisampled_2d;

@fragment fn motion_fs(q: Quad) -> @location(0) vec4f {
    let xy = vec2i(q.pos.xy);
    let center = textureLoad(sharp,xy,0);
    let depth = textureLoad(z_buffer,xy,0);
    let h = g.inv * vec4f(q.uv*vec2f(2.,-2.)+vec2f(-1.,1.),depth,1.);
    let prev = night.previous * h;
    if (prev.w<0.001 || center.a>0.99 || depth>=1.) { return center; }
    let v = (screen(prev)-q.uv)*g.size.xy;
    let speed = length(v);
    if (speed<1.1 || speed>240.) { return center; }
    let step = v*g.size.zw*min(0.55,18./speed)*(1.-center.a)/5.;
    var rgb = center.rgb;
    var total = 1.;
    for(var i=1;i<=5;i++){
        let tap = textureSampleLevel(sharp,linear_sampler,q.uv+step*f32(i),0.);
        let w = (1.-tap.a)*(1.-f32(i)*0.1);
        rgb += tap.rgb*w;
        total += w;
    }
    return vec4f(rgb/total,center.a);
}
