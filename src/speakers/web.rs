//! ブラウザの音。`web/audio.js` と `web/audio-worklet.js` と組で動く。
//!
//! ページの主スレッドは、鍵を待てない。ここの主スレッドの側は、試すだけで待たない。
//! ミキサーは、Rayon のスレッドではなく、専用のワーカーで動く。終わらない仕事を Rayon に渡すと、
//! 描画の計算を待つスレッドがそれを拾い、戻れなくなるため。
use super::feeder::{Line, Source, line};
use super::ring::{FRAMES, Ring};
use js_sys::{Array, Atomics, Int32Array, JsString, WebAssembly::Memory};
use std::cell::RefCell;
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::thread::sleep;
use std::time::Duration;
use wasm_bindgen::prelude::*;

/// リングが満ちている間の休み。
const NAP: Duration = Duration::from_millis(3);
/// 機器が取りに来ないまま `STILL` 回休んだあとの休み。
const REST: Duration = Duration::from_millis(20);
const STILL: u32 = 100;

/// AudioContext が開いている間、主スレッドが持つ物。
struct Bridge {
    /// Worklet は AudioContext が閉じるまで読むので、それまで残す。
    ring: Arc<Ring>,
    line: Option<Line>,
    presented: Option<u32>,
}

thread_local! {
    static BRIDGE: RefCell<Option<Bridge>> = const { RefCell::new(None) };
}
/// ワーカーが引き取るのを待つ仕事。
static SHIFTS: Mutex<Vec<Source>> = Mutex::new(Vec::new());

/// どちらの側も一瞬しか持たないので、取れるまで試す。
fn shifts() -> MutexGuard<'static, Vec<Source>> {
    loop {
        match SHIFTS.try_lock() {
            Ok(guard) => return guard,
            Err(TryLockError::Poisoned(e)) => return e.into_inner(),
            Err(TryLockError::WouldBlock) => std::hint::spin_loop(),
        }
    }
}

pub struct Outlet;

impl Outlet {
    pub fn new() -> Self {
        Self
    }
    /// 前に呼んでから開いた機器。開けなかった理由は、`enableAudio` が外枠へ返す。
    pub fn opened(&mut self) -> Option<Result<Line, String>> {
        BRIDGE.with_borrow_mut(|bridge| bridge.as_mut()?.line.take().map(Ok))
    }
}

/// `rate` Hz で、1回に `gulp` フレームを取る AudioContext の用意をする。
/// 返すのは、リングの数の番地、音の番地、長さ。
#[wasm_bindgen(js_name = speakersOpen)]
pub fn open(rate: u32, gulp: u32) -> Result<Vec<u32>, JsError> {
    BRIDGE.with_borrow_mut(|bridge| {
        if bridge.is_some() {
            return Err(JsError::new("音はもう開いている"));
        }
        let (line, source) = line(rate);
        let ring = line.ring.clone();
        ring.set_gulp(gulp);
        ring.set_delay(gulp);
        shifts().push(source);
        let [words, samples] = ring.addresses();
        *bridge = Some(Bridge {
            ring,
            line: Some(line),
            presented: None,
        });
        Ok(vec![words, samples, FRAMES as u32])
    })
}

#[wasm_bindgen(js_name = speakersPresented)]
pub fn set_presented(frame: u32) {
    BRIDGE.with_borrow_mut(|bridge| {
        if let Some(bridge) = bridge {
            bridge.presented = Some(frame);
        }
    });
}

/// A hint is only valid for one frame. A stale or absent timestamp falls back
/// to the smoothed device counter and reported latency.
pub(super) fn presented() -> Option<u32> {
    BRIDGE.with_borrow_mut(|bridge| bridge.as_mut()?.presented.take())
}

/// リングから取ってから耳に届くまでの、ブラウザが申告する遅れ。
#[wasm_bindgen(js_name = speakersDelay)]
pub fn delay(frames: u32) {
    BRIDGE.with_borrow(|bridge| {
        if let Some(bridge) = bridge {
            bridge.ring.set_delay(frames);
        }
    });
}

/// ワーカーの仕事を終わらせ、リングを手放す。AudioContext を閉じ終えてから呼ぶ。
#[wasm_bindgen(js_name = speakersClose)]
pub fn close() {
    if let Some(bridge) = BRIDGE.take() {
        bridge.ring.close();
    }
}

#[wasm_bindgen]
extern "C" {
    #[cfg(feature = "dev")]
    #[wasm_bindgen(js_namespace = performance, js_name = now)]
    pub(super) fn now_ms() -> f64;

    #[wasm_bindgen(thread_local_v2, js_namespace = ["import", "meta"], js_name = url)]
    static MAIN: JsString;
}

/// 別のワーカーが、このプログラムに加わるための、モジュールとスクリプトの番地。
#[wasm_bindgen(js_name = speakersProgram)]
pub fn program() -> Array {
    Array::of2(&wasm_bindgen::module(), &MAIN.with(Clone::clone))
}

/// リングが閉じるまで音を作る。戻らないので、`web/audio.js` のワーカーだけが呼ぶ。
#[wasm_bindgen(js_name = speakersFeed)]
pub fn feed() {
    let source = {
        let mut shifts = shifts();
        // 始められなかったワーカーの仕事が、残っていることがある。
        shifts.retain(|source| !source.ring.closed());
        shifts.pop()
    };
    let Some(mut source) = source else { return };
    let ring = source.ring.clone();
    let memory = wasm_bindgen::memory().unchecked_into::<Memory>();
    let counter =
        Int32Array::new_with_byte_offset_and_length(&memory.buffer(), ring.taken_address(), 1);
    let (mut last, mut still) = (ring.taken(), 0);
    source.run(|idle| {
        if idle {
            let taken = ring.taken();
            if taken != last {
                // 前の空き量の確認と待機の間に取られた分を見落とさない。
                (last, still) = (taken, 0);
                return true;
            }
            // 待つのは専用ワーカーだけ。取り出しの通知か期限で、空き量を調べ直す。
            let nap = if still < STILL { NAP } else { REST };
            if Atomics::wait_with_timeout(&counter, 0, taken as i32, nap.as_millis() as f64)
                .is_err()
            {
                sleep(nap);
            }
            still += 1;
        }
        true
    });
}
