// Perspective cylinder. Timing follows the heard audio clock supplied by the host.
struct Warp { timing:vec4f, flags:vec4f, viewport:vec4f }
@group(0) @binding(0) var<uniform> w:Warp;
struct Quad { @builtin(position) position:vec4f, @location(0) uv:vec2f }
@vertex fn triangle(@builtin(vertex_index) i:u32)->Quad {
    let p=vec2f(f32((i<<1u)&2u),f32(i&2u));
    return Quad(vec4f(p*2.-1.,1.,1.),vec2f(p.x,1.-p.y));
}
// Same descending semitone mask as sound::spectral::mask.
fn spectral(hz:f32,progress:f32)->f32 {
    if progress<=0. {return 0.;}
    if progress>=1. {return 1.;}
    if hz<200. {return 0.;}
    let semitone=floor(log2(max(hz,200.)/200.)*12.);
    let threshold=(1.-progress)*(log2(100.)*12.);
    let x=clamp(semitone-threshold+0.5,0.,1.);
    return x*x*(3.-2.*x);
}
fn line(value:f32,width:f32,aa:f32)->f32 {
    return 1.-smoothstep(width,width+aa,abs(value));
}
fn circle_delta(a:f32,b:f32)->f32 {return atan2(sin(a-b),cos(a-b));}
@fragment fn tunnel(q:Quad)->@location(0) vec4f {
    let gentle=w.flags.w;
    let seconds=w.timing.x;
    let remaining=w.timing.y;
    let angle=w.timing.z;
    let beat=w.timing.w;
    let progress=seconds/max(seconds+remaining,0.001);
    let aspect=w.viewport.x/w.viewport.y;
    var xy=(q.uv*2.-1.)*vec2f(aspect,1.);
    // Motion is forward through a fixed tube. Gentle mode removes banking and turbulence.
    let bank=angle*(1.-gentle);
    xy=mat2x2f(cos(bank),sin(bank),-sin(bank),cos(bank))*xy;
    let r=max(length(xy),0.015);
    let theta=atan2(xy.y,xy.x);
    let depth=2.7/r;
    let travel=seconds*mix(9.,2.8,gentle);
    let z=depth+travel;
    let fog=exp(-depth*0.055);
    let aa=max(fwidth(z),0.015);
    let az=max(fwidth(theta),0.001);
    let sector=theta*12./6.2831853;
    let cell=fract(z/5.);
    let ribs=line((cell-0.5)*5.,0.035,aa);
    let seam=line(fract(sector+0.5)-0.5,0.012,az*2.);
    let detail=line(fract(z*2.)-0.5,0.025,aa*2.)*0.12;
    // 1980年代、古代、現代、近未来、超未来。
    var from_tint=array<vec3f,5>(vec3f(0.31,0.055,0.73),vec3f(0.8,0.30,0.035),vec3f(0.10,0.52,0.34),vec3f(0.95,0.30,0.05),vec3f(0.52,0.16,1.05));
    var to_tint=array<vec3f,5>(vec3f(0.025,0.8,1.1),vec3f(0.055,0.77,0.48),vec3f(0.95,0.78,0.20),vec3f(0.03,0.86,0.76),vec3f(0.30,0.80,1.25));
    let tone=min(u32(w.flags.x),4u);
    let incoming=from_tint[tone];
    let tracer=to_tint[tone];
    let band=200.*pow(100.,fract(sector*0.137+0.5));
    let swap=spectral(band,progress);
    let tint=mix(incoming,tracer,swap);
    // Low-amplitude continuous pulse. No frame-alternating or global white flash.
    let pulse=1.+(1.-gentle)*0.10*cos(beat*6.2831853);
    var color=vec3f(0.006,0.009,0.025)+incoming*0.024;
    let panel=0.012+0.018*pow(abs(sin(theta*6.)),8.);
    color+=(tint*(panel+detail)+tint*ribs*0.72+tracer*seam*0.47)*fog*pulse;
    // Nested luminous edge on each structural rib.
    color+=incoming*line((cell-0.5)*5.,0.15,aa)*0.12*fog;
    // Four staggered light wakes. The parent draws actual car meshes in the foreground.
    for(var i=0u;i<4u;i++) {
        let lane=-2.75+f32(i)*0.60;
        let d=circle_delta(theta,lane);
        let wake=line(d,0.005,az*1.6)+line(d,0.035,az*2.)*0.12;
        let head=10.+f32(i)*3.+sin(seconds*0.4+f32(i))*0.7;
        let tail=smoothstep(head-5.,head,depth)*(1.-smoothstep(head+9.,head+17.,depth));
        color+=mix(tracer,incoming,f32(i)/5.)*wake*tail*1.4*fog;
    }
    // An illuminated portal beyond the vanishing point, without a full-screen flash.
    let exitRing=line(r-(0.10+0.08*progress),0.007,2./w.viewport.y);
    color+=tracer*exitRing*0.9;
    color+=incoming*0.09*exp(-r*r*18.);
    if w.flags.y<0.5 && w.flags.z<0.5 {
        // Failed warp has broken seams and warm scan bands, gentle mode keeps them static.
        let broken=step(0.78,fract(floor(q.uv.y*36.)*0.618+floor(seconds*3.)*(1.-gentle)*0.173));
        color=mix(color,color*vec3f(1.6,0.25,0.18)+vec3f(0.05,0.004,0.002),broken*0.38);
    }
    let entry=smoothstep(0.,0.4,seconds);
    color*=mix(0.42,1.,entry);
    return vec4f(max(color,vec3f(0.)),1.);
}
