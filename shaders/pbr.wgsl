// 最終直線。照明、鏡像と本描画で材質を共有する。長さは m、色は線形。
@group(1) @binding(0) var cascades: texture_depth_2d_array;
@group(1) @binding(1) var compare_shadow: sampler_comparison;
@group(1) @binding(2) var city: texture_cube<f32>;
@group(1) @binding(3) var reflected: texture_2d<f32>;

struct Finish {
    packed: vec4u,    // 配列の番号と印、色、発光色、発光倍率のビット
    params: vec4f,   // 粗さ、金属、法線の強さ、透明度のしきい値
}
@group(2) @binding(0) var tiled: sampler;
@group(2) @binding(1) var paint: texture_2d_array<f32>;
@group(2) @binding(2) var normals: texture_2d_array<f32>;
@group(2) @binding(3) var finish: texture_2d_array<f32>;
@group(2) @binding(4) var<uniform> materials: array<Finish,256>;

struct Authored {
    @location(0) pos: vec3f,
    @location(1) n: vec4f,
    @location(2) tangent: vec4f,
    @location(3) uv: vec2f,
    @location(4) rgba: vec4u,
}
struct Roadside {
    @location(0) pos: vec3f,
    @location(1) n: vec4f,
    @location(2) rgba: vec4u,
    @location(3) attrs: vec3f,
}
struct Placement {
    @location(5) a: vec4f,
    @location(6) b: vec4f,
    @location(7) c: vec4f,
    @location(8) origin: vec4f,
    @location(9) props: vec4f,
}
struct Surface {
    @builtin(position) pos: vec4f,
    @location(0) world:vec3f,
    @location(1) normal:vec3f,
    @location(2) t:vec4f,
    @location(3) uv:vec2f,
    @location(4) rgb:vec3f,
    @location(5) @interpolate(flat) id:u32,
    @location(6) @interpolate(flat) kind:f32,
    @location(7) light:f32,
}
fn model(i:Placement)->mat4x4f{return mat4x4f(i.a,i.b,i.c,i.origin);}
fn basis(i:Placement)->mat3x3f{return mat3x3f(i.a.xyz,i.b.xyz,i.c.xyz);}
fn linear(c:vec3u)->vec3f{
    let s=vec3f(c)/255.;
    return s*(s*0.93+0.07);
}
@vertex fn mesh_vs(v:Authored,i:Placement)->Surface{
    let p=model(i)*vec4f(v.pos,1.);
    return Surface(g.vp*p,p.xyz,basis(i)*v.n.xyz,vec4f(basis(i)*v.tangent.xyz,v.tangent.w),
        v.uv,linear(v.rgba.rgb),v.rgba.a,i.props.y,0.);
}
@vertex fn street_vs(v:Roadside,i:Placement)->Surface{
    let p=model(i)*vec4f(v.pos,1.);
    return Surface(g.vp*p,p.xyz,basis(i)*v.n.xyz,vec4f(1.,0.,0.,1.),p.xz*vec2f(0.21,-0.21),
        linear(v.rgba.rgb),v.rgba.a,i.props.y,v.attrs.z*i.props.x);
}
@vertex fn depth_vs(@location(0) pos:vec3f,i:Placement)->@builtin(position) vec4f{
    return g.vp*(model(i)*vec4f(pos,1.));
}
fn daylight()->bool{return night.ambient.w>0.5;}
// The optional ancient pack brings its own overcast HDR sky and burnt ground.
fn caldera()->bool{return night.ambient.w>1.5;}
fn ancient_sky(dir:vec3f,lod:f32)->vec3f{
    let env=textureSampleLevel(city,linear_sampler,dir,lod).rgb;
    let cloud=min(env,vec3f(6.));
    let horizon_tint=vec3f(0.95,0.61,0.37);
    let ash=1.-smoothstep(0.01,0.34,dir.y);
    let sky=day_sky(dir);
    let backlit=mix(sky,cloud*vec3f(1.25,1.04,0.82),0.64);
    return mix(backlit,horizon_tint,ash*0.45)*0.52;
}
// 噴煙でかすむ日差しと、地平の灰。黒い溶岩の台地が白く飛ばないようにする。
fn daystar()->vec3f{return sun_color()*select(1.,0.58,caldera());}
fn haze(color:vec3f,dir:vec3f,d:f32)->vec3f{
    if(!caldera()){return fog(color,dir,d);}
    let glow=pow(sat(0.5+0.5*dot(dir,g.sun.xyz)),3.);
    let dust=mix(vec3f(0.29,0.23,0.19),vec3f(0.52,0.34,0.20),glow*0.7);
    return mix(color,dust,1.-exp(-max(d-18.,0.)*0.0017));
}
fn mist(rgb:vec3f,p:vec3f,d:f32)->vec3f{
    if(daylight()){return haze(rgb,(p-g.eye.xyz)/max(0.001,d),d);}
    let height=exp(-max(0.,p.y-2.)*0.026);
    let amount=1.-exp(-max(0.,d-10.)*night.mist.w*height);
    return mix(rgb,night.mist.rgb,amount);
}
fn visibility(p:vec3f,n:vec3f,d:f32)->f32{
    let layer=select(select(2,1,d<60.),0,d<15.);
    let index=min(layer,i32(night.options.y)-1);
    let h=night.shadow[index]*vec4f(p+n*(0.012+0.0009*d),1.);
    let uv=screen(h);
    if(any(uv<vec2f(0.))||any(uv>vec2f(1.))||h.z>1.||h.z<0.){return 1.;}
    return textureSampleCompareLevel(cascades,compare_shadow,uv,index,h.z-0.00012);
}
fn panorama(direction:vec3f,lod:f32)->vec3f{
    if(daylight()){
        // 古代の車体には、その場の空と地面だけを映す。
        var sky=mix(day_sky(direction),horizon(direction),sat(lod/7.));
        if(caldera()){sky=ancient_sky(direction,lod);}
        return mix(vec3f(0.24,0.17,0.11),sky,smoothstep(-0.16,0.045,direction.y));
    }
    let env=textureSampleLevel(city,linear_sampler,direction,lod).rgb;
    return min(env,vec3f(6.))*night.moon.w;
}
// 方角だけで決まる遠景。街路で撮った環境画像は、空には雲の明暗だけを薄く使う。
fn district(q:vec2f)->f32{
    var v=fract(vec3f(q.xyx)*vec3f(0.1031,0.1030,0.0973));
    v+=dot(v,v.yzx+33.33);
    return fract((v.x+v.y)*v.z);
}
fn blocks(c:vec3f,turn:f32,elevation:f32,count:f32,layer:f32,pixel:f32)->vec3f{
    let x=turn*count;
    let k=floor(x)%count;
    let a=district(vec2f(k,3.+layer));
    let b=district(vec2f(k,11.+layer));
    let height=(0.035+0.138*a*a+0.045*b)*(1.-0.32*layer);
    let u=abs(fract(x)-0.5);
    let roof=height-select(0.,0.012,u>0.32 && b>0.65);
    let width=0.30+0.19*b;
    let aa=pixel*count*0.159;
    let body=(1.-smoothstep(roof-pixel,roof+pixel,elevation))*(1.-smoothstep(width-aa,width+aa,u));
    let mast=select(0.,1.,a>0.63)*(1.-smoothstep(0.009,0.009+aa,u))*(1.-smoothstep(height+0.016,height+0.016+pixel,elevation));
    let spot=vec2f(u*6.283/count,elevation-height-0.016);
    let beacon=smoothstep(0.63,0.74,a)*exp(-390000.*dot(spot,spot));
    let grid=vec2f(fract(x)*7.,elevation*166.);
    let on=district(floor(grid)+vec2f(k*7.,layer*10.));
    let center=abs(fract(grid)-0.5);
    let windows=(1.-smoothstep(0.20,0.42,center.x))*(1.-smoothstep(0.10,0.36,center.y))*step(0.62,on);
    let tint=mix(vec3f(0.35,0.72,1.),vec3f(1.,0.56,0.24),b);
    let city=vec3f(0.019,0.023,0.062)*(1.42-0.7*layer)+tint*windows*on*0.63;
    return mix(c,city,max(body,mast))+vec3f(2.2,0.07,0.04)*beacon;
}
@fragment fn night_sky(q:Quad)->@location(0) vec4f{
    let dir=ray(q.uv);
    if(caldera()){return vec4f(ancient_sky(dir,0.4),0.);}
    if(daylight()){return vec4f(day_sky(dir),0.);}
    let horizon=exp(-abs(dir.y)*4.6);
    let clouds=panorama(normalize(vec3f(dir.x,abs(dir.y)+0.93,dir.z)),3.2);
    let turn=atan2(dir.x,dir.z)*0.15915494+0.5;
    let y=dir.y/max(0.05,length(dir.xz));
    var sky=mix(vec3f(0.003,0.009,0.036),vec3f(0.050,0.083,0.175),horizon);
    sky+=vec3f(0.098,0.018,0.041)*exp(-abs(y-0.052)*9.)+min(clouds,vec3f(0.32))*0.085;
    if(y<0.26){
        let pixel=1.2*g.size.w;
        sky=blocks(sky,turn,y,142.,0.,pixel);
        sky=blocks(sky,fract(turn+0.27),y,91.,1.,pixel);
    }
    return vec4f(mix(sky,night.mist.rgb,0.49*(1.-smoothstep(0.,0.095,y))),0.);
}
fn fifth(x:f32)->f32{let t=x*x;return t*t*x;}
fn fresnel(f0:vec3f,cosine:f32)->vec3f{return f0+(1.-f0)*fifth(1.-sat(cosine));}
fn direct(n:vec3f,v:vec3f,l:vec3f,albedo:vec3f,f0:vec3f,rough:f32)->vec3f{
    let nl=sat(dot(n,l));
    let nv=max(dot(n,v),0.04);
    let h=normalize(l+v);
    let nh=sat(dot(n,h));
    let a=rough*rough;
    let a2=a*a;
    let e=nh*nh*(a2-1.)+1.;
    let ggx=a2/max(0.000001,3.141593*e*e);
    let k=(rough+1.)*(rough+1.)/8.;
    let geometry=0.25/(mix(nv,1.,k)*mix(nl,1.,k));
    let f=fresnel(f0,dot(h,v));
    return (albedo*(1.-f)*0.31831+min(f*ggx*geometry,vec3f(4.)))*nl;
}
fn illuminate(p:vec3f, n:vec3f,v:vec3f, d:f32, base:vec3f,rough:f32,metal:f32,ao:f32)->vec3f{
    let f0=mix(vec3f(0.043),base,metal);
    let diffuse=base*(1.-metal);
    let upper=0.32+0.68*sat(0.5*n.y+0.5);
    let shade=visibility(p,n,d);
    let env=panorama(reflect(-v,n),rough*7.4);
    let f=fresnel(f0,dot(v,n));
    if(daylight()){
        let fill=mix(vec3f(0.30,0.28,0.26),vec3f(0.46,0.58,0.80),0.5+0.5*n.y);
        return (diffuse*fill*0.62+env*f*(1.-rough*0.75))*ao
            +3.141593*daystar()*shade*direct(n,v,g.sun.xyz,diffuse,f0,rough);
    }
    var c=(diffuse*night.ambient.rgb*upper+env*f*(1.-rough*0.75))*night.forward.w*ao;
    c+=night.moon.rgb*shade*direct(n,v,g.sun.xyz,diffuse,f0,rough);
    for(var i=0u;i<u32(night.options.x);i++){
        let lamp=night.lamps[i];
        let diff=lamp.position.xyz-p;
        let squared=dot(diff,diff);
        let weight=1.-squared/(lamp.position.w*lamp.position.w);
        if(weight<=0.){continue;}
        let l=diff*inverseSqrt(max(0.01,squared));
        var energy=lamp.color.rgb*weight*weight/(1.+0.074*squared);
        if(lamp.color.w>0.){
            energy*=smoothstep(0.73,0.98,dot(-l,night.forward.xyz));
        }
        c+=energy*direct(n,v,l,diffuse,f0,max(0.155,rough));
    }
    return c;
}
fn on_mirror_back(p:vec3f)->bool{
    return night.options.w>0.5 && dot(night.plane,vec4f(p,1.)) < -0.025;
}
fn map_normal(n:vec3f,t:vec4f,xy:vec2f)->vec3f{
    var tangent=t.xyz-n*dot(t.xyz,n);
    if(length(tangent)<0.01){return n;}
    tangent=normalize(tangent);
    let z=sqrt(max(0.001,1.-dot(xy,xy)));
    return normalize(tangent*xy.x+cross(n,tangent)*xy.y*t.w+n*z);
}
@fragment fn mesh_fs(s:Surface)->@location(0) vec4f{
    let mat=materials[s.id];
    let fields=mat.packed.x;
    let flags=fields>>24u;
    let albedo=textureSample(paint,tiled,s.uv,i32(fields&255u))*unpack4x8unorm(mat.packed.y);
    let xy=textureSample(normals,tiled,s.uv,i32((fields>>8u)&255u)).rg*2.-1.;
    let arm=textureSample(finish,tiled,s.uv,i32((fields>>16u)&255u));
    let n=map_normal(normalize(s.normal),s.t,xy*mat.params.z);
    let variance=dot(dpdx(n),dpdx(n))+dot(dpdy(n),dpdy(n));
    if(on_mirror_back(s.world)||albedo.a<mat.params.w){discard;}
    let v=normalize(g.eye.xyz-s.world);
    let d=distance(s.world,g.eye.xyz);
    let car=s.kind==1.;
    let clearcoat=(flags&1u)!=0u;
    let glass=(flags&2u)!=0u;
    let metal=select(arm.b*mat.params.y,mat.params.y,clearcoat||glass||(flags&64u)!=0u);
    let rough=clamp(sqrt(pow(arm.g*mat.params.x,2.)+min(0.14,variance*0.16)),0.096,0.98);
    var color=albedo.rgb*s.rgb;
    if(clearcoat){color=max(color,vec3f(0.010,0.012,0.018));}
    var c=illuminate(s.world,n,v,d,color,rough,metal,arm.r);
    if((flags&32u)!=0u){c=color;}
    let emission=bitcast<f32>(mat.packed.w);
    let tint=unpack4x8unorm(mat.packed.z).rgb;
    if(!daylight()){c+=tint*arm.a*emission*select(1.7,3.2,car);}
    if(clearcoat||glass){
        let r=reflect(-v,n);
        let grazing=fifth(1.-sat(dot(v,n)));
        if(clearcoat){c+=panorama(r,1.)*(0.23+0.59*grazing);}
        // 看板の縦長の像。近い灯りを使い、車の位置・向きと一緒に塗装の上を流す。
        for(var i=0u;i<u32(night.options.x);i++){
            let lamp=night.lamps[i];
            if(lamp.color.w>0.){continue;}
            let delta=lamp.position.xyz-s.world;
            let t=dot(delta,r);
            let offset=delta-r*t;
            let dist=dot(offset.xz,offset.xz)*1.9+offset.y*offset.y*0.27;
            let shine=exp(-dist)*smoothstep(0.,1.5,t)*(1.-smoothstep(9.,16.,t));
            c+=lamp.color.rgb*shine*(0.065+0.18*grazing);
        }
    }
    var alpha=select(0.,1.,car);
    if(mat.params.w<0.){
        alpha=albedo.a;
        if(glass){
            let rim=fifth(1.-abs(dot(v,n)));
            c+=panorama(reflect(-v,n),0.55)*0.85+vec3f(0.045,0.083,0.12);
            alpha=clamp(0.14+0.53*rim,0.12,0.72);
        }
    }
    return vec4f(mist(c,s.world,d),alpha);
}

