//! 本体。走りの計算と音をつなぎ、描き、ブラウザと Windows の入口を持つ。
mod buddy;
mod conductor;
pub mod gpu;
mod hud;
mod ink;
pub mod play;
pub mod scene;
pub mod screen;
mod speakers;
pub mod start;
pub mod view;
#[cfg(target_arch = "wasm32")]
mod web;

/// ブラウザのワーカーに、計算のスレッドを用意する口。
#[cfg(target_arch = "wasm32")]
pub use wasm_bindgen_rayon::init_thread_pool;
