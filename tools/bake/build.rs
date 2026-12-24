fn main() {
    // intel_tex_2 同梱の Linux 用オブジェクトは例外処理に libstdc++ を使う。
    // ほかの変換処理が同じライブラリをリンクするかどうかに依存しない。
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-lib=stdc++");
    }
}
