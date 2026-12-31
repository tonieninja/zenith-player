// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0

//! Delegate the rendering to the [`i_slint_renderer_software::SoftwareRenderer`]

use core::num::NonZeroU32;
use core::ops::DerefMut;
use i_slint_core::graphics::Rgb8Pixel;
use i_slint_core::platform::PlatformError;
use i_slint_core::renderer::DrawOutcome;
pub use i_slint_renderer_software::SoftwareRenderer;
use i_slint_renderer_software::{
    PremultipliedRgbaColor, RepaintBufferType, TargetPixel, blend_argb, blend_argb_over,
    blend_argb_ramp, blend_argb_slice,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use winit::event_loop::ActiveEventLoop;

use super::WinitCompatibleRenderer;

pub struct WinitSoftwareRenderer {
    renderer: SoftwareRenderer,
    #[cfg(target_os = "windows")]
    bands: Rc<RefCell<Option<super::bands::Bands>>>,
    /// Zenith: po dużych klatkach oddaje pasy wszystkich wątków, bo zwykłym wystarcza jeden.
    #[cfg(target_os = "windows")]
    calm: i_slint_core::timers::Timer,
    #[cfg(target_os = "macos")]
    strips: RefCell<Option<super::strips::Strips>>,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    drawn: std::cell::Cell<Option<(u32, u32)>>,
    /// Zenith: strona, od której narysowano okno, i ile klatek po jej zmianie trzeba jeszcze rysować w całości.
    side: std::cell::Cell<(bool, u8)>,
    _context: RefCell<Option<softbuffer::Context<Arc<winit::window::Window>>>>,
    surface: RefCell<
        Option<softbuffer::Surface<Arc<winit::window::Window>, Arc<winit::window::Window>>>,
    >,
}

#[repr(transparent)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SoftBufferPixel(pub u32);

impl From<SoftBufferPixel> for PremultipliedRgbaColor {
    #[inline]
    fn from(pixel: SoftBufferPixel) -> Self {
        let v = pixel.0;
        PremultipliedRgbaColor {
            red: (v >> 16) as u8,
            green: (v >> 8) as u8,
            blue: v as u8,
            alpha: (v >> 24) as u8,
        }
    }
}

impl From<PremultipliedRgbaColor> for SoftBufferPixel {
    #[inline]
    fn from(pixel: PremultipliedRgbaColor) -> Self {
        Self(
            (pixel.alpha as u32) << 24
                | ((pixel.red as u32) << 16)
                | ((pixel.green as u32) << 8)
                | (pixel.blue as u32),
        )
    }
}

impl TargetPixel for SoftBufferPixel {
    #[inline]
    fn blend(&mut self, color: PremultipliedRgbaColor) {
        self.0 = blend_argb(self.0, Self::from(color).0, (u8::MAX - color.alpha) as u32);
    }

    fn blend_slice(slice: &mut [Self], color: PremultipliedRgbaColor) {
        blend_argb_slice(bytemuck::cast_slice_mut(slice), color);
    }

    fn blend_over(slice: &mut [Self], over: &[u32]) {
        blend_argb_over(bytemuck::cast_slice_mut(slice), over);
    }

    fn blend_ramp(slice: &mut [Self], from: [u32; 4], step: [u32; 4]) -> bool {
        blend_argb_ramp(bytemuck::cast_slice_mut(slice), from, step);
        true
    }

    fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self(0xff000000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32))
    }

    fn background() -> Self {
        Self(0)
    }
}

impl WinitSoftwareRenderer {
    /// Zenith: po odbiciu okna stare piksele są po złej stronie; bufory bywają dwa, stąd dwie klatki.
    fn turned(&self) -> bool {
        let (side, left) = self.side.get();
        let now = i_slint_core::mirrored();
        let left = if side == now { left } else { 2 };
        self.side.set((now, left.saturating_sub(1)));
        left > 0
    }

    pub fn new_suspended(
        shared_backend_data: &Rc<crate::SharedBackendData>,
    ) -> Result<Box<dyn WinitCompatibleRenderer>, PlatformError> {
        if shared_backend_data.requested_graphics_api.is_some() {
            return Err("The software renderer doesn't support a graphics API selection".into());
        }
        Ok(Box::new(Self {
            renderer: SoftwareRenderer::new(),
            #[cfg(target_os = "windows")]
            bands: Default::default(),
            #[cfg(target_os = "windows")]
            calm: Default::default(),
            #[cfg(target_os = "macos")]
            strips: Default::default(),
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            drawn: Default::default(),
            side: Default::default(),
            _context: RefCell::new(None),
            surface: RefCell::new(None),
        }))
    }
}

