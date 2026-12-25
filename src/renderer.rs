//! egui renders into an owned GLES texture, then joins native surface render elements.

use crate::pixel_element::PixelElement;
use anyhow::Result;
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, Frame, Offscreen, Renderer,
            element::{
                Kind,
                texture::{TextureRenderBuffer, TextureRenderElement},
            },
            gles::{GlesError, GlesTexture},
            glow::GlowRenderer,
        },
    },
    utils::{Physical, Rectangle, Size, Transform},
};
use std::time::{Duration, Instant};
use tarot_core::{Command, Layout, ShellModel, scale::Scale};

pub struct ShellFrame<'a> {
    pub model: &'a ShellModel,
    pub layout: Layout,
    pub presentation: &'a tarot_core::motion::Presentation,
    pub fullscreen: bool,
    pub physical: Size<i32, Physical>,
    pub scale: Scale,
    pub events: Vec<egui::Event>,
    pub access: Option<&'a tarot_access::Access>,
    /// The shell has the keys, not an app.
    pub focused: bool,
}

pub fn dmabuf_capabilities(
    renderer: &GlowRenderer,
) -> (Vec<smithay::backend::allocator::Format>, Option<u64>) {
    use smithay::backend::{egl::EGLDevice, renderer::ImportDma};
    use std::os::unix::fs::MetadataExt;
    let formats = renderer.dmabuf_formats().into_iter().collect();
    let device = EGLDevice::device_for_display(renderer.egl_context().display())
        .ok()
        .and_then(|device| {
            device
                .render_device_path()
                .or_else(|_| device.drm_device_path())
                .ok()
        })
        .and_then(|path| std::fs::metadata(path).ok())
        .filter(|metadata| metadata.rdev() != 0)
        .map(|metadata| metadata.rdev());
    (formats, device)
}

pub struct ShellRenderer {
    pub cards: crate::card_renderer::Cards,
    context: egui::Context,
    painter: Option<egui_glow::Painter>,
    texture: Option<TextureRenderBuffer<GlesTexture>>,
    wallpaper: Option<TextureRenderBuffer<GlesTexture>>,
    extent: Option<(Size<i32, Physical>, Scale)>,
    /// The theme whose wallpaper was painted last.
    painted: Option<tarot_core::appearance::Theme>,
    start: Instant,
    recovery: Option<crate::recovery::Renderer>,
    cancelled_generation: Option<u64>,
}

impl ShellRenderer {
    pub fn new() -> Self {
        let context = egui::Context::default();
        context.set_visuals(egui::Visuals::dark());
        Self {
            cards: Default::default(),
            context,
            painter: None,
            texture: None,
            wallpaper: None,
            extent: None,
            painted: None,
            start: Instant::now(),
            recovery: None,
            cancelled_generation: None,
        }
    }

    pub fn initialize(&mut self, renderer: &mut GlowRenderer) -> Result<()> {
        if self.painter.is_none() {
            self.painter = Some(renderer.with_context(|gl| {
                use glow::HasContext;
                // SAFETY: with_context makes this compositor-owned
                // context current on the rendering thread.
                unsafe {
                    tracing::info!(
                        vendor = %gl.get_parameter_string(glow::VENDOR),
                        renderer = %gl.get_parameter_string(glow::RENDERER),
                        version = %gl.get_parameter_string(glow::VERSION),
                        "shell graphics initialized"
                    );
                }
                egui_glow::Painter::new(gl.clone(), "", None, false)
            })??);
        }
        Ok(())
    }

