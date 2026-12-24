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
    let uv=select(p.xz*vec2f(0.21,-0.21),v.attrs.xy,v.rgba.a>=14u);
    return Surface(g.vp*p,p.xyz,basis(i)*v.n.xyz,vec4f(1.,0.,0.,1.),uv,
        linear(v.rgba.rgb),v.rgba.a,i.props.y,v.attrs.z*i.props.x);
}
@vertex fn depth_vs(@location(0) pos:vec3f,i:Placement)->@builtin(position) vec4f{
    return g.vp*(model(i)*vec4f(pos,1.));
}
// night.ambient.w は時代の番号。0=夜の街、1=昼、2=古代、3=近未来、4=超未来。
fn daylight()->bool{return night.ambient.w>0.5 && night.ambient.w<2.5;}
fn skyway()->bool{return night.ambient.w>2.5 && night.ambient.w<3.5;}
fn orbit()->bool{return night.ambient.w>3.5;}
// The optional ancient pack brings its own overcast HDR sky and burnt ground.
fn caldera()->bool{return night.ambient.w>1.5 && night.ambient.w<2.5;}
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
    if(orbit()){return rgb;}
    if(skyway()){
        // 谷の底ほど濃い霧。遠くは、空の地平と同じ色へ溶ける。
        let deep=1.-smoothstep(-52.,-6.,p.y);
        let thick=night.mist.w*(1.+3.2*deep);
        let dir=(p-g.eye.xyz)/max(0.001,d);
        return mix(rgb,neon_haze(dir,min(dir.y,0.)-0.35*deep),1.-exp(-max(0.,d-14.)*thick));
    }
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
        let ground=select(vec3f(0.12,0.17,0.12),vec3f(0.24,0.17,0.11),caldera());
        return mix(ground,sky,smoothstep(-0.16,0.045,direction.y));
    }
    if(skyway()){return neon_sky(direction);}
    if(orbit()){return space(direction,0.);}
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
    if(orbit()){return vec4f(space(dir,1.),0.);}
    if(skyway()){
        // 霧の奥の街並み。手前のビルは形で置き、ここは影と窓だけ。
        let elevation=dir.y/max(0.05,length(dir.xz));
        var far=neon_sky(dir);
        if(elevation<0.3 && elevation>-0.02){
            let around=atan2(dir.x,dir.z)*0.15915494+0.5;
            let lines=blocks(blocks(far,fract(around+0.27),elevation*0.8,91.,1.,1.2*g.size.w),around,elevation*0.62,58.,0.,1.2*g.size.w);
            far=mix(far,lines*vec3f(0.9,1.05,0.8),0.40*smoothstep(0.,0.10,elevation));
        }
        return vec4f(far,0.);
    }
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
// 近未来。霧が街の灯りを受け、方角ごとに青緑とだいだいへ染まる。
fn neon_haze(dir:vec3f,y:f32)->vec3f{
    let flat=dir.xz/max(0.001,length(dir.xz));
    let warm=sat(0.5+0.5*dot(flat,vec2f(0.82,-0.57)));
    let glow=mix(vec3f(0.020,0.082,0.088),vec3f(0.142,0.066,0.036),warm*warm);
    let below=sat(-y*2.2);
    return night.mist.rgb*(0.55+0.5*below)+glow*(0.75+0.55*below);
}
fn neon_sky(dir:vec3f)->vec3f{
    let low=exp(-abs(dir.y)*3.1);
    var c=mix(vec3f(0.010,0.016,0.030),neon_haze(dir,dir.y),low);
    // 街の灯りが下から照らす、低い雲。
    let q=dir.xz/(abs(dir.y)+0.22);
    let cloud=smoothstep(0.42,0.95,swirl(q*1.7+vec2f(g.eye.w*0.008,3.))*0.62+swirl(q*4.3)*0.38);
    c+=cloud*neon_haze(dir,0.)*0.55*smoothstep(0.02,0.3,dir.y);
    return c;
}
// 超未来。星、天の川、弧を描く地球、太陽。画像は使わない。
fn grain3(p:vec3f)->f32{
    var v=fract(p*vec3f(0.1031,0.1030,0.0973));
    v+=dot(v,v.yzx+33.33);
    return fract((v.x+v.y)*v.z);
}
fn stars(dir:vec3f,scale:f32,rare:f32)->vec3f{
    let cell=floor(dir*scale);
    let a=grain3(cell);
    if(a<rare){return vec3f(0.);}
    let b=vec3f(grain3(cell+17.),grain3(cell+31.),grain3(cell+53.));
    let off=(dir-normalize(cell+0.3+0.4*b))*scale;
    // 画面の1画素より小さくしない。ちらつく点にせず、暗い点にする。
    let size=max(0.0007*scale,g.size.w*scale*0.75);
    let light=exp(-dot(off,off)/(size*size));
    return mix(vec3f(1.,0.72,0.5),vec3f(0.62,0.8,1.3),b.x)*light*(0.5+3.*b.y*b.y*b.y);
}
fn earth(dir:vec3f,up:f32,fine:f32)->vec4f{
    // 視点から見た地球の半径は 66°。片側では、道より高い所に縁が見える。
    const SINE=0.9135;
    let center=normalize(vec3f(-0.42,-0.86,-0.30));
    let c=dot(dir,center);
    let far=1./SINE;
    let inside=1.-far*far*(1.-c*c);
    let light=g.sun.xyz;
    let ang=acos(clamp(c,-1.,1.))-1.1519;
    let tangent=normalize(dir-center*c+vec3f(0.0001));
    let day=smoothstep(-0.35,0.55,dot(tangent,light)+0.25);
    if(c<=0. || inside<=0.){
        let air=exp(-max(ang,0.)*42.)*0.9+exp(-max(ang,0.)*9.)*0.12;
        return vec4f(vec3f(0.16,0.42,1.05)*air*(0.12+0.88*day),0.);
    }
    let n=normalize(dir*(far*c-sqrt(inside))-center*far);
    let sun=smoothstep(-0.12,0.45,dot(n,light));
    let q=vec2f(n.x-n.y*0.35,n.z+n.y*0.2)*7.;
    let t=vec2f(g.eye.w*0.004,0.);
    let warp=vec2f(swirl(q*1.3),swirl(q*1.3+9.))*1.6;
    let cloud=smoothstep(0.46,0.86,swirl(q*0.9+warp+t)*0.42+swirl(q*2.6+warp*1.7)*0.27+swirl(q*7.+warp*3.)*0.18+swirl(q*19.+warp*6.)*0.13);
    let land=smoothstep(0.54,0.62,swirl(q*0.55+4.)*0.7+swirl(q*2.1)*0.3);
    let base=mix(vec3f(0.012,0.060,0.19),vec3f(0.085,0.105,0.055),land);
    let rim=pow(sat(1.-dot(n,-dir)),2.4);
    var rgb=mix(base,vec3f(0.62,0.68,0.76),cloud*0.86)*(0.015+0.95*sun);
    rgb+=vec3f(0.10,0.34,0.95)*rim*(0.10+0.9*sun);
    // 夜の側の、街の灯り。
    let towns=smoothstep(0.80,0.97,swirl(q*46.))*smoothstep(0.45,0.8,swirl(q*2.7+2.))*land;
    rgb+=vec3f(1.0,0.55,0.2)*towns*(1.-sun)*(1.-cloud)*0.8*fine;
    return vec4f(rgb,1.);
}
fn space(dir:vec3f,fine:f32)->vec3f{
    let pole=normalize(vec3f(0.42,0.62,-0.66));
    let b=dot(dir,pole);
    let along=vec2f(atan2(dir.x,dir.z)*2.2,b*5.);
    let dust=swirl(along*2.1)*0.6+swirl(along*5.7+8.)*0.4;
    let band=exp(-b*b*16.);
    var c=vec3f(0.0035,0.0045,0.014)+band*(vec3f(0.055,0.050,0.115)*(0.35+dust)+vec3f(0.10,0.045,0.085)*pow(dust,3.));
    c*=1.-0.55*band*smoothstep(0.52,0.80,swirl(along*3.3+21.))*exp(-b*b*90.);
    if(fine>0.5){c+=stars(dir,70.,0.968)*1.2+stars(dir,210.,0.985-0.05*band)*0.6;}
    let ground=earth(dir,dir.y,fine);
    c=mix(c,vec3f(0.),ground.a)+ground.rgb;
    let off=length(dir-g.sun.xyz);
    c+=(vec3f(9.,8.4,7.4)*(1.-smoothstep(0.020,0.024,off))+vec3f(0.9,0.75,0.62)*0.0022/(0.0016+off*off)*0.22)*(1.-ground.a);
    return c;
}
fn rainbow(t:f32)->vec3f{return 0.5+0.5*cos(6.2831853*(t+vec3f(0.,0.33,0.67)));}
// 細い線。画素より細くなったら、同じ明るさのまま薄く広げる。
fn stroke(x:f32,half:f32,pixel:f32)->f32{
    let w=max(half,pixel*0.7);
    return (1.-smoothstep(w-pixel*0.7,w+pixel*0.7,abs(x)))*half/w;
}
fn facade(s:Surface,n:vec3f,v:vec3f,d:f32,grain:vec2f)->vec3f{
    let seed=s.light;
    let size=vec2f(1.35+0.9*fract(seed*7.),3.3);
    let q=s.uv/size+vec2f(seed*61.,0.);
    let k=floor(q);
    let f=abs(fract(q)-0.5);
    let blur=max(grain.x/size.x,grain.y/size.y);
    let near=1.-smoothstep(0.18,0.62,blur);
    let dice=district(k+floor(seed*97.));
    let floors=district(vec2f(k.y,seed*31.));
    // 同じ部屋の窓は、隣どうしで続けて点く。階ごとにも、点く割合を変える。
    let room=district(vec2f(floor((k.x+floor(floors*5.))/3.),k.y+floor(seed*53.)));
    let lit=step(0.80-0.30*step(0.80,floors),room)*step(0.16,dice);
    let pane=(1.-smoothstep(0.36,0.36+blur,f.x))*(1.-smoothstep(0.20,0.20+blur,f.y));
    let warm=mix(vec3f(1.,0.62,0.30),vec3f(0.42,0.86,1.),step(0.58,fract(room*7.3+seed)));
    // 天井の灯りで上が明るく、窓ごとに奥行きの明るさが違う。
    let depth=(0.30+0.95*fract(q.y))*(0.35+0.9*fract(dice*31.));
    let band=step(0.955,district(vec2f(floor(k.y*0.25),seed*13.)))*step(0.40,fract(k.y*0.25));
    let tone=mix(vec3f(0.06,0.85,0.78),vec3f(1.,0.42,0.10),step(0.5,seed));
    let rib=smoothstep(0.42,0.47,f.x)*near;
    let base=illuminate(s.world,n,v,d,s.rgb*(0.55-0.25*rib),0.42,0.1,1.);
    let glass=pane*(1.-lit)*near*panorama(reflect(-v,n),2.)*0.35;
    let glow=warm*mix(0.050,pane*lit*depth*0.72,near);
    return base+glass+glow+tone*band*mix(0.4,pane,near)*0.9;
}
// 看板の中身。文字は書かず、太陽、字の並びに見える升目、音の波の3種類。
fn hologram(s:Surface,n:vec3f,v:vec3f,grain:vec2f)->vec3f{
    let seed=s.light;
    let t=g.eye.w*select(1.,0.2,g.film.w>0.5);
    let p=s.uv;
    let pixel=max(grain.x,grain.y);
    let sharp=1.-smoothstep(0.02,0.09,pixel);
    let other=s.rgb.zxy*0.55+vec3f(0.10,0.34,0.50);
    var c=s.rgb*0.10*(0.7+0.5*p.y);
    // 光る面の前に、薄い光の幕がかかって見えるようにする。
    let fall=0.55+0.45*sin(p.y*3.1+seed*20.);
    c*=fall;
    let kind=u32(seed*2.999);
    if(kind==0u){
        let q=(p-vec2f(0.5,0.95))*vec2f(1.,1.);
        let r=length(q);
        let bars=step(0.42,fract(q.y*9.+t*0.35))+step(0.05,q.y);
        c+=mix(s.rgb,other,sat(0.5-q.y*1.6))*(1.-smoothstep(0.34,0.34+pixel,r))*mix(0.75,min(bars,1.),sharp)*1.5;
        c+=other*stroke(r-0.42,0.010,pixel)*1.8;
        let g2=vec2f((p.x-0.5)/max(0.08,0.62-p.y*0.9),1./max(0.08,0.62-p.y*0.9)+t*0.5);
        let mesh=max(step(0.93,fract(g2.x*4.)),step(0.90,fract(g2.y*1.5)));
        c+=other*mesh*step(p.y,0.5)*0.9*sharp;
    }else if(kind==1u){
        // 縦に2列、読めない字の升目を並べ、ゆっくり上へ送る。
        let q=vec2f(p.x*2.,p.y*2.-t*0.12);
        let glyph=floor(q);
        let bit=floor(fract(q)*6.);
        let on=step(0.47,district(bit+glyph*13.+floor(seed*90.)))*step(0.5,bit.x)*step(0.5,bit.y);
        c+=s.rgb*mix(0.42,on,sharp)*1.6;
        c+=other*stroke(abs(p.x-0.5)-0.47,0.008,pixel)*1.4;
    }else{
        let col=floor(p.x*19.);
        let wave=0.5+0.5*sin(t*(1.7+district(vec2f(col,seed*7.))*2.4)+col*1.9);
        let level=0.25+0.85*wave*district(vec2f(col,3.));
        let bar=step(0.22,fract(p.x*19.))*step(0.30,fract(p.y*26.));
        let on=step(abs(p.y-0.95),level*0.75);
        c+=mix(s.rgb,other,sat(abs(p.y-0.95)*1.6))*on*mix(0.55,bar,sharp)*(1.7-1.1*abs(p.y-0.95));
        c+=other*stroke(p.y-0.95,0.006,pixel)*1.6;
    }
    // 走査線と、斜めから見たときの縁の光。急な点滅は作らない。
    c*=0.90+0.10*sin(p.y*217.)*sharp;
    let roll=fract(p.y*0.35-t*0.11);
    c+=s.rgb*0.16*exp(-roll*roll*60.);
    return c*1.25+s.rgb*0.35*pow(1.-abs(dot(n,v)),3.);
}
// 走らない高架の車の列。白い前照灯と赤い尾灯が、逆向きに流れる。
fn traffic_flow(s:Surface,n:vec3f,v:vec3f,d:f32,grain:vec2f)->vec3f{
    let t=g.eye.w*select(1.,0.35,g.film.w>0.5);
    let x=s.uv.x;
    let way=select(-1.,1.,x>0.);
    let lane=select(0.,1.,abs(x)>3.1);
    let c=abs(x)-select(1.65,4.7,lane>0.5);
    let run=s.uv.y*way-t*(24.+7.*lane);
    let slot=run/31.;
    let seed=district(vec2f(floor(slot),lane*3.+way));
    let at=(fract(slot)-0.2-0.6*seed)*31.;
    let there=step(0.24,seed);
    let trail=exp(-max(-at,0.)*0.20)*(1.-smoothstep(0.,max(0.6,grain.y),at));
    let pair=stroke(abs(c)-0.62,0.13,grain.x);
    let tint=select(vec3f(1.5,0.10,0.06),vec3f(1.25,1.15,0.95),way>0.);
    var rgb=illuminate(s.world,n,v,d,s.rgb*0.5,0.25,0.,1.);
    rgb+=tint*trail*there*pair*3.2;
    rgb+=tint*exp(-abs(at)*0.16)*there*exp(-c*c*0.9)*0.16;
    return rgb+vec3f(0.05,0.75,0.70)*stroke(x,0.06,grain.x)*0.9;
}
// 超未来の路面。黒いガラスの中を、光の粒が進む向きへ走る。
fn fiber(s:Surface,n:vec3f,v:vec3f,d:f32,grain:vec2f)->vec3f{
    let t=g.eye.w*select(1.,0.25,g.film.w>0.5);
    let chain=sat(night.car.w);
    let x=s.uv.x;
    let run=s.uv.y;
    let line=x*3.6;
    let id=floor(line);
    let dice=district(vec2f(id,7.));
    let soft=1.-smoothstep(0.3,0.9,grain.x*3.6);
    let core=mix(0.11,stroke(fract(line)-0.5,0.045,grain.x*3.6),soft);
    let tint=mix(mix(vec3f(0.10,0.42,1.25),vec3f(0.55,0.20,1.30),dice),rainbow(run*0.018-t*0.22+x*0.05)*1.35,chain);
    let phase=fract(run/(26.+20.*dice)-t*(0.9+0.8*dice)+dice*9.);
    let bead=pow(phase,14.)*step(phase,0.995);
    let dense=smoothstep(0.35,1.,grain.y/20.);
    var glow=tint*core*(0.34+mix(bead,0.07,dense)*5.);
    // 17.5 m ごとの横線は、速さの目安。中央の線は、行き先の目安。
    let rung=(fract(run/17.5+0.5)-0.5)*17.5;
    glow+=mix(vec3f(0.35,0.75,1.3),tint,chain)*stroke(rung,0.055,grain.y)*0.85;
    glow+=vec3f(0.75,0.85,1.25)*stroke(x,0.045,grain.x)*0.75;
    glow+=tint*chain*0.045;
    let view=sat(dot(n,v));
    let mirror=min(panorama(reflect(-v,n),0.),vec3f(1.1))*(0.07+0.75*fifth(1.-view));
    let base=min(illuminate(s.world,n,v,d,vec3f(0.018,0.022,0.050),0.34,0.,1.),vec3f(0.26));
    let delta=s.world-night.car.xyz;
    let q=vec2f(dot(delta,cross(night.forward.xyz,n)),dot(delta,night.forward.xyz));
    let under=1.-0.84*(1.-smoothstep(0.55,1.35,length(max(abs(q)-vec2f(0.34,1.46),vec2f(0.)))));
    return (base+mirror+glow)*under;
}
fn hull(s:Surface,n:vec3f,v:vec3f,d:f32,grain:vec2f)->vec3f{
    let q=s.uv/vec2f(6.,9.);
    let k=floor(q);
    let near=1.-smoothstep(0.10,0.5,max(grain.x/6.,grain.y/9.));
    let f=abs(fract(q)-0.5);
    let seam=smoothstep(0.47,0.49,max(f.x,f.y))*near;
    let plate=0.72+0.28*district(k);
    let base=illuminate(s.world,n,v,d,s.rgb*plate*(1.-0.6*seam),0.45,0.35,1.);
    let w=s.uv/vec2f(1.5,2.25);
    let g3=abs(fract(w)-0.5);
    let on=step(0.80,district(floor(w)+5.))*step(0.62,district(vec2f(floor(k.y),2.)));
    let pane=step(g3.x,0.28)*step(g3.y,0.20)*on;
    return base+vec3f(1.,0.80,0.50)*mix(0.012,pane,near)*0.9;
}
fn water(s:Surface,n:vec3f,v:vec3f,d:f32)->vec3f{
    let t=g.eye.w*select(1.,0.25,g.film.w>0.5);
    let p=s.world.xz;
    let ripple=vec2f(
        sin(p.x*0.37+t*0.9)+0.6*cos(p.y*0.53-t*0.7),
        cos(p.y*0.41+t*0.8)+0.6*sin(p.x*0.49+t*0.6)
    )*0.025;
    let wn=normalize(vec3f(ripple.x,1.,ripple.y));
    let view=sat(dot(wn,v));
    let sky=panorama(reflect(-v,wn),0.4);
    let deep=s.rgb*(0.36+0.42*sat(dot(wn,g.sun.xyz)));
    let fres=0.14+0.80*fifth(1.-view);
    let h=normalize(g.sun.xyz+v);
    let glint=pow(sat(dot(wn,h)),120.)*daystar()*1.1*visibility(s.world,n,d);
    return mix(deep,sky,fres)+glint;
}
fn foliage(s:Surface,n:vec3f,v:vec3f,d:f32)->vec3f{
    let p=s.world.xz;
    let vary=0.82+0.34*(swirl(p*0.085)*0.6+swirl(p*0.29+13.)*0.4);
    let fine=mix(1.,0.85+0.30*swirl(p*1.1+7.),1.-smoothstep(45.,180.,d));
    return illuminate(s.world,n,v,d,s.rgb*vary*fine,0.92,0.,1.);
}
fn future(s:Surface,n:vec3f,v:vec3f,d:f32,grain:vec2f)->vec3f{
    let t=g.eye.w*select(1.,0.25,g.film.w>0.5);
    switch s.id{
        case 14u:{return facade(s,n,v,d,grain);}
        case 15u:{return hologram(s,n,v,grain);}
        case 16u:{return traffic_flow(s,n,v,d,grain);}
        case 18u:{return fiber(s,n,v,d,grain);}
        case 19u:{return rainbow(s.uv.y/34.-t*0.30)*(1.15+0.9*sat(night.car.w))*vec3f(0.95,0.85,1.1);}
        case 20u:{return hull(s,n,v,d,grain);}
        case 21u:{return water(s,n,v,d);}
        case 22u:{return foliage(s,n,v,d);}
        default:{return s.rgb*s.light*1.15;}
    }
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
    var streaks=vec3f(0.);
    if(skyway()){
        // 街灯と看板が、濡れた路面の上で手前へ長く伸びる。
        let r=reflect(-v,normalize(n+vec3f(ripple.x,0.,ripple.y)*0.05+vec3f(xy.x,0.,xy.y)*0.02));
        for(var i=0u;i<u32(night.options.x);i++){
            let lamp=night.lamps[i];
            if(lamp.color.w>0.){continue;}
            let to=lamp.position.xyz-pos;
            let flat=to.xz/max(0.01,length(to.xz));
            let ahead=r.xz/max(0.001,length(r.xz));
            let side=(flat.x*ahead.y-flat.y*ahead.x)*length(to.xz);
            let rise=to.y/max(0.01,length(to.xz))-r.y/max(0.01,length(r.xz));
            streaks+=lamp.color.rgb*step(0.,dot(flat,ahead))*exp(-side*side*0.55-rise*rise*7.)*(1.-smoothstep(24.,46.,length(to)));
        }
        streaks*=0.085*(0.35+0.65*wet*pools)*(0.25+0.75*fifth(1.-sat(dot(v,n)))+0.25*wet);
    }
    return (mix(base,water,amount)+streaks)*occlusion+wash;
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
    if(s.id>=14u){
        let c=future(s,n,v,d,max(abs(dx)+abs(dy),vec2f(0.00001)));
        // 光る物は、霧の中でも少し遠くまで届く。
        return vec4f(mist(c,s.world,d*select(1.,0.62,s.id==15u||s.id==17u)),0.);
    }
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
    if(daylight() && !caldera() && (s.id==6u || s.id==7u)){
        return vec4f(haze(road(s,v,d,dx,dy),-v,d),0.);
    }
    if(daylight() && !caldera() && (s.id==9u || s.id==10u)){
        let u=select(s.world.x,s.world.z,abs(n.x)>abs(n.z));
        let post=1.-smoothstep(0.05,0.11,abs(fract(u/2.2)-0.5)*2.2);
        let wave=0.86+0.14*sin(s.world.y*22.);
        let paint=s.rgb*wave*(1.-0.22*post);
        let cap=s.id==10u;
        let rgb=illuminate(s.world,n,v,d,paint,select(0.42,0.25,cap),0.22,1.);
        return vec4f(haze(rgb,-v,d),0.);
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
    }else if(s.kind==4. && night.ambient.w<0.5){
        rgb=s.rgb*0.085+windows(s.world,n)*0.6;
    }else{
        rgb=illuminate(s.world,n,v,d,s.rgb,select(0.78,0.29,s.id==1u),0.02,1.);
        if(s.id==8u){rgb+=windows(s.world,n);}
        if(rider){rgb+=s.rgb*(0.25+0.27*sat(n.y));}
        rgb+=s.rgb*s.light*1.7;
    }
    return vec4f(mist(rgb,s.world,d),select(0.,1.,rider));
}
