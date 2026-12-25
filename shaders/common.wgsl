// 長さはメートル。右手系で、上が +Y、車の前が -Z。色は、仕上げの段まで線形の HDR。
// 並びは src/scene.rs の Globals と同じ(試験 G-2 で確かめる)。
struct Scene {
    vp: mat4x4f,
    inv: mat4x4f,
    shade: mat4x4f,
    eye: vec4f,  // カメラの位置、時刻(秒)
    sun: vec4f,  // 太陽への向き
    size: vec4f, // 描く先の幅と高さ、その逆数
    film: vec4f, // 露出、sRGB、閃光、演出を弱めるときは1／通常は負の色ずれ量
}
@group(0) @binding(0) var<uniform> g: Scene;
@group(0) @binding(1) var linear_sampler: sampler;

fn sat(x:f32)->f32{return clamp(x,0.,1.);}
fn screen(p:vec4f)->vec2f{return vec2f(p.x,-p.y)/p.w*0.5+0.5;}
fn ray(uv:vec2f)->vec3f{
    let p=g.inv*vec4f(uv*vec2f(2.,-2.)+vec2f(-1.,1.),0.5,1.);
    return normalize(p.xyz-p.w*g.eye.xyz);
}
fn sun_color()->vec3f{return vec3f(2.75,2.42,1.98);}
// 地平線の色。空と霧が同じ色を使うので、地面の端が空に溶ける。
fn horizon(dir:vec3f)->vec3f{
    let side=pow(sat(0.5+0.5*dot(dir,g.sun.xyz)),3.);
    return mix(vec3f(0.47,0.60,0.76),vec3f(0.86,0.78,0.66),side*0.6);
}
fn fog(color:vec3f,dir:vec3f,d:f32)->vec3f{
    return mix(color,horizon(dir),1.-exp(-max(d-15.,0.)*0.0022));
}
// Stephen Hill / BakingLab fitted ACES RRT+ODT (column-major matrices) with 1/0.6 exposure match.
fn aces(color:vec3f)->vec3f{
    let m_in=mat3x3f(
        vec3f(0.59719,0.07600,0.02840),
        vec3f(0.35458,0.90834,0.13383),
        vec3f(0.04823,0.01566,0.83777)
    );
    let m_out=mat3x3f(
        vec3f(1.60475,-0.10208,-0.00327),
        vec3f(-0.53108,1.10813,-0.07276),
        vec3f(-0.07367,-0.00605,1.07602)
    );
    let v=m_in*(max(color,vec3f(0.))/0.6);
    let a=v*(v+0.0245786)-0.000090537;
    let b=v*(0.983729*v+0.4329510)+0.238081;
    return clamp(m_out*(a/b),vec3f(0.),vec3f(1.));
}
fn to_srgb(x:vec3f)->vec3f{
    let c=clamp(x,vec3f(0.),vec3f(1.));
    return select(1.055*pow(c,vec3f(1./2.4))-0.055,c*12.92,c<=vec3f(0.0031308));
}
fn from_srgb(x:vec3f)->vec3f{
    let c=clamp(x,vec3f(0.),vec3f(1.));
    return select(pow((c+0.055)/1.055,vec3f(2.4)),c/12.92,c<=vec3f(0.04045));
}
struct Quad{
    @builtin(position) pos:vec4f,
    @location(0) uv:vec2f,
}
// 画面全体を覆う三角形1枚。深度は、いちばん奥。
@vertex fn triangle(@builtin(vertex_index) i:u32)->Quad{
    let q=vec2f(f32((i<<1u)&2u),f32(i&2u));
    return Quad(vec4f(q*vec2f(2.,-2.)+vec2f(-1.,1.),1.,1.),q);
}
