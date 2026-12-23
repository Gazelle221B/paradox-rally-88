// 灰色の箱。画像を使わず、頂点の色と材質の番号だけで塗る。
// 材質の番号(paint.a)は src/scene.rs の MATTE、GLOSS と同じ。
struct ModelVertex {
    @location(0) p: vec3f,
    @location(1) n: vec4f,
    @location(2) paint: vec4u, // sRGB の色、材質の番号
    @location(3) attr: vec3f,  // 画像の座標、光る強さ
    @location(4) a: vec4f,
    @location(5) b: vec4f,
    @location(6) c: vec4f,
    @location(7) origin: vec4f,
    @location(8) props: vec4f, // x = 光る強さの倍率
}
struct Surface{
    @builtin(position) pos:vec4f,
    @location(0) world:vec3f,
    @location(1) n:vec3f,
    @location(2) base:vec3f,
    @location(3) @interpolate(flat) mat:u32,
    @location(4) emission:f32,
}
fn place(v:ModelVertex)->vec4f{
    return mat4x4f(v.a,v.b,v.c,v.origin)*vec4f(v.p,1.);
}
@vertex fn object_vs(v:ModelVertex)->Surface{
    let p=place(v);
    let n=mat3x3f(v.a.xyz,v.b.xyz,v.c.xyz)*v.n.xyz;
    let rgb=vec3f(v.paint.rgb)/255.;
    return Surface(g.vp*p,p.xyz,n,rgb*(rgb*0.93+0.07),v.paint.a,v.attr.z*v.props.x);
}
@vertex fn shade_vs(v:ModelVertex)->@builtin(position) vec4f{return g.shade*place(v);}

@fragment fn object_fs(v:Surface)->@location(0) vec4f{
    let sun=g.sun.xyz;
    let d=distance(v.world,g.eye.xyz);
    let dir=(v.world-g.eye.xyz)/d;
    let n=normalize(v.n);
    let gloss=v.mat==1u;
    let shadow=shade_at(v.world+n*0.03,0.0002);
    let direct=sun_color()*shadow;
    let sky_fill=mix(vec3f(0.30,0.28,0.26),vec3f(0.46,0.58,0.80),0.5+0.5*n.y);
    var color=v.base*(sky_fill*0.62+direct*sat(dot(n,sun)));
    if(gloss){
        let facing=1.-sat(dot(-dir,n));
        let rim=facing*facing*facing*facing;
        let shine=pow(sat(dot(normalize(sun-dir),n)),64.);
        color+=shine*direct*0.5+horizon(reflect(dir,n))*(0.03+0.3*rim);
    }
    color+=v.emission*v.base;
    return vec4f(fog(color,dir,d),1.);
}
