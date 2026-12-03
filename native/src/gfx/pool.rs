// offscreen pictures reused frame to frame, so layers and blur passes don't allocate gpu memory while things move

use super::{Gpu, LAYER_FORMAT};
use std::time::{Duration, Instant};

// sizes round up to 64px buckets so animating layers reuse the same textures instead of allocating new ones
const SIZE_STEP: u32 = 64;

// offscreen textures unused for this long are handed back to the gpu regardless of frame rate
const IDLE_AGE: Duration = Duration::from_secs(4);
const SWEEP_EVERY: Duration = Duration::from_secs(1);

pub(crate) struct PoolTex {
    pub view: wgpu::TextureView,
    pub bind: wgpu::BindGroup,
    pub width: u32,
    pub height: u32,
    busy: bool,
    last_used: Instant,
    texture: wgpu::Texture,
}

#[derive(Default)]
pub(crate) struct Pool {
    pub items: Vec<PoolTex>,
    pub generation: u64,
    last_sweep: Option<Instant>,
}

impl Pool {
    // best fit free texture at least this big so animating blurs reuse without creating dozens of textures
    pub fn acquire(&mut self, gpu: &Gpu, layout: &wgpu::BindGroupLayout, sampler: &wgpu::Sampler, w: u32, h: u32) -> usize {
        let now = Instant::now();
        let width = w.max(1).div_ceil(SIZE_STEP) * SIZE_STEP;
        let height = h.max(1).div_ceil(SIZE_STEP) * SIZE_STEP;
        let max_w = width.saturating_mul(2);
        let max_h = height.saturating_mul(2);
        let best = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.busy && t.width >= width && t.height >= height && t.width <= max_w && t.height <= max_h)
            .min_by_key(|(_, t)| (t.width as u64) * (t.height as u64))
            .map(|(i, _)| i);
        if let Some(i) = best {
            self.items[i].busy = true;
            self.items[i].last_used = now;
            return i;
        }
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("pool"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: LAYER_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = texture_bind(gpu, layout, sampler, &view);
        self.items.push(PoolTex { view, bind, width, height, busy: true, last_used: now, texture });
        self.items.len() - 1
    }

    // passes run in the order they were planned, so a texture can be reused once its last reader is planned
    pub fn release(&mut self, i: usize) {
        self.items[i].busy = false;
    }

    pub fn has_items(&self) -> bool {
        !self.items.is_empty()
    }

    // frees idle offscreen textures on timers as well as between frames so quiet windows release vram
    pub fn sweep_idle(&mut self) -> bool {
        let now = Instant::now();
        if self.last_sweep.is_some_and(|at| now.saturating_duration_since(at) < SWEEP_EVERY) {
            return false;
        }
        self.last_sweep = Some(now);
        let before = self.items.len();
        self.items.retain(|t| {
            let keep = t.busy || now.saturating_duration_since(t.last_used) < IDLE_AGE;
            if !keep {
                t.texture.destroy();
            }
            keep
        });
        if self.items.len() != before {
            self.generation += 1;
            if self.items.is_empty() {
                self.items.shrink_to_fit();
            }
            return true;
        }
        false
    }

    pub fn end_frame(&mut self) {
        for t in &mut self.items {
            t.busy = false;
        }
        let _ = self.sweep_idle();
    }

    // destroys every pooled offscreen texture right away when the window goes to the background
    pub fn clear(&mut self) {
        if self.items.is_empty() {
            return;
        }
        for t in self.items.drain(..) {
            t.texture.destroy();
        }
        self.items.shrink_to_fit();
        self.generation += 1;
        self.last_sweep = None;
    }
}

pub(crate) fn texture_bind(gpu: &Gpu, layout: &wgpu::BindGroupLayout, sampler: &wgpu::Sampler, view: &wgpu::TextureView) -> wgpu::BindGroup {
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
        ],
    })
}
