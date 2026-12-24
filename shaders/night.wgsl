// 夜の絵と、動きのぼけで共有する。rust 側は gpu/night/frame.rs。
struct Lamp {
    position: vec4f, // 中心、半径
    color: vec4f,    // 放射の色、前照灯なら1
}
struct Night {
    shadow: array<mat4x4f,3>,
    reflection: mat4x4f,
    previous: mat4x4f,
    moon: vec4f,
    mist: vec4f,
    ambient: vec4f, // 周囲の光、昼なら1
    plane: vec4f,
    car: vec4f,
    forward: vec4f,
    options: vec4f, // 灯りの数、影の数、鏡の寄与率、鏡に描いているか
    lamps: array<Lamp,8>,
}
@group(0) @binding(2) var<uniform> night: Night;
