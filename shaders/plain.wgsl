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
    @location(5) effect:vec4f,
    @location(6) uv:vec2f,
}
fn place(v:ModelVertex)->vec4f{
    return mat4x4f(v.a,v.b,v.c,v.origin)*vec4f(v.p,1.);
}
@vertex fn object_vs(v:ModelVertex)->Surface{
    let p=place(v);
    let n=mat3x3f(v.a.xyz,v.b.xyz,v.c.xyz)*v.n.xyz;
    let rgb=vec3f(v.paint.rgb)/255.;
    return Surface(g.vp*p,p.xyz,n,rgb*(rgb*0.93+0.07),v.paint.a,v.attr.z*v.props.x,v.props,v.attr.xy);
}
@vertex fn shade_vs(v:ModelVertex)->@builtin(position) vec4f{return g.shade*place(v);}

@fragment fn object_fs(v:Surface)->@location(0) vec4f{
    // 仮の自車だけの窓。元の頂点を動かさず、窓枠を残して裏の車体も抜く。
    if(v.mat==2u && all(v.uv>vec2f(0.09,0.14)) && all(v.uv<vec2f(0.91,0.86))){discard;}
    if(v.mat==3u && all(v.uv>vec2f(0.47,0.12)) && all(v.uv<vec2f(0.90,0.86))){discard;}
    if(v.mat==5u){discard;}
    if(v.mat==12u){return vec4f(v.base*(1.+v.emission),1.);}
    if(v.mat==4u){
        // 閉じたガラスの細い反射だけを残す。人物の顔を覆わない。
        let edge=min(min(v.uv.x,1.-v.uv.x),min(v.uv.y,1.-v.uv.y));
        if(edge>0.012 && abs(v.uv.x+v.uv.y*0.15-1.04)>0.012){discard;}
    }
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

// 深度を先に書いた車体へ、輪郭と緩やかに動く走査線を重ねる。
@fragment fn holo_fs(v:Surface)->@location(0) vec4f{
    let dir=normalize(v.world-g.eye.xyz);
    let rim=pow(max(0.,1.-abs(dot(normalize(v.n),-dir))),2.);
    let gentle=g.film.w>0.5;
    let scan=select(0.5+0.5*sin(v.world.y*24.-g.eye.w*2.),0.5,gentle);
    let tint=mix(vec3f(0.12,0.72,1.),vec3f(1.,0.53,0.12),v.effect.z);
    let car=v.effect.w>0.5;
    let alpha=v.effect.y*select(0.8,0.80+0.13*rim+0.07*scan,car);
    // 車の窓、テール、ナンバーも読めるよう、元の明暗を残す。
    let value=dot(v.base,vec3f(0.60,0.32,0.08));
    let glow=select(0.64+0.8*rim,0.025+value*1.25+rim*0.75+scan*0.10,car);
    let aim=select(tint,vec3f(1.,0.32,0.09),v.effect.w>1.5);
    let rgb=aim*glow + vec3f(0.10,0.14,0.14)*rim;
    let row=floor(v.world.y*16.+g.eye.w*5.);
    let noise=fract(sin(row*54.9)*4312.);
    let interference=select(1.,0.42+0.58*noise,v.effect.x>1.5&&!gentle);
    return vec4f(fog(rgb,dir,distance(v.world,g.eye.xyz)),alpha*interference);
}