/// Zenith: kawałek bufora okna dla jednego wątku; `y0` to jego pierwszy wiersz.
pub(super) struct Rows<'a> {
    pub(super) buffer: &'a mut [SoftBufferPixel],
    pub(super) width: usize,
    pub(super) y0: usize,
}

impl i_slint_renderer_software::LineBufferProvider for Rows<'_> {
    type TargetPixel = SoftBufferPixel;
    fn process_line(
        &mut self,
        line: usize,
        range: core::ops::Range<usize>,
        render_fn: impl FnOnce(&mut [Self::TargetPixel]),
    ) {
        render_fn(&mut self.buffer[(line - self.y0) * self.width..][range]);
    }
}

impl WinitSoftwareRenderer {
    /// Zenith: duży obszar dzieli się na tyle części, ile jest wątków.
    fn draw_rows(
        &self,
        buffer: &mut [SoftBufferPixel],
        width: usize,
    ) -> i_slint_renderer_software::PhysicalRegion {
        let Some(frame) = self.renderer.prepare() else { return Default::default() };
        let region = frame.region();
        let top = region.iter().map(|(p, _)| p.y.max(0) as usize).min().unwrap_or(0);
        let bottom = region.iter().map(|(p, s)| p.y.max(0) as usize + s.height as usize).max().unwrap_or(0);
        let parts = super::pool::needed(frame.area());
        let rows = (bottom - top).div_ceil(parts).max(1);
        let chunks = buffer[top * width..].chunks_mut(rows * width).take(parts).enumerate();
        let chunks: Vec<_> = chunks
            .map(|(n, buffer)| std::sync::Mutex::new(Rows { buffer, width, y0: top + n * rows }))
            .collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let draw = || {
            while let Some(part) = chunks.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                let mut part = part.lock().unwrap_or_else(|p| p.into_inner());
                super::pool::part(|| frame.draw(part.y0..(part.y0 + rows).min(bottom), &mut *part));
            }
        };
        super::pool::run(parts, &draw, draw);
        region
    }
}

