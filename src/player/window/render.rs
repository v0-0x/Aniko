//! Draws mpv's video into a texture for egui to show anywhere in the window.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr;
use std::sync::Arc;

use eframe::glow::{self, HasContext};
use egui::TextureId;
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};

use super::ffi::{self, RenderParam};
use super::mpv::{Mpv, Notify, notify};
use crate::util::{Error, Result};

type GetProcAddress = Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>;

/// What's needed to draw with the window's OpenGL.
#[derive(Clone)]
pub struct Graphics {
    pub gl: Arc<glow::Context>,
    get_proc_address: GetProcAddress,
    /// For decoding on the graphics card, if there is one.
    display: Option<RawDisplayHandle>,
}

impl Graphics {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Result<Self> {
        let missing = || Error::new("The window has no OpenGL.");
        let gl = cc.gl.clone().ok_or_else(missing)?;
        let display = cc.display_handle().ok().map(|d| d.as_raw());
        Ok(Self {
            get_proc_address: cc.get_proc_address.clone().ok_or_else(missing)?,
            // Looking for a graphics card where there's none can crash libva.
            display: display.filter(|_| !is_software(&gl)),
            gl,
        })
    }
}

/// Whether the processor draws, like in a virtual machine.
fn is_software(gl: &glow::Context) -> bool {
    // SAFETY: the window's OpenGL is current while it's made.
    let renderer = unsafe { gl.get_parameter_string(glow::RENDERER) };
    ["llvmpipe", "softpipe", "swrast"]
        .iter()
        .any(|name| renderer.contains(name))
}

/// The picture mpv draws to.
struct Canvas {
    framebuffer: glow::Framebuffer,
    texture: glow::Texture,
    id: TextureId,
    size: [u32; 2],
}

pub struct Renderer {
    /// Freed before mpv is, which is this struct's owner's job to see to.
    context: *mut ffi::RenderContext,
    lib: &'static ffi::Lib,
    gl: Arc<glow::Context>,
    canvas: Option<Canvas>,
    /// Boxed twice: mpv holds a thin pointer to it.
    _update: Box<Notify>,
}

impl Renderer {
    /// The window's OpenGL must be current, as for everything here.
    pub fn new(mpv: &Mpv, graphics: &Graphics, new_frame: Notify) -> Result<Self> {
        let mut init = ffi::OpenGlInitParams {
            get_proc_address: find_function,
            get_proc_address_ctx: ptr::from_ref(&graphics.get_proc_address).cast_mut().cast(),
        };
        let mut params = vec![
            param(
                ffi::RENDER_PARAM_API_TYPE,
                c"opengl".as_ptr().cast_mut().cast(),
            ),
            param(
                ffi::RENDER_PARAM_OPENGL_INIT_PARAMS,
                ptr::from_mut(&mut init).cast(),
            ),
        ];
        // Decoding on the graphics card needs to know the display.
        match graphics.display {
            Some(RawDisplayHandle::Wayland(d)) => {
                params.push(param(ffi::RENDER_PARAM_WL_DISPLAY, d.display.as_ptr()));
            }
            Some(RawDisplayHandle::Xlib(d)) => {
                let display = d.display.map_or(ptr::null_mut(), |d| d.as_ptr());
                params.push(param(ffi::RENDER_PARAM_X11_DISPLAY, display));
            }
            _ => {}
        }
        params.push(param(ffi::RENDER_PARAM_INVALID, ptr::null_mut()));
        let mut context = ptr::null_mut();
        // SAFETY: a live handle and a terminated list; `init` and what it
        // points to are only used during the call.
        mpv.check(unsafe {
            (mpv.lib.render_context_create)(&raw mut context, mpv.handle, params.as_mut_ptr())
        })?;
        let update = Box::new(new_frame);
        // SAFETY: a live context; `update` lives until after it's freed.
        unsafe {
            (mpv.lib.render_context_set_update_callback)(
                context,
                Some(notify),
                ptr::from_ref::<Notify>(&update).cast_mut().cast(),
            );
        }
        Ok(Self {
            context,
            lib: mpv.lib,
            gl: Arc::clone(&graphics.gl),
            canvas: None,
            _update: update,
        })
    }

