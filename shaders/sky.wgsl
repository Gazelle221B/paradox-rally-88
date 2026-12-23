// 雲の無い昼の空。地平線より下は、地平線の色のまま。
@fragment fn sky_fs(q:Quad)->@location(0) vec4f{
    let dir=ray(q.uv);
    let h=max(0.,dir.y);
    var sky=mix(horizon(dir),vec3f(0.10,0.24,0.58),1.-exp(-h*3.2));
    let off=length(dir-g.sun.xyz);
    let disc=1.-smoothstep(0.016,0.018,off);
    sky+=(sun_color()*4.*disc+vec3f(0.9,0.72,0.45)*0.003/(0.0024+off*off)*0.4)*step(0.,dir.y);
    return vec4f(sky,1.);
}