impl super::WinitCompatibleRenderer for WinitSoftwareRenderer {
    fn render(&self, window: &i_slint_core::api::Window) -> Result<DrawOutcome, PlatformError> {
        let size = window.size();

        let Some((width, height)) = size.width.try_into().ok().zip(size.height.try_into().ok())
        else {
            // Nothing to render
            return Ok(DrawOutcome::Success);
        };

        let mut borrowed_surface = self.surface.borrow_mut();
        let Some(surface) = borrowed_surface.as_mut() else {
            // Nothing to render
            return Ok(DrawOutcome::Success);
        };

        let winit_window = surface.window().clone();

        #[cfg(target_os = "windows")]
        return self.render_bands(&winit_window, width, height, window.scale_factor());

        #[cfg(target_os = "macos")]
        return self.render_strips(&winit_window, width, height);

        #[allow(unreachable_code)]
        surface
            .resize(width, height)
            .map_err(|e| format!("Error resizing softbuffer surface: {e}"))?;

        let mut target_buffer = match surface.buffer_mut() {
            Ok(buffer) => buffer,
            // Zenith: bufor trzyma jeszcze kompozytor, klatka pójdzie w następnym obiegu
            Err(softbuffer::SoftBufferError::PlatformError(Some(why), None)) if why == "buffer busy" => {
                return Ok(DrawOutcome::Skipped);
            }
            Err(e) => return Err(format!("Error retrieving softbuffer rendering buffer: {e}").into()),
        };

        let age = target_buffer.age();
        self.renderer.set_repaint_buffer_type(match age {
            _ if self.turned() => RepaintBufferType::NewBuffer,
            1 => RepaintBufferType::ReusedBuffer,
            2 => RepaintBufferType::SwappedBuffers,
            _ => RepaintBufferType::NewBuffer,
        });

        let region = if std::env::var_os("SLINT_LINE_BY_LINE").is_none() {
            let buffer: &mut [SoftBufferPixel] =
                bytemuck::cast_slice_mut(target_buffer.deref_mut());
            self.draw_rows(buffer, width.get() as usize)
        } else {
            // SLINT_LINE_BY_LINE is set and this is a debug mode where we also render in a Rgb565Pixel
            struct FrameBuffer<'a> {
                buffer: &'a mut [u32],
                line: Vec<i_slint_renderer_software::Rgb565Pixel>,
            }
            impl i_slint_renderer_software::LineBufferProvider for FrameBuffer<'_> {
                type TargetPixel = i_slint_renderer_software::Rgb565Pixel;
                fn process_line(
                    &mut self,
                    line: usize,
                    range: core::ops::Range<usize>,
                    render_fn: impl FnOnce(&mut [Self::TargetPixel]),
                ) {
                    let line_begin = line * self.line.len();
                    let sub = &mut self.line[..range.len()];
                    render_fn(sub);
                    for (dst, src) in self.buffer[line_begin..][range].iter_mut().zip(sub) {
                        let p = Rgb8Pixel::from(*src);
                        *dst =
                            0xff000000 | ((p.r as u32) << 16) | ((p.g as u32) << 8) | (p.b as u32);
                    }
                }
            }
            self.renderer.render_by_line(FrameBuffer {
                buffer: &mut target_buffer,
                line: vec![Default::default(); width.get() as usize],
            })
        };

        let damage = region
            .iter()
            .filter_map(|(pos, size)| {
                Some(softbuffer::Rect {
                    x: pos.x as u32,
                    y: pos.y as u32,
                    width: NonZeroU32::new(size.width)?,
                    height: NonZeroU32::new(size.height)?,
                })
            })
            .collect::<Vec<_>>();
        if !damage.is_empty() {
            winit_window.pre_present_notify();
            target_buffer
                .present_with_damage(&damage)
                .map_err(|e| format!("Error presenting softbuffer buffer: {e}"))?;
        }
        Ok(DrawOutcome::Success)
    }

    fn as_core_renderer(&self) -> &dyn i_slint_core::renderer::Renderer {
        &self.renderer
    }

    fn occluded(&self, hidden: bool) {
        // Zenith: niewidoczne okno oddaje pasy i pamięć podręczną renderera
        if hidden {
            #[cfg(target_os = "windows")]
            self.bands.take();
            // okno zasłonięte innym programem macOS pokaże od razu, więc pasy traci tylko schowane
            #[cfg(target_os = "macos")]
            if self.surface.borrow().as_ref().is_some_and(|s| s.window().is_visible() == Some(false)) {
                self.strips.take();
            }
            self.renderer.free_memory();
        }
        // On X11 and Windows, the buffer is completely cleared when the window is hidden
        // and the buffer age doesn't respect that, so clean the partial rendering cache
        self.renderer.set_repaint_buffer_type(RepaintBufferType::NewBuffer);
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        self.drawn.set(None);
    }

    fn resume(
        &self,
        active_event_loop: &ActiveEventLoop,
        window_attributes: winit::window::WindowAttributes,
        _window_adapter_weak: std::rc::Weak<crate::winitwindowadapter::WinitWindowAdapter>,
    ) -> Result<Arc<winit::window::Window>, PlatformError> {
        let winit_window =
            active_event_loop.create_window(window_attributes).map_err(|winit_os_error| {
                PlatformError::from(format!(
                    "Error creating native window for software rendering: {winit_os_error}"
                ))
            })?;
        let winit_window = Arc::new(winit_window);

        let context = softbuffer::Context::new(winit_window.clone())
            .map_err(|e| format!("Error creating softbuffer context: {e}"))?;

        let surface = softbuffer::Surface::new(&context, winit_window.clone()).map_err(
            |softbuffer_error| format!("Error creating softbuffer surface: {softbuffer_error}"),
        )?;

        *self._context.borrow_mut() = Some(context);
        *self.surface.borrow_mut() = Some(surface);

        Ok(winit_window)
    }

    fn suspend(&self) -> Result<(), PlatformError> {
        drop(self.surface.borrow_mut().take());
        drop(self._context.borrow_mut().take());
        self.occluded(true);
        Ok(())
    }
}

