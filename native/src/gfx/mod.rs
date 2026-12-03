// the drawing engine, a gpu canvas with layers, backdrop glass, blur, progressive blur, glow and agsl shaders

// the screens only reach part of the engine so far, so unused warnings stay quiet until the rest is used
#![allow(dead_code)]

mod agsl;
mod arena;
mod blur;
mod geom;
mod pipelines;
mod pool;
mod progressive;
mod renderer;
mod runtime;
mod scene;
mod schedule;
mod text;

pub use blur::BlurQuality;
#[allow(unused_imports)]
pub use geom::{Color, Rect};
#[allow(unused_imports)]
pub use renderer::{ImageId, Renderer};
#[allow(unused_imports)]
pub use runtime::{RuntimeShader, ShaderEffect};
#[allow(unused_imports)]
pub use scene::{Backdrop, BackdropBlur, Edge, Fill, Glow, GlowMode, GlyphAt, GlyphLook, Layer, Mask, Scene};
#[allow(unused_imports)]
pub use text::{Align, TextStyle, TextSystem, Weight};
pub(crate) use text::Laid;

#[cfg(test)]
pub(crate) fn agsl_check(source: &str) -> Result<(), String> {
    let t = agsl::transpile(source)?;
    let module = wgpu::naga::front::glsl::Frontend::default()
        .parse(&wgpu::naga::front::glsl::Options::from(wgpu::naga::ShaderStage::Fragment), &t.glsl)
        .map_err(|e| e.emit_to_string(&t.glsl))?;
    wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(), wgpu::naga::valid::Capabilities::all())
        .validate(&module)
        .map_err(|e| e.emit_to_string(&t.glsl))?;
    Ok(())
}

use std::sync::Arc;

// every offscreen picture is 8 bit premultiplied rgba, blended in srgb the way css and android do rather than in linear light
pub(crate) const LAYER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    pub fn instance() -> wgpu::Instance {
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env())
    }

    // opens the gpu that can draw to this surface, or any gpu when there's no window (snapshots)
    pub fn new(instance: wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<Self, String> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: surface,
            apply_limit_buckets: false,
        }))
        .map_err(|e| format!("Couldn't find a graphics card to draw with ({e})."))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("mochy"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        }))
        .map_err(|e| format!("Couldn't start the graphics card ({e})."))?;
        // a bad frame should print what went wrong, not take the whole app down
        device.on_uncaptured_error(Arc::new(|e| eprintln!("gpu error: {e}")));
        Ok(Self { instance, adapter, device, queue })
    }
}