fn puddle(p:vec3f,n:vec3f,v:vec3f,wet:f32,rough:f32)->vec3f{
    let far=panorama(reflect(-v,n),rough*6.)*0.84+night.mist.rgb*0.25;
    if(night.options.z<=0. || abs(dot(night.plane,vec4f(p,1.)))>0.43){return far;}
    let h=night.reflection*vec4f(p,1.);
    if(h.w<=0.){return far;}
    let uv=screen(h)+n.xz*(0.026-0.015*wet);
    let edge=min(uv,1.-uv);
    let visible=smoothstep(0.,0.036,min(edge.x,edge.y));
    let s=vec2f(0.0013,0.0065)*rough*(1.8-wet);
    let center=textureSampleLevel(reflected,linear_sampler,uv,0.).rgb;
    let a=textureSampleLevel(reflected,linear_sampler,uv+s,0.).rgb;
    let b=textureSampleLevel(reflected,linear_sampler,uv-s,0.).rgb;
    let c=textureSampleLevel(reflected,linear_sampler,uv+s*2.6,0.).rgb;
    let e=textureSampleLevel(reflected,linear_sampler,uv-s*2.6,0.).rgb;
    return mix(far,center*0.34+(a+b)*0.21+(c+e)*0.12,visible*night.options.z);
}
// 雨があがった後の水滴。円を路面に固定し、近くの水たまりだけに小さな波紋を残す。
fn drips(p:vec2f,d:f32)->vec2f{
    if (d>22.) {return vec2f(0.);}
    let tile=p*1.6;
    let key=floor(tile);
    let seed=district(key);
    let offset=fract(tile)-0.5-vec2f(seed-0.5,district(key+39.)-0.5)*0.42;
    let age=fract(g.eye.w*0.82+seed);
    let t=length(offset);
    let edge=abs(t-0.48*age);
    let amount=(1.-smoothstep(0.002,0.042,edge))*(1.-smoothstep(0.05,0.55,age));
    return offset/max(0.001,t)*amount*step(0.51,district(key-17.))*(1.-smoothstep(9.,22.,d));
}
fn road(s:Surface,v:vec3f,d:f32,dx:vec2f,dy:vec2f)->vec3f{
    let surface=textureSampleGrad(paint,tiled,s.uv,0,dx,dy).rgb;
    let arm=textureSampleGrad(finish,tiled,s.uv,0,dx,dy);
    let xy=textureSampleGrad(normals,tiled,s.uv,0,dx,dy).rg*2.-1.;
    let pools=textureSampleGrad(finish,tiled,s.uv*0.36,0,dx*0.36,dy*0.36).a;
    let wet=night.car.w*(0.41+0.59*smoothstep(0.02,0.5,pools*0.65+arm.a*0.35));
    let rough=clamp(arm.g*(1.-wet)+0.12,0.13,0.82);
    let ripple=drips(s.world.xz,d)*smoothstep(0.61,0.9,wet);
    let n=map_normal(normalize(s.normal),s.t,xy*(0.30-0.21*wet)+ripple*0.041);
    let lines=s.id==7u;
    let rgb=select(surface*0.68,s.rgb*(surface+0.54),lines);
    let pos=s.world;
    let base=illuminate(pos,n,v,d,rgb,rough,0.,arm.r);
    let water=puddle(pos,n,v,wet,rough);
    let amount=wet*select(1.,0.48,lines)*(0.28+0.68*fifth(1.-sat(dot(v,n))));
    // 車体の下の接地影。路面の上で車輪の外へなだらかに薄くする。
    let delta=pos-night.car.xyz;
    let q=vec2f(dot(delta,cross(night.forward.xyz,n)),dot(delta,night.forward.xyz));
    let occlusion=1.-0.86*(1.-smoothstep(0.72,1.31,length(max(abs(q)-vec2f(0.3,1.46),vec2f(0.)))));
    // 後部灯の赤が車の後ろの水膜を照らす。進行方向は車の向きに従う。
    let back=max(-q.y-2.04,0.);
    let lateral=(abs(q.x)-0.65)/(0.17+0.078*back);
    let tail=exp(-lateral*lateral-back*0.88)*smoothstep(1.97,2.38,-q.y);
    let wash=vec3f(0.56,0.010,0.006)*tail*wet*(0.52+0.48*arm.r);
    return mix(base,water,amount)*occlusion+wash;
}
fn windows(p:vec3f,n:vec3f)->vec3f{
    let grid=vec2f(select(p.z,p.x,abs(n.z)>0.65)*0.57,p.y*0.33);
    let h=fract(sin(dot(floor(grid),vec2f(73.17,37.13)))*4358.16);
    let a=abs(fract(grid)-0.5);
    let mask=select(0.,1.,a.x<0.34 && a.y<0.25 && abs(n.y)<0.2 && h>0.54);
    return mix(vec3f(1.,0.6,0.26),vec3f(0.28,0.57,0.92),step(0.78,h))*mask*h*0.62;
}
// 溶岩。黒く固まった殻の板がゆっくり流れ、割れ目と、殻の無い流れの芯から光が漏れる。
// 温度(0〜1)から色を決める。赤黒い、だいだい、黄色、白に近い黄の順に熱い。
fn molten(heat:f32)->vec3f{
    let k=sat(heat);
    return vec3f(5.4*k*k, 2.9*k*k*k*k, 0.85*pow(k,9.))+vec3f(0.35,0.012,0.)*k;
}
fn swirl(p:vec2f)->f32{
    let k=floor(p);
    let f=fract(p);
    let u=f*f*(3.-2.*f);
    return mix(mix(district(k),district(k+vec2f(1.,0.)),u.x),
        mix(district(k+vec2f(0.,1.)),district(k+1.),u.x),u.y);
}
// いちばん近い板の中心への向き(xy)、板の縁までの近さ、板の番号。
fn plates(q:vec2f)->vec4f{
    let cell=floor(q);
    var best=vec4f(0.,0.,9.,0.);
    var second=9.;
    for(var i=0;i<9;i++){
        let k=cell+vec2f(f32(i%3)-1.,f32(i/3)-1.);
        let to=k+vec2f(district(k),district(k+17.3))-q;
        let r=length(to);
        if(r<best.z){second=best.z;best=vec4f(to,r,district(k+5.7));}else{second=min(second,r);}
    }
    return vec4f(best.xy,second-best.z,best.w);
}
// heat は岸で0に近く、流れの芯で1。芯に近いほど殻が薄い。
fn magma(at:vec3f,heat:f32,t:f32,d:f32)->vec3f{
    let flat=at.xz+vec2f(at.y*0.6,-at.y*0.35);
    let far=smoothstep(35.,200.,d);
    let drift=vec2f(t*0.16,t*0.09);
    let bend=vec2f(swirl(flat*0.23-drift*0.4),swirl(flat*0.23+31.-drift*0.4))*3.4;
    // 遠くでは板を大きくして、ちらつきを抑える。
    let q=(flat+bend)*mix(0.52,0.14,far)-drift*0.6;
    let plate=plates(q);
    let core=smoothstep(0.30,1.05,heat);
    // 殻の無い所。流れの筋を残した、明るい溶けた岩。
    let open=smoothstep(0.50,0.72,swirl(flat*vec2f(0.16,0.19)-drift*0.5)*0.55+core*0.46);
    let crack=1.-smoothstep(0.015,0.05+0.20*core,plate.z);
    let seep=1.-smoothstep(0.0,0.26+0.30*core,plate.z);
    let pulse=0.86+0.14*sin(flat.x*0.5+flat.y*0.35+t*1.1);
    let streak=swirl((flat+bend*1.4)*1.7-drift*3.)*0.6+swirl((flat+bend)*4.3-drift*5.)*0.4;
    var hot=max(crack*(0.50+0.38*core),seep*(0.20+0.26*core));
    hot=max(hot,open*(0.60+0.36*streak))*pulse;
    // 殻は、中央が盛り上がった板。近くでは、しわの寄った縄の模様を足す。
    let fine=1.-smoothstep(12.,45.,d);
    let rope=sin((plate.x*0.8+plate.y)*21.+swirl(q*4.)*7.)*fine;
    let n=normalize(vec3f(-plate.x*0.9+rope*0.16,1.,-plate.y*0.9+rope*0.12));
    let sheen=pow(sat(dot(n,normalize(g.sun.xyz+vec3f(0.,0.5,0.)))),14.);
    let rock=mix(vec3f(0.030,0.024,0.024),vec3f(0.075,0.058,0.052),plate.w);
    let grit=mix(1.,0.45+1.1*swirl(flat*7.)*(0.6+0.8*swirl(flat*19.)),fine);
    let crust=rock*(0.40+0.9*sat(dot(n,g.sun.xyz)))*(0.8+0.35*rope)*grit+vec3f(0.050,0.042,0.038)*sheen*grit;
    let shell=(1.-crack)*(1.-open);
    let warm=vec3f(0.24,0.014,0.002)*core*(0.12+0.88*seep*seep)*grit;
    return crust*shell+warm*shell+molten(hot)*smoothstep(-0.05,0.25,heat);
}
@fragment fn street_fs(s:Surface)->@location(0) vec4f{
    let dx=dpdx(s.uv);
    let dy=dpdy(s.uv);
    if(s.id==11u || on_mirror_back(s.world)){discard;}
    let to_eye=g.eye.xyz-s.world;
    let v=normalize(to_eye);
    let d=length(to_eye);
    let n=normalize(s.normal);
    let rider=s.kind==1.;
    if(s.id==12u){return vec4f(s.rgb*(1.+s.light),1.);}
    if(caldera() && s.id==6u){
        let ash=textureSampleGrad(paint,tiled,s.uv,0,dx,dy).rgb;
        let grain=textureSampleGrad(normals,tiled,s.uv,0,dx,dy).rg*2.-1.;
        let arm=textureSampleGrad(finish,tiled,s.uv,0,dx,dy);
        // Project onto the tangent plane at steep cuts instead of normalizing a zero vector.
        let side=select(vec3f(1.,0.,0.),vec3f(0.,0.,1.),abs(n.x)>0.89);
        let rocky=map_normal(n,vec4f(side,1.),grain*0.44);
        // 路面だけが明るい灰色。路外と道の台は、外の岩と同じ色にする。
        let is_road=s.kind==3. && s.rgb.r>0.25;
        // 走る面は少し磨れた灰色、外は赤みのある焦げた岩。
        let pigment=select(vec3f(0.80,0.60,0.50),vec3f(1.04,1.,0.97),is_road);
        let base=(ash*select(0.34,0.46,is_road)+s.rgb*0.05)*pigment;
        let dry=illuminate(s.world,rocky,v,d,base,clamp(arm.g,0.65,0.97),0.,arm.r);
        let delta=s.world-night.car.xyz;
        let local=vec2f(dot(delta,cross(night.forward.xyz,n)),dot(delta,night.forward.xyz));
        let contact=1.-0.75*(1.-smoothstep(0.32,0.98,length(max(abs(local)-vec2f(0.46,1.49),vec2f(0.)))));
        // 近くの溶岩の照り返し。強さは、溶岩までの近さとして頂点に入っている。
        let flicker=0.86+0.14*sin(g.eye.w*select(2.3,0.5,g.film.w>0.5)+s.world.x*0.31+s.world.z*0.27);
        let ember=base*vec3f(6.5,1.35,0.16)*s.light*flicker*(0.55+0.45*rocky.y);
        return vec4f(haze(dry*contact+ember,-v,d),0.);
    }
    if(daylight() && s.id==9u && s.light>0.){
        let t=g.eye.w*select(1.,0.22,g.film.w>0.5);
        return vec4f(haze(magma(s.world,s.light,t,d),-v,d*0.6),0.);
    }
    if(daylight()){
        let fill=mix(vec3f(0.30,0.28,0.26),vec3f(0.46,0.58,0.80),0.5+0.5*n.y);
        let sun=daystar()*visibility(s.world,n,d);
        let color=s.rgb*(fill*0.62+sun*sat(dot(n,g.sun.xyz))+s.light);
        return vec4f(haze(color,-v,d),select(0.,1.,rider));
    }
    var rgb=vec3f(0.);
    if(s.id==6u || s.id==7u){
        rgb=road(s,v,d,dx,dy);
    }else if(s.id==9u || s.id==10u){
        // プレキャストの防護壁。継ぎ目と金具は壁に固定し、遠くでは滑らかに消す。
        let u=select(s.world.x,s.world.z,abs(n.x)>abs(n.z));
        let face=abs(fract((u+0.12)/3.4)-0.5)*3.4;
        let ground=s.world.y;
        let joint=(1.-smoothstep(0.012,0.032,face))*(1.-smoothstep(12.,38.,d));
        let bolt=1.-smoothstep(0.018,0.04,length(vec2f(face-0.11,ground-0.43)));
        let grime=0.78+0.22*district(floor(vec2f(u,ground)*14.3));
        let paint=s.rgb*vec3f(0.40,0.43,0.54)*grime;
        let cap=s.id==10u;
        rgb=illuminate(s.world,n,v,d,paint,select(0.58,0.23,cap),0.13,1.);
        rgb=rgb*(1.-0.72*joint)+bolt*vec3f(0.055,0.063,0.084);
    }else if(s.kind==4.){
        rgb=s.rgb*0.085+windows(s.world,n)*0.6;
    }else{
        rgb=illuminate(s.world,n,v,d,s.rgb,select(0.78,0.29,s.id==1u),0.02,1.);
        if(s.id==8u){rgb+=windows(s.world,n);}
        if(rider){rgb+=s.rgb*(0.25+0.27*sat(n.y));}
        rgb+=s.rgb*s.light*1.7;
    }
    return vec4f(mist(rgb,s.world,d),select(0.,1.,rider));
}