#[cfg(target_os = "macos")]
impl WinitSoftwareRenderer {
    /// Zenith: tylko zmienione wiersze, każdy pas do swojej warstwy.
    fn render_strips(
        &self,
        winit_window: &winit::window::Window,
        width: NonZeroU32,
        height: NonZeroU32,
    ) -> Result<DrawOutcome, PlatformError> {
        // skala samego ekranu: ta ze Slinta ma w sobie powiększenie interfejsu, a warstwy go nie znają
        let scale = winit_window.scale_factor();
        let size = (width.get(), height.get());
        let grid = (size.0 as usize, size.1 as usize);
        let mut strips = self.strips.borrow_mut();
        let kept = strips.as_ref().is_some_and(|s| s.fits(grid, scale));
        let whole = self.turned() || !kept || self.drawn.get() != Some(size);
        self.renderer.set_repaint_buffer_type(if whole {
            RepaintBufferType::NewBuffer
        } else {
            RepaintBufferType::ReusedBuffer
        });
        winit_window.pre_present_notify();
        let Some(frame) = self.renderer.prepare() else { return Ok(DrawOutcome::Success) };
        super::strips::at_once(|| {
            if !kept {
                *strips = super::strips::Strips::new(winit_window, grid, scale);
            }
            let Some(strips) = strips.as_mut() else {
                // zmiany z tej klatki przepadły, więc następna musi być cała
                self.drawn.set(None);
                return Err("Cannot create the window strips".into());
            };
            strips.paint(&frame);
            self.drawn.set(Some(size));
            Ok(DrawOutcome::Success)
        })
    }
}

/// Zenith: krótsza przerwa zakładałaby pasy od nowa między kolejnymi obrotami kółka.
#[cfg(target_os = "windows")]
const CALM: core::time::Duration = core::time::Duration::from_secs(1);

#[cfg(target_os = "windows")]
impl WinitSoftwareRenderer {
    /// Zenith: tylko zmienione piksele, pasami prosto do powierzchni okna trzymanej przez DWM.
    fn render_bands(
        &self,
        winit_window: &winit::window::Window,
        width: NonZeroU32,
        height: NonZeroU32,
        scale: f32,
    ) -> Result<DrawOutcome, PlatformError> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let handle = winit_window.window_handle().map_err(|e| format!("No window handle: {e}"))?;
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return Err("Not a Win32 window".into());
        };
        let hwnd = windows::Win32::Foundation::HWND(win32.hwnd.get() as *mut core::ffi::c_void);
        super::bands::meter(win32.hwnd.get(), super::bands::Stage::Begun);
        let size = (width.get(), height.get());
        // obszar odsłonięty przez system (okno wraca zza krawędzi ekranu) nie ma treści, więc wtedy rysujemy całość
        // SAFETY: hwnd to żywe okno tego wątku, prostokąt wyjściowy pominięty
        let exposed = unsafe { windows::Win32::Graphics::Gdi::GetUpdateRect(hwnd, None, false) }.as_bool();
        for rect in super::bands::blank(win32.hwnd.get()) {
            use i_slint_core::lengths::{LogicalPoint, LogicalRect};
            let [x0, y0, x1, y1] = rect.map(|v| v as f32 / scale);
            let rect = LogicalRect::from_points([LogicalPoint::new(x0, y0), LogicalPoint::new(x1, y1)]);
            self.as_core_renderer().mark_dirty_region(rect.into());
        }
        // powierzchnia okna trzyma poprzednią klatkę, dopóki rozmiar się nie zmieni
        let whole = super::bands::REPAINT.with(|f| f.replace(false)) || self.turned();
        self.renderer.set_repaint_buffer_type(if self.drawn.get() == Some(size) && !exposed && !whole {
            RepaintBufferType::ReusedBuffer
        } else {
            RepaintBufferType::NewBuffer
        });
        winit_window.pre_present_notify();
        if let Some(frame) = self.renderer.prepare() {
            let lanes = super::bands::Bands::lanes(&frame, size.1 as usize);
            let mut bands = self.bands.borrow_mut();
            if !bands.as_ref().is_some_and(|b| b.fits(hwnd, size.0 as usize, lanes)) {
                *bands = super::bands::Bands::new(hwnd, size.0 as usize, lanes);
            }
            let Some(bands) = bands.as_mut() else {
                // zmiany z tej klatki przepadły, więc następna musi być cała
                self.drawn.set(None);
                return Err("Cannot create the band buffer".into());
            };
            bands.paint(hwnd, frame);
            if lanes > 1 {
                let bands = self.bands.clone();
                self.calm.start(i_slint_core::timers::TimerMode::SingleShot, CALM, move || drop(bands.take()));
            }
        }
        self.drawn.set(Some(size));
        Ok(DrawOutcome::Success)
    }
}