    pub fn update(
        &mut self,
        renderer: &mut GlowRenderer,
        frame: ShellFrame<'_>,
    ) -> Result<(Vec<Command>, Duration)> {
        let ShellFrame {
            model,
            layout,
            presentation,
            fullscreen,
            physical,
            scale,
            mut events,
            access,
            focused,
        } = frame;
        self.initialize(renderer)?;
        let painter = self.painter.as_mut().expect("painter initialized");
        let resized = self.extent != Some((physical, scale));
        if resized {
            let texture =
                renderer.create_buffer(Fourcc::Abgr8888, (physical.w, physical.h).into())?;
            self.texture = Some(TextureRenderBuffer::from_texture(
                renderer,
                texture,
                1,
                Transform::Flipped180,
                None,
            ));
            let background =
                renderer.create_buffer(Fourcc::Abgr8888, (physical.w, physical.h).into())?;
            self.wallpaper = Some(TextureRenderBuffer::from_texture(
                renderer,
                background,
                1,
                Transform::Flipped180,
                None,
            ));
            self.extent = Some((physical, scale));
        }
        if let Some(access) = access {
            access.prepare(&self.context);
            events.extend(access.request());
        }
        tarot_ui::prepare_pointer_input(&self.context, &events);
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(layout.width, layout.height),
            )),
            time: Some(self.start.elapsed().as_secs_f64()),
            events,
            focused: true,
            max_texture_side: Some(painter.max_texture_side()),
            ..Default::default()
        };
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(scale.factor() as f32);
        let predicted = Duration::from_secs_f32(input.predicted_dt);
        let mut commands = Vec::new();
        let theme = tarot_ui::theme::current().theme;
        let repaper = resized || self.painted != Some(theme);
        let mut wallpaper = None;
        let mut output = self.context.run(input, |ctx| {
            // Asked for in here, so that a new theme's picture is uploaded with this frame.
            wallpaper = repaper.then(|| tarot_ui::wallpaper(ctx, layout));
            // Only retain the final pass. Effects are applied after Context::run.
            commands =
                tarot_ui::show_with_native_fullscreen(ctx, model, layout, presentation, fullscreen);
        });
        if let Some(access) = access {
            access.publish(&mut output, focused);
        }
        let repaint = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|view| view.repaint_delay)
            // egui asks a frame early. The timer is exact: woken early, a blinking caret would
            // be drawn again and again until its time comes.
            .map(|delay| match delay {
                Duration::ZERO => delay,
                _ => delay.saturating_add(predicted),
            })
            .unwrap_or(Duration::MAX);
        let primitives = self
            .context
            .tessellate(output.shapes, output.pixels_per_point);
        paint_layer(
            renderer,
            painter,
            self.texture.as_mut().expect("texture allocated"),
            physical,
            output.pixels_per_point,
            &primitives,
            &output.textures_delta,
        )?;
        if let Some(shape) = wallpaper {
            let shapes = vec![egui::epaint::ClippedShape {
                clip_rect: egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(layout.width, layout.height),
                ),
                shape,
            }];
            let primitives = self.context.tessellate(shapes, output.pixels_per_point);
            paint_layer(
                renderer,
                painter,
                self.wallpaper.as_mut().expect("wallpaper allocated"),
                physical,
                output.pixels_per_point,
                &primitives,
                &egui::TexturesDelta::default(),
            )?;
            self.painted = Some(theme);
        }
        Ok((commands, repaint))
    }

    pub fn textures(&self) -> usize {
        self.context.tex_manager().read().num_allocated()
    }

    pub fn element(&self) -> Option<PixelElement<TextureRenderElement<GlesTexture>>> {
        self.texture.as_ref().map(|texture| {
            PixelElement(TextureRenderElement::from_texture_render_buffer(
                (0.0, 0.0),
                texture,
                None,
                None,
                None,
                Kind::Unspecified,
            ))
        })
    }

    pub fn wallpaper_element(&self) -> Option<PixelElement<TextureRenderElement<GlesTexture>>> {
        self.wallpaper.as_ref().map(|texture| {
            PixelElement(TextureRenderElement::from_texture_render_buffer(
                (0.0, 0.0),
                texture,
                None,
                None,
                None,
                Kind::Unspecified,
            ))
        })
    }

    pub fn cancel_normal_input(&mut self, generation: u64) {
        if self.cancelled_generation != Some(generation) {
            // Drop normal widget presses/focus without evaluating the normal UI.
            self.context = egui::Context::default();
            self.context.set_visuals(egui::Visuals::dark());
            self.extent = None;
            self.cancelled_generation = Some(generation);
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn update_recovery(
        &mut self,
        renderer: &mut GlowRenderer,
        physical: Size<i32, Physical>,
        scale: Scale,
        picture: crate::recovery::Picture,
        events: Vec<egui::Event>,
        capture: Option<&std::path::Path>,
        access: Option<&tarot_access::Access>,
    ) -> Result<(bool, Duration, bool)> {
        self.recovery
            .get_or_insert_with(crate::recovery::Renderer::new)
            .update(renderer, physical, scale, picture, events, capture, access)
    }
    /// The pixels of the start-up picture; only while frames are verified.
    pub fn startup_pixels(&self) -> Option<&[[u8; 4]]> {
        self.recovery.as_ref()?.pixels.as_deref()
    }
    /// Its wallpaper and fonts are not needed again until something fails.
    pub fn release_recovery(&mut self, renderer: &mut GlowRenderer) {
        if let Some(mut recovery) = self.recovery.take() {
            recovery.destroy(renderer);
        }
    }
    pub fn recovery_element(&self) -> Option<PixelElement<TextureRenderElement<GlesTexture>>> {
        self.recovery.as_ref().and_then(|r| r.element())
    }
    pub fn capture_current_framebuffer(&self, size: Size<i32, Physical>) -> Result<Vec<u8>> {
        let painter = self
            .painter
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("shell renderer is not initialized"))?;
        capture_bound(painter, size)
    }
    pub fn destroy(&mut self, renderer: &mut GlowRenderer) {
        self.cards = Default::default();
        if let Some(recovery) = &mut self.recovery {
            recovery.destroy(renderer);
        }
        self.recovery = None;
        if let Some(mut painter) = self.painter.take()
            && let Err(error) = renderer.with_context(|_| painter.destroy())
        {
            tracing::warn!(%error, "destroying egui graphics resources");
        }
        self.texture = None;
        self.wallpaper = None;
    }
}

