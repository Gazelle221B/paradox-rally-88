//! 本体。走りの計算と音をつなぎ、描き、ブラウザと Windows の入口を持つ。

/// ブラウザのワーカーに、計算のスレッドを用意する口。
#[cfg(target_arch = "wasm32")]
pub use wasm_bindgen_rayon::init_thread_pool;
