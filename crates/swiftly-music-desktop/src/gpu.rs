//! The window's surface: device, swap chain and renderer.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use swiftly_desktop::window_rules;
use swiftly_render::{Color, DrawList, GpuContext, Sources, WgpuRenderer};
use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

/// wgpu errors that are written down; a broken driver could repeat one every frame.
const ERRORS_NOTED: u32 = 20;

/// See the module.
pub(crate) struct Gpu {
    instance: wgpu::Instance,
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    ctx: GpuContext,
    renderer: WgpuRenderer,
    config: wgpu::SurfaceConfiguration,
    /// The compositor blends the window (its corners are cut).
    see_through: bool,
    lost: Arc<AtomicBool>,
}

/// An image of the swap chain, or why there is none.
pub(crate) enum Acquired {
    /// Draw into it; `true`: fit the surface to the window afterwards.
    Frame(wgpu::SurfaceTexture, bool),
    /// The surface was made again: ask at once.
    Retry,
    /// The window is covered or busy: ask later.
    Later,
}

fn on_processor(ctx: &GpuContext) -> bool {
    ctx.adapter().get_info().device_type == wgpu::DeviceType::Cpu
}

impl Gpu {
    pub(crate) fn new(
        event_loop: &ActiveEventLoop,
        window: Arc<Window>,
        alpha: bool,
    ) -> Result<Self, String> {
        let build = |backends: wgpu::Backends| -> Result<_, String> {
            let mut desc = wgpu::InstanceDescriptor::new_with_display_handle(Box::new(
                event_loop.owned_display_handle(),
            ));
            desc.backends = wgpu::Backends::from_env().unwrap_or(backends);
            let instance = wgpu::Instance::new(desc);
            let surface = instance
                .create_surface(Arc::clone(&window))
                .map_err(|e| format!("create_surface: {e}"))?;
            let ctx = pollster::block_on(GpuContext::from_instance(&instance, Some(&surface)))
                .map_err(|e| e.to_string())?;
            Ok((instance, surface, ctx))
        };
        let (instance, surface, ctx) = build(
            wgpu::Backends::VULKAN
                | wgpu::Backends::DX12
                | wgpu::Backends::METAL
                | wgpu::Backends::GL,
        )?;
        let size = window.inner_size();
        let mut config = ctx
            .surface_config(&surface, size.width.max(1), size.height.max(1))
            .ok_or("the adapter cannot present to this window")?;
        config.present_mode = wgpu::PresentMode::Fifo;
        config.desired_maximum_frame_latency = if cfg!(windows) { 2 } else { 1 };
        // Cut corners need an alpha channel the compositor reads, premultiplied like the renderer's output.
        if alpha
            && surface
                .get_capabilities(ctx.adapter())
                .alpha_modes
                .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
        {
            config.alpha_mode = wgpu::CompositeAlphaMode::PreMultiplied;
        }
        surface.configure(ctx.device(), &config);
        let renderer = if on_processor(&ctx) {
            WgpuRenderer::for_processor(&ctx, config.format)
        } else {
            WgpuRenderer::new(&ctx, config.format)
        }
        .map_err(|e| e.to_string())?;
        // wgpu panics on an error nobody caught.
        let seen = AtomicU32::new(0);
        ctx.device()
            .on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
                if seen.fetch_add(1, Ordering::Relaxed) < ERRORS_NOTED {
                    swiftly_desktop::crash::note_error("wgpu error", &e.to_string());
                }
            }));
        let lost = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&lost);
        ctx.device()
            .set_device_lost_callback(move |reason, message| {
                if reason != wgpu::DeviceLostReason::Destroyed {
                    swiftly_desktop::crash::note_error("gpu device lost", &message);
                    flag.store(true, Ordering::SeqCst);
                }
            });
        Ok(Self {
            instance,
            window,
            surface,
            ctx,
            renderer,
            config,
            see_through: alpha,
            lost,
        })
    }

    /// No graphics card: the processor draws.
    pub(crate) fn on_processor(&self) -> bool {
        on_processor(&self.ctx)
    }

    pub(crate) fn resize(&mut self, w: u32, h: u32) {
        // A size past the device limit is a validation error.
        let max = self.ctx.device().limits().max_texture_dimension_2d.max(1);
        self.config.width = w.clamp(1, max);
        self.config.height = h.clamp(1, max);
        self.surface.configure(self.ctx.device(), &self.config);
    }

    /// The device is gone (driver reset, GPU removed): everything has to be built again.
    pub(crate) fn device_lost(&self) -> bool {
        self.lost.load(Ordering::SeqCst)
    }

    pub(crate) fn acquire(&mut self) -> Acquired {
        use wgpu::CurrentSurfaceTexture as C;
        match self.surface.get_current_texture() {
            C::Success(f) => Acquired::Frame(f, false),
            C::Suboptimal(f) => Acquired::Frame(f, true),
            C::Occluded | C::Timeout | C::Validation => Acquired::Later,
            C::Outdated => {
                self.fit();
                Acquired::Retry
            }
            C::Lost => match self.instance.create_surface(Arc::clone(&self.window)) {
                Ok(s) => {
                    self.surface = s;
                    self.fit();
                    Acquired::Retry
                }
                Err(_) => Acquired::Later,
            },
        }
    }

    /// Fits the surface to the window.
    pub(crate) fn fit(&mut self) {
        let s = self.window.inner_size();
        self.resize(s.width, s.height);
    }

    pub(crate) fn draw(
        &mut self,
        frame: wgpu::SurfaceTexture,
        list: &DrawList,
        ground: Color,
        src: &Sources,
    ) {
        let corner = window_rules::frame_corner_px(
            self.config.alpha_mode == wgpu::CompositeAlphaMode::PreMultiplied,
            self.window.scale_factor() as f32,
            self.window.fullscreen().is_some(),
            self.window.is_maximized(),
        );
        self.renderer.set_window_corner(corner);
        if self.see_through != (corner > 0.0) {
            self.see_through = corner > 0.0;
            self.window.set_transparent(self.see_through);
        }
        self.renderer.draw_to(list, &frame.texture, ground, src);
        self.window.pre_present_notify();
        self.ctx.queue().present(frame);
    }
}
