// 画面表示。色つきの三角形だけ。入力は src/ink.rs の Point と同じ並び。
// ほかのシェーダーとつながず、これだけで使う。
struct Mark{
    @builtin(position) pos:vec4f,
    @location(0) color:vec4f,
}
@vertex fn hud_vs(@location(0) p:vec2f,@location(1) color:vec4f)->Mark{
    return Mark(vec4f(p,0.,1.),color);
}
@fragment fn hud_fs(i:Mark)->@location(0) vec4f{return i.color;}
// 出力の形式が sRGB なら、書くときに GPU が変換するので、線形に戻して渡す。
@fragment fn hud_srgb_fs(i:Mark)->@location(0) vec4f{
    let low=i.color.rgb/12.92;
    let high=pow((i.color.rgb+0.055)/1.055,vec3f(2.4));
    return vec4f(select(high,low,i.color.rgb<=vec3f(0.04045)),i.color.a);
}
