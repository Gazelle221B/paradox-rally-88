struct Joint { a:vec4f,b:vec4f,c:vec4f }
struct Skin { car:mat4x4f,joints:array<Joint,256> }
struct Material {color:vec4f,shade:vec4f,glow:vec4f,layer:u32,alpha:u32,cutoff:f32,rim:f32}
struct Materials {items:array<Material,128>}
@group(1) @binding(0) var<uniform> skin:Skin;
@group(1) @binding(1) var<uniform> materials:Materials;
@group(1) @binding(2) var color_tex:texture_2d_array<f32>;
@group(1) @binding(3) var color_sampler:sampler;
struct Input {
 @location(0) position:vec3f,
 @location(1) uv:vec2f,
 @location(2) joints:vec4u,
 @location(3) weights:vec4f,
 @location(4) normal:vec4f,
 @location(5) material:u32,
}
struct Output{
 @builtin(position) position:vec4f,
 @location(0) world:vec3f,
 @location(1) normal:vec3f,
 @location(2) uv:vec2f,
 @location(3) @interpolate(flat) material:u32,
}
fn joint_point(j:Joint,p:vec4f)->vec3f{return vec3f(dot(j.a,p),dot(j.b,p),dot(j.c,p));}
@vertex fn buddy_vs(v:Input)->Output {
 var pos=vec3f(0.);var normal=vec3f(0.);
 for(var i=0u;i<4u;i++){
  let joint=skin.joints[min(v.joints[i],255u)];
  pos+=joint_point(joint,vec4f(v.position,1.))*v.weights[i];
  normal+=joint_point(joint,vec4f(v.normal.xyz,0.))*v.weights[i];
 }
 let world=skin.car*vec4f(pos,1.);
 var o:Output;o.position=g.vp*world;o.world=world.xyz;
 // 向きを持たない頂点が少しある。0 のまま正規化すると、非数が光のにじみで広がる。
 let turned=(skin.car*vec4f(normal,0.)).xyz;
 o.normal=turned/max(length(turned),0.0001);
 o.uv=v.uv;o.material=min(v.material,127u);return o;
}
fn texel(v:Output)->vec4f{
 if(night.options.w>0.5 && dot(night.plane,vec4f(v.world,1.)) < -0.025){discard;}
 let m=materials.items[v.material];
 let tex=textureSample(color_tex,color_sampler,v.uv,i32(m.layer))*m.color;
 if(m.alpha==1u && tex.a<m.cutoff){discard;}
 return tex;
}
@fragment fn buddy_depth(v:Output){let color=texel(v);}
@fragment fn buddy_fs(v:Output,@builtin(front_facing) front:bool)->@location(0) vec4f{
 let m=materials.items[v.material];let base=texel(v);
 let view=normalize(g.eye.xyz-v.world);
 let size=length(v.normal);
 let n=select(view,select(-v.normal,v.normal,front)/max(size,0.0001),size>0.05);
 let light=normalize(g.sun.xyz);
 let diffuse=dot(n,light);
 let toon=smoothstep(-0.25,0.10,diffuse);
 // Preserve material identity under the city's colored light. Soft toon
 // shadows and a broad neutral fill keep eyes and dark hair legible.
 let shadow=mix(m.shade.rgb,vec3f(1.),toon);
 // 1 と 2 が昼。近未来(3)と超未来(4)は夜の光で塗る。
 let day=select(0.,1.,night.ambient.a>0.5 && night.ambient.a<2.5);
 let fill=mix(vec3f(0.62,0.67,0.82),vec3f(0.83,0.84,0.85),day);
 var color=base.rgb*shadow*fill;
 let rim=pow(1.-max(dot(n,view),0.),3.)*m.rim;
 let rim_tint=mix(vec3f(0.32,0.46,0.72),vec3f(0.55,0.50,0.40),day);
 color+=base.rgb*rim*rim_tint;
 let sss_dir=normalize(light+n*0.45+vec3f(0.0001));
 let sss=pow(max(dot(view,-sss_dir),0.),3.)*(1.-toon*0.55);
 color+=base.rgb*sss*vec3f(0.14,0.07,0.05)*(0.45+0.55*day);
 var glow=vec3f(0.);
 for(var i=0u;i<min(u32(night.options.x),8u);i++){
   let lamp=night.lamps[i];
   // 自車の前照灯は前だけを照らす。すぐ後ろに座る相棒には当てない。
   if(lamp.color.w>0.5){continue;}
   let delta=lamp.position.xyz-v.world;let squared=dot(delta,delta);
   let weight=max(1.-squared/max(lamp.position.w*lamp.position.w,0.0001),0.);
   let facing=max(dot(n,delta*inverseSqrt(max(squared,0.01))),0.);
   glow+=lamp.color.rgb*weight*weight/(1.+0.074*squared)*(0.10+0.25*facing);
 }
 // 看板の色は乗せるが、どれだけ近づいても白く飛ばさない。
 color+=base.rgb*glow*0.45/(1.+max(glow.r,max(glow.g,glow.b)));
 let half=normalize(light+view);
 color+=pow(max(dot(n,half),0.),80.)*vec3f(0.16)*toon;
 color+=m.glow.rgb;
 let density=max(night.mist.a,0.);
 let fog_amount=1.-exp(-max(distance(g.eye.xyz,v.world)-15.,0.)*density);
 color=mix(color,night.mist.rgb,fog_amount);
 return vec4f(color,select(1.,base.a,m.alpha==2u));
}