pub(crate) fn capture_bound(
    painter: &egui_glow::Painter,
    size: Size<i32, Physical>,
) -> Result<Vec<u8>> {
    use glow::HasContext;
    let gl = painter.gl();
    let mut rgba = vec![0; size.w as usize * size.h as usize * 4];
    // On phones with separate display and GPU devices, the scanout buffer
    // belongs to the display driver and may not be mappable by the GPU driver
    // for a direct read. Copy it into a GPU-owned buffer and read that.
    // SAFETY: Called only on the compositor thread immediately after drawing
    // the bound target, with its context current. The temporary objects are
    // deleted and the previous framebuffer binding restored on every path, and
    // the destination is sized for RGBA8.
    let error = unsafe {
        let bound = gl.get_parameter_framebuffer(glow::FRAMEBUFFER_BINDING);
        let storage = gl.create_renderbuffer().map_err(anyhow::Error::msg)?;
        let copy = match gl.create_framebuffer() {
            Ok(copy) => copy,
            Err(error) => {
                gl.delete_renderbuffer(storage);
                anyhow::bail!(error);
            }
        };
        gl.bind_renderbuffer(glow::RENDERBUFFER, Some(storage));
        gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, size.w, size.h);
        gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(copy));
        gl.framebuffer_renderbuffer(
            glow::DRAW_FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::RENDERBUFFER,
            Some(storage),
        );
        gl.read_buffer(if bound.is_none() {
            glow::BACK
        } else {
            glow::COLOR_ATTACHMENT0
        });
        // A blit obeys the scissor, unlike a read.
        let scissor = gl.is_enabled(glow::SCISSOR_TEST);
        gl.disable(glow::SCISSOR_TEST);
        let (w, h) = (size.w, size.h);
        gl.blit_framebuffer(
            0,
            0,
            w,
            h,
            0,
            0,
            w,
            h,
            glow::COLOR_BUFFER_BIT,
            glow::NEAREST,
        );
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(copy));
        gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
        gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
        gl.read_buffer(glow::COLOR_ATTACHMENT0);
        gl.read_pixels(
            0,
            0,
            w,
            h,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelPackData::Slice(Some(&mut rgba)),
        );
        let error = gl.get_error();
        if scissor {
            gl.enable(glow::SCISSOR_TEST);
        }
        gl.bind_framebuffer(glow::FRAMEBUFFER, bound);
        gl.bind_renderbuffer(glow::RENDERBUFFER, None);
        gl.delete_framebuffer(copy);
        gl.delete_renderbuffer(storage);
        error
    };
    anyhow::ensure!(
        error == glow::NO_ERROR,
        "framebuffer readback GL error {error:#x}"
    );
    anyhow::ensure!(
        rgba.iter().any(|byte| *byte != 0),
        "empty framebuffer readback; see the documented NVIDIA rendering issue"
    );
    Ok(rgba)
}

pub(crate) fn paint_layer(
    renderer: &mut GlowRenderer,
    painter: &mut egui_glow::Painter,
    texture: &mut TextureRenderBuffer<GlesTexture>,
    physical: Size<i32, Physical>,
    pixels_per_point: f32,
    primitives: &[egui::ClippedPrimitive],
    delta: &egui::TexturesDelta,
) -> Result<()> {
    texture.render().draw(|texture| {
        let mut framebuffer = renderer.bind(texture)?;
        let mut frame = renderer.render(&mut framebuffer, physical, Transform::Normal)?;
        frame.clear(
            [0.0, 0.0, 0.0, 0.0].into(),
            &[Rectangle::from_size(physical)],
        )?;
        frame.with_context(|_| {
            painter.paint_and_update_textures(
                [physical.w as u32, physical.h as u32],
                pixels_per_point,
                primitives,
                delta,
            )
        })?;
        let _completion = frame.finish()?;
        Ok::<_, GlesError>(vec![Rectangle::from_size((physical.w, physical.h).into())])
    })?;
    Ok(())
}
