// one uniform buffer per frame that every pass writes its numbers into, read back through dynamic offsets

use super::Gpu;
use std::num::NonZeroU64;

// every built-in pass reads this many bytes, enough for a blur kernel
pub(crate) const PARAMS_SIZE: u64 = 512;

pub(crate) struct Arena {
    pub data: Vec<u8>,
    pub bind: Option<wgpu::BindGroup>,
    pub buffer: Option<wgpu::Buffer>,
    pub generation: u64,
    align: usize,
    capacity: u64,
    largest_window: u64,
}

impl Arena {
    pub fn new(gpu: &Gpu) -> Self {
        Self {
            data: Vec::with_capacity(64 * 1024),
            bind: None,
            buffer: None,
            generation: 0,
            align: gpu.device.limits().min_uniform_buffer_offset_alignment as usize,
            capacity: 0,
            largest_window: PARAMS_SIZE,
        }
    }

    pub fn reset(&mut self) {
        self.data.clear();
    }

    pub fn push<T: bytemuck::Pod>(&mut self, value: &T) -> u32 {
        self.push_bytes(bytemuck::bytes_of(value))
    }

    pub fn push_bytes(&mut self, bytes: &[u8]) -> u32 {
        let offset = self.data.len();
        self.data.extend_from_slice(bytes);
        self.data.resize(offset + bytes.len().next_multiple_of(self.align), 0);
        self.largest_window = self.largest_window.max(bytes.len() as u64);
        offset as u32
    }

    // sends this frame's numbers over, growing the buffer first when they no longer fit
    pub fn upload(&mut self, gpu: &Gpu, layout: &wgpu::BindGroupLayout) {
        let needed = self.data.len() as u64 + self.largest_window.next_multiple_of(16);
        if needed > self.capacity || self.buffer.is_none() {
            if let Some(old) = self.buffer.take() {
                old.destroy();
            }
            self.capacity = needed.next_power_of_two().max(64 * 1024);
            let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("arena"),
                size: self.capacity,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.bind = Some(self.window(gpu, layout, &buffer, PARAMS_SIZE));
            self.buffer = Some(buffer);
            self.generation += 1;
        }
        if let Some(buffer) = &self.buffer {
            gpu.queue.write_buffer(buffer, 0, &self.data);
        }
    }

    // frees the uniform buffer while hidden and lets the next frame rebuild it on demand
    pub fn trim_background(&mut self) {
        if let Some(old) = self.buffer.take() {
            old.destroy();
        }
        self.bind = None;
        self.data.clear();
        self.data.shrink_to_fit();
        self.capacity = 0;
        self.largest_window = PARAMS_SIZE;
        self.generation += 1;
    }

    // a bind group that looks at size bytes from whatever offset a draw passes in
    pub fn window(&self, gpu: &Gpu, layout: &wgpu::BindGroupLayout, buffer: &wgpu::Buffer, size: u64) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("arena window"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer,
                    offset: 0,
                    size: NonZeroU64::new(size.next_multiple_of(16)),
                }),
            }],
        })
    }
}
