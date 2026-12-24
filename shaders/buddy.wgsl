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
 o.normal=normalize((skin.car*vec4f(normal,0.)).xyz);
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
 let n=select(-v.normal,v.normal,front);
 let view=normalize(g.eye.xyz-v.world);
 let light=normalize(g.sun.xyz);
 let diffuse=dot(n,light);
 let toon=smoothstep(-0.25,0.10,diffuse);
 // Preserve material identity under the city's colored light. Soft toon
 // shadows and a broad neutral fill keep eyes and dark hair legible.
 let shadow=mix(m.shade.rgb,vec3f(1.),toon);
 let day=night.ambient.a;
 let fill=mix(vec3f(0.62,0.67,0.82),vec3f(0.83,0.84,0.85),day);
 var color=base.rgb*shadow*fill;
 let rim=pow(1.-max(dot(n,view),0.),3.)*m.rim;
 color+=base.rgb*rim*vec3f(0.30,0.40,0.62);
 for(var i=0u;i<min(u32(night.options.x),8u);i++){
   let lamp=night.lamps[i];let delta=lamp.position.xyz-v.world;
   let distance=length(delta);let influence=pow(max(1.-distance/max(lamp.position.w,0.01),0.),2.);
   color+=base.rgb*lamp.color.rgb*influence*(0.20+0.30*max(dot(n,normalize(delta)),0.));
 }
 let half=normalize(light+view);
 color+=pow(max(dot(n,half),0.),80.)*vec3f(0.16)*toon;
 color+=m.glow.rgb;
 let density=max(night.mist.a,0.);
 let fog_amount=1.-exp(-max(distance(g.eye.xyz,v.world)-15.,0.)*density);
 color=mix(color,night.mist.rgb,fog_amount);
 return vec4f(color,select(1.,base.a,m.alpha==2u));
}
