use super::*;

const QUERY_BYTES: u64 = 2 * std::mem::size_of::<u64>() as u64;

pub(super) struct GpuTiming {
    slots: [TimingSlot; 4],
    period: f32,
}

#[derive(Clone)]
pub(super) struct TimingSlot {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    readback: wgpu::Buffer,
    pending: Arc<std::sync::atomic::AtomicBool>,
}

impl GpuTiming {
    pub(super) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self {
            slots: std::array::from_fn(|_| TimingSlot {
                set: device.create_query_set(&wgpu::QuerySetDescriptor {
                    label: Some("Screenroom render timing"),
                    ty: wgpu::QueryType::Timestamp,
                    count: 2,
                }),
                resolve: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Screenroom timing resolve"),
                    size: QUERY_BYTES,
                    usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                }),
                readback: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Screenroom timing readback"),
                    size: QUERY_BYTES,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                }),
                pending: Default::default(),
            }),
            period: queue.get_timestamp_period(),
        }
    }

    pub(super) fn acquire(&self, device: &wgpu::Device) -> Option<&TimingSlot> {
        let _ = device.poll(wgpu::PollType::Poll);
        self.slots
            .iter()
            .find(|slot| !slot.pending.load(std::sync::atomic::Ordering::Acquire))
    }

    pub(super) fn read(&self, slot: &TimingSlot) {
        use std::sync::atomic::Ordering;
        slot.pending.store(true, Ordering::Release);
        let pending = slot.pending.clone();
        let buffer = slot.readback.clone();
        let period = f64::from(self.period);
        slot.readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                if result.is_ok() {
                    if let Ok(view) = buffer.slice(..).get_mapped_range() {
                        let start = u64::from_ne_bytes(view[..8].try_into().unwrap());
                        let end = u64::from_ne_bytes(view[8..].try_into().unwrap());
                        if end >= start {
                            FrameTrace::counter(
                                c"GPU render elapsed ns",
                                ((end - start) as f64 * period) as i64,
                            );
                        }
                    }
                    buffer.unmap();
                }
                pending.store(false, Ordering::Release);
            });
    }
}

impl TimingSlot {
    pub(super) fn writes(&self, begin: bool, end: bool) -> wgpu::RenderPassTimestampWrites<'_> {
        wgpu::RenderPassTimestampWrites {
            query_set: &self.set,
            beginning_of_pass_write_index: begin.then_some(0),
            end_of_pass_write_index: end.then_some(1),
        }
    }

    pub(super) fn resolve(&self, encoder: &mut wgpu::CommandEncoder) {
        encoder.resolve_query_set(&self.set, 0..2, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.readback, 0, QUERY_BYTES);
    }
}