    /// Draws the current frame, `size` pixels large, if it's a new one or the
    /// size changed. Returns the texture it's in.
    pub fn draw(&mut self, frame: &mut eframe::Frame, size: [u32; 2]) -> Result<TextureId> {
        // SAFETY: a live context.
        let updates = unsafe { (self.lib.render_context_update)(self.context) };
        let size = size.map(|n| n.max(1));
        let resized = self.canvas.as_ref().is_none_or(|c| c.size != size);
        if resized {
            self.resize(frame, size)?;
        }
        let Some(canvas) = &self.canvas else {
            return Err(Error::new("There's nothing to draw on."));
        };
        if resized || updates & ffi::RENDER_UPDATE_FRAME != 0 {
            self.render(canvas);
        }
        Ok(canvas.id)
    }

    fn render(&self, canvas: &Canvas) {
        let mut target = ffi::OpenGlFbo {
            fbo: canvas.framebuffer.0.get() as c_int,
            w: canvas.size[0] as c_int,
            h: canvas.size[1] as c_int,
            internal_format: glow::RGBA8 as c_int,
        };
        // The window is drawn when the display is ready, not when mpv is.
        let mut wait: c_int = 0;
        let mut params = [
            param(
                ffi::RENDER_PARAM_OPENGL_FBO,
                ptr::from_mut(&mut target).cast(),
            ),
            param(
                ffi::RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                ptr::from_mut(&mut wait).cast(),
            ),
            param(ffi::RENDER_PARAM_INVALID, ptr::null_mut()),
        ];
        // SAFETY: OpenGL is current; mpv expects its default state, which
        // egui changes and sets anew before it draws.
        unsafe {
            for state in [
                glow::BLEND,
                glow::CULL_FACE,
                glow::DEPTH_TEST,
                glow::SCISSOR_TEST,
            ] {
                self.gl.disable(state);
            }
            (self.lib.render_context_render)(self.context, params.as_mut_ptr());
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            self.gl.bind_vertex_array(None);
            self.gl.use_program(None);
        }
    }

    fn resize(&mut self, frame: &mut eframe::Frame, [w, h]: [u32; 2]) -> Result<()> {
        // SAFETY: OpenGL is current, and only objects made here are used.
        unsafe {
            let gl = &self.gl;
            let canvas = match self.canvas.take() {
                Some(canvas) => canvas,
                None => {
                    let texture = gl.create_texture().map_err(Error)?;
                    Canvas {
                        framebuffer: gl.create_framebuffer().map_err(Error)?,
                        texture,
                        id: frame.register_native_glow_texture(texture),
                        size: [0, 0],
                    }
                }
            };
            gl.bind_texture(glow::TEXTURE_2D, Some(canvas.texture));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                w as i32,
                h as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            for (name, value) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(canvas.framebuffer));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(canvas.texture),
                0,
            );
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.bind_texture(glow::TEXTURE_2D, None);
            self.canvas = Some(Canvas {
                size: [w, h],
                ..canvas
            });
        }
        Ok(())
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // SAFETY: the last use of the context, with OpenGL current; the
        // callback isn't called once this returns. The texture is egui's now.
        unsafe {
            (self.lib.render_context_free)(self.context);
            if let Some(canvas) = &self.canvas {
                self.gl.delete_framebuffer(canvas.framebuffer);
            }
        }
    }
}

fn param(kind: c_int, data: *mut c_void) -> RenderParam {
    RenderParam { kind, data }
}

/// Finds an OpenGL function for mpv; `context` points to a [`GetProcAddress`].
unsafe extern "C" fn find_function(context: *mut c_void, name: *const c_char) -> *mut c_void {
    // SAFETY: what `Renderer::new` passes, and a null-terminated name.
    unsafe {
        let find = &*context.cast::<GetProcAddress>();
        find(CStr::from_ptr(name)).cast_mut()
    }
}
