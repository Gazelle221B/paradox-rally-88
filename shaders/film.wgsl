// にじみ(明るい所を 1/4 で取り出し、横と縦にぼかす)と、仕上げ。
@group(1) @binding(0) var film:texture_2d<f32>;
@group(1) @binding(1) var halo:texture_2d<f32>;
fn sample_color(uv:vec2f)->vec3f{return textureSampleLevel(film,linear_sampler,uv,0.).rgb;}
fn hot(uv:vec2f)->vec3f{
    let col=max(sample_color(uv),vec3f(0.));
    let peak=max(col.r,max(col.g,col.b));
    let threshold=1.0;
    let knee=0.25;
    let soft=clamp(peak-threshold+knee,0.,2.*knee);
    let contrib=max(soft*soft/(4.*knee+0.0001),peak-threshold);
    return col*(max(contrib,0.)/max(peak,0.0001));
}
fn karis(c:vec3f)->f32{return 1./(1.+dot(c,vec3f(0.2126,0.7152,0.0722)));}
@fragment fn downsample(q:Quad)->@location(0) vec4f{
    let dx=g.size.zw;
    let uv=q.uv;
    let c0=hot(uv);
    let c1=hot(uv+dx);
    let c2=hot(uv-dx);
    let c3=hot(uv+vec2f(dx.x,-dx.y));
    let c4=hot(uv+vec2f(-dx.x,dx.y));
    let w0=karis(c0)*0.25;
    let w1=karis(c1)*0.1875;
    let w2=karis(c2)*0.1875;
    let w3=karis(c3)*0.1875;
    let w4=karis(c4)*0.1875;
    return vec4f((c0*w0+c1*w1+c2*w2+c3*w3+c4*w4)/max(w0+w1+w2+w3+w4,0.0001),1.);
}
fn wide(uv:vec2f,step:vec2f)->vec4f{
    var c=sample_color(uv)*0.156;
    c+=0.172*(sample_color(uv+step*1.4)+sample_color(uv-step*1.4));
    c+=0.122*(sample_color(uv+step*3.2)+sample_color(uv-step*3.2));
    c+=0.072*(sample_color(uv+step*5.4)+sample_color(uv-step*5.4));
    c+=0.036*(sample_color(uv+step*8.0)+sample_color(uv-step*8.0));
    c+=0.020*(sample_color(uv+step*11.2)+sample_color(uv-step*11.2));
    return vec4f(c,1.);
}
@fragment fn blur_x(q:Quad)->@location(0) vec4f{return wide(q.uv,vec2f(4.*g.size.z,0.));}
@fragment fn blur_y(q:Quad)->@location(0) vec4f{return wide(q.uv,vec2f(0.,4.*g.size.w));}
fn luma(v:vec3f)->f32{return sqrt(dot(max(vec3f(0.),v),vec3f(0.243,0.672,0.085)));}
fn antialias(uv:vec2f)->vec3f{
    let mid=sample_color(uv);
    let px=g.size.zw;
    let d=px*0.74;
    let y=luma(mid);
    let a=luma(sample_color(uv-d));
    let b=luma(sample_color(uv+vec2f(d.x,-d.y)));
    let c=luma(sample_color(uv+vec2f(-d.x,d.y)));
    let e=luma(sample_color(uv+d));
    let lo=min(y,min(min(a,b),min(c,e)));
    let hi=max(y,max(max(a,b),max(c,e)));
    if(hi-lo<max(0.052,hi*0.17)){return mid;}
    let axis=vec2f(c+e-a-b,a+c-b-e);
    let dist=clamp(axis/(min(abs(axis.x),abs(axis.y))+0.066*(a+b+c+e)+0.007),vec2f(-5.),vec2f(5.))*px;
    let coarse=0.5*(sample_color(uv-0.16667*dist)+sample_color(uv+0.16667*dist));
    let fine=0.5*coarse+0.25*(sample_color(uv-0.5*dist)+sample_color(uv+0.5*dist));
    let val=luma(fine);
    return mix(mid,select(fine,coarse,val<lo||val>hi),0.84);
}
// 空のなだらかな色に、縞が出ないようにする細かい粒。
fn grain(p:vec2f)->f32{return fract(52.982*fract(dot(p,vec2f(0.06711,0.00583))))-0.5;}
@fragment fn film_fs(q:Quad)->@location(0) vec4f{
    let edge=(q.uv-0.5)*2.;
    let vignette=smoothstep(0.28,1.87,dot(edge,edge));
    let bloom=min(vec3f(2.9),textureSampleLevel(halo,linear_sampler,q.uv,0.).rgb);
    var sharp=antialias(q.uv);
    // Keep the middle of the road, lettering and in-car feed sharp.
    if(g.film.w<0. && vignette>0.01){
        let shift=-g.film.w*edge*g.size.zw*(0.36+vignette*2.75);
        let fringes=vec3f(sample_color(q.uv+shift).r,sharp.g,sample_color(q.uv-shift).b);
        sharp=mix(sharp,fringes,0.82*vignette);
    }
    var c=(sharp+bloom*select(0.13,g.sun.w,g.sun.w>0.))*g.film.x*(1.-0.3*vignette);
    // 光の山は画面の縁に寄せ、路面と表示の明暗を保つ。
    c+=vec3f(0.32,0.69,0.95)*g.film.z*(0.15+vignette);
    c=to_srgb(aces(max(c,vec3f(0.))));
    c=clamp(c+grain(q.pos.xy)/250.,vec3f(0.),vec3f(1.));
    // 出力の形式が sRGB なら、書くときに GPU が変換するので、線形に戻して渡す。
    return vec4f(select(c,from_srgb(c),g.film.y>0.5),1.);
}
