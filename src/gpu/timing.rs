//! GPU の時刻を3組のバッファで読み戻す。空きが無ければ、そのフレームは測らない。
use super::Context;
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};
use wgpu::{Buffer, BufferUsages as Use, QuerySet};
const COUNT: u32 = 12;
const BYTES: u64 = COUNT as u64 * 8;
struct Slot {
    query: QuerySet,
    resolve: Buffer,
    read: Buffer,
    state: Arc<AtomicU8>,
}
pub(super) struct Timing {
    slots: Vec<Slot>,
    period: f64,
    latest: Option<[f64; 6]>,
}
impl Timing {
    pub fn new(ctx: &Context) -> Self {
        let slots = if ctx.can_time() {
            (0..3)
                .map(|_| {
                    let buffer = |usage| {
                        ctx.device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("GPU timing"),
                            size: BYTES,
                            usage,
                            mapped_at_creation: false,
                        })
                    };
                    Slot {
                        query: ctx.device.create_query_set(&wgpu::QuerySetDescriptor {
                            label: Some("GPU timing"),
                            ty: wgpu::QueryType::Timestamp,
                            count: COUNT,
                        }),
                        resolve: buffer(Use::QUERY_RESOLVE | Use::COPY_SRC),
                        read: buffer(Use::COPY_DST | Use::MAP_READ),
                        state: Arc::new(AtomicU8::new(0)),
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        Self {
            slots,
            period: f64::from(ctx.queue.get_timestamp_period()),
            latest: None,
        }
    }
    pub fn collect(&mut self, ctx: &Context) {
        // Poll は待たない。ブラウザではイベントループが map の完了を通知する。
        #[cfg(not(target_arch = "wasm32"))]
        let _ = ctx.device.poll(wgpu::PollType::Poll);
        #[cfg(target_arch = "wasm32")]
        let _ = ctx;
        for slot in &self.slots {
            match slot.state.load(Ordering::Acquire) {
                2 => {
                    let mapped = slot.read.slice(..).get_mapped_range();
                    let words = mapped.as_chunks::<8>().0;
                    let values: [u64; COUNT as usize] =
                        std::array::from_fn(|i| u64::from_ne_bytes(words[i]));
                    self.latest = durations(&values, self.period);
                    drop(mapped);
                    slot.read.unmap();
                    slot.state.store(0, Ordering::Release);
                }
                3 => {
                    self.latest = None;
                    slot.state.store(0, Ordering::Release);
                }
                _ => {}
            }
        }
    }
    pub fn free(&self) -> Option<usize> {
        self.slots
            .iter()
            .position(|s| s.state.load(Ordering::Acquire) == 0)
    }
    pub fn writes(
        &self,
        slot: Option<usize>,
        pass: u32,
    ) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        slot.map(|i| wgpu::RenderPassTimestampWrites {
            query_set: &self.slots[i].query,
            beginning_of_pass_write_index: Some(pass * 2),
            end_of_pass_write_index: Some(pass * 2 + 1),
        })
    }
    pub fn resolve(&self, encoder: &mut wgpu::CommandEncoder, slot: Option<usize>) {
        if let Some(i) = slot {
            let s = &self.slots[i];
            encoder.resolve_query_set(&s.query, 0..COUNT, &s.resolve, 0);
            encoder.copy_buffer_to_buffer(&s.resolve, 0, &s.read, 0, BYTES);
        }
    }
    pub fn read(&self, slot: Option<usize>) {
        if let Some(i) = slot {
            let s = &self.slots[i];
            s.state.store(1, Ordering::Release);
            let state = s.state.clone();
            s.read
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    state.store(if result.is_ok() { 2 } else { 3 }, Ordering::Release);
                });
        }
    }
    pub fn latest(&self) -> Option<[f64; 6]> {
        self.latest
    }
    pub fn bytes(&self) -> u64 {
        self.slots.len() as u64 * BYTES * 2
    }
}
fn durations(values: &[u64; COUNT as usize], period: f64) -> Option<[f64; 6]> {
    let mut out = [0.; 6];
    for (duration, pair) in out.iter_mut().zip(values.as_chunks::<2>().0.iter()) {
        *duration = pair[1].checked_sub(pair[0])? as f64 * period / 1_000_000.;
    }
    (out.iter().all(|x| x.is_finite()) && out.iter().any(|x| *x > 0.)).then_some(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn times_are_differences_and_zero_precision_is_unmeasured() {
        assert_eq!(
            durations(
                &[100, 110, 200, 230, 300, 320, 400, 440, 500, 550, 600, 660],
                1000.
            ),
            Some([0.01, 0.03, 0.02, 0.04, 0.05, 0.06])
        );
        assert_eq!(durations(&[0; 12], 1.), None);
        assert_eq!(durations(&[2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 1.), None);
    }
}
