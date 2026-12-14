#[path = "markings.rs"]
mod markings;
use super::{Scene, mesh};
use std::cell::Cell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr;

#[link(name = "EGL")]
unsafe extern "C" {
    fn eglGetProcAddress(name: *const c_char) -> *const c_void;
}

struct Uniforms {
    size: i32,
    panel: i32,
    time: i32,
    pulse: i32,
    power: i32,
    pose: i32,
    accent: i32,
    led: i32,
}

pub struct Renderer {
    program: u32,
    uniforms: Uniforms,
    vao: u32,
    atlas: u32,
    buffer: u32,
    count: i32,
    // GLArea has no multisampling, so the scene renders into this target
    // and resolves into GTK's framebuffer.
    msaa: Cell<Option<Msaa>>,
    msaa_failed: Cell<bool>,
}

#[derive(Clone, Copy)]
struct Msaa {
    fbo: u32,
    color: u32,
    depth: u32,
    size: (i32, i32),
    verified: bool,
}

impl Msaa {
    /// Needs the GL context current.
    unsafe fn new(w: i32, h: i32) -> Option<Self> {
        unsafe {
            let mut samples = 0;
            gl::GetIntegerv(gl::MAX_SAMPLES, &mut samples);
            if samples < 2 {
                return None;
            }
            let mut msaa = Self {
                fbo: 0,
                color: 0,
                depth: 0,
                size: (w, h),
                verified: false,
            };
            gl::GenFramebuffers(1, &mut msaa.fbo);
            gl::GenRenderbuffers(1, &mut msaa.color);
            gl::GenRenderbuffers(1, &mut msaa.depth);
            for (rb, format) in [(msaa.color, gl::RGBA8), (msaa.depth, gl::DEPTH_COMPONENT24)] {
                gl::BindRenderbuffer(gl::RENDERBUFFER, rb);
                gl::RenderbufferStorageMultisample(gl::RENDERBUFFER, samples.min(4), format, w, h);
            }
            gl::BindRenderbuffer(gl::RENDERBUFFER, 0);
            gl::BindFramebuffer(gl::FRAMEBUFFER, msaa.fbo);
            for (attachment, rb) in [
                (gl::COLOR_ATTACHMENT0, msaa.color),
                (gl::DEPTH_ATTACHMENT, msaa.depth),
            ] {
                gl::FramebufferRenderbuffer(gl::FRAMEBUFFER, attachment, gl::RENDERBUFFER, rb);
            }
            let complete = gl::CheckFramebufferStatus(gl::FRAMEBUFFER) == gl::FRAMEBUFFER_COMPLETE;
            if complete {
                Some(msaa)
            } else {
                msaa.delete();
                None
            }
        }
    }

    unsafe fn delete(self) {
        unsafe {
            gl::DeleteFramebuffers(1, &self.fbo);
            gl::DeleteRenderbuffers(1, &self.color);
            gl::DeleteRenderbuffers(1, &self.depth);
        }
    }
}

// All GL calls run on GTK's main thread with this area's context current.
impl Renderer {
    pub fn new(es: bool) -> Result<Self, String> {
        gl::load_with(|name| unsafe { eglGetProcAddress(CString::new(name).unwrap().as_ptr()) });
        if !gl::CreateProgram::is_loaded() || !gl::GenVertexArrays::is_loaded() {
            return Err("Missing OpenGL entry points".into());
        }
        let header = if es {
            "#version 300 es\nprecision highp float;\n"
        } else {
            "#version 330 core\n"
        };
        let mut vertices = vec![
            [-1., -1., 0., 0., 0., 0., 0., 1.],
            [3., -1., 0., 0., 0., 0., 0., 1.],
            [-1., 3., 0., 0., 0., 0., 0., 1.],
        ];
        vertices.extend(mesh::mouse());
        unsafe {
            let program = gl::CreateProgram();
            let mut renderer = Self {
                program,
                uniforms: Uniforms {
                    size: -1,
                    panel: -1,
                    time: -1,
                    pulse: -1,
                    power: -1,
                    pose: -1,
                    accent: -1,
                    led: -1,
                },
                vao: 0,
                atlas: 0,
                buffer: 0,
                count: vertices.len() as i32,
                msaa: Cell::new(None),
                msaa_failed: Cell::new(false),
            };
            let mut ok = 0;
            let mut log = [0i8; 2048];
            for (kind, text) in [
                (gl::VERTEX_SHADER, include_str!("studio.vert")),
                (gl::FRAGMENT_SHADER, include_str!("studio.frag")),
            ] {
                let source = CString::new(format!("{header}{text}")).unwrap();
                let shader = gl::CreateShader(kind);
                gl::ShaderSource(shader, 1, &source.as_ptr(), ptr::null());
                gl::CompileShader(shader);
                gl::GetShaderiv(shader, gl::COMPILE_STATUS, &mut ok);
                gl::AttachShader(program, shader);
                gl::DeleteShader(shader);
                if ok == 0 {
                    gl::GetShaderInfoLog(shader, 2048, ptr::null_mut(), log.as_mut_ptr());
                    return Err(CStr::from_ptr(log.as_ptr()).to_string_lossy().into_owned());
                }
            }
            gl::LinkProgram(program);
            gl::GetProgramiv(program, gl::LINK_STATUS, &mut ok);
            if ok == 0 {
                gl::GetProgramInfoLog(program, 2048, ptr::null_mut(), log.as_mut_ptr());
                return Err(CStr::from_ptr(log.as_ptr()).to_string_lossy().into_owned());
            }
            let loc = |s: &CStr| gl::GetUniformLocation(program, s.as_ptr());
            renderer.uniforms = Uniforms {
                size: loc(c"size"),
                panel: loc(c"panel"),
                time: loc(c"time"),
                pulse: loc(c"pulse"),
                power: loc(c"power"),
                pose: loc(c"pose"),
                accent: loc(c"accent"),
                led: loc(c"led"),
            };
            gl::UseProgram(program);
            gl::Uniform1f(loc(c"ground"), mesh::FLOOR);
            gl::Uniform1i(loc(c"atlas"), 0);
            gl::UseProgram(0);
            let mut atlas = markings::atlas().map_err(|e| e.to_string())?;
            let (w, h) = (atlas.width(), atlas.height());
            let pixels = atlas.data().map_err(|e| e.to_string())?;
            gl::GenTextures(1, &mut renderer.atlas);
            gl::ActiveTexture(gl::TEXTURE0);
            gl::BindTexture(gl::TEXTURE_2D, renderer.atlas);
            // Neutral ink has identical R and B in Cairo's native BGRA layout.
            gl::TexImage2D(
                gl::TEXTURE_2D,
                0,
                gl::RGBA8 as i32,
                w,
                h,
                0,
                gl::RGBA,
                gl::UNSIGNED_BYTE,
                pixels.as_ptr().cast(),
            );
            gl::GenerateMipmap(gl::TEXTURE_2D);
            gl::TexParameteri(
                gl::TEXTURE_2D,
                gl::TEXTURE_MIN_FILTER,
                gl::LINEAR_MIPMAP_LINEAR as i32,
            );
            gl::TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, gl::LINEAR as i32);
            gl::BindTexture(gl::TEXTURE_2D, 0);
            gl::GenVertexArrays(1, &mut renderer.vao);
            gl::BindVertexArray(renderer.vao);
            gl::GenBuffers(1, &mut renderer.buffer);
            gl::BindBuffer(gl::ARRAY_BUFFER, renderer.buffer);
            gl::BufferData(
                gl::ARRAY_BUFFER,
                std::mem::size_of_val(vertices.as_slice()) as isize,
                vertices.as_ptr().cast(),
                gl::STATIC_DRAW,
            );
            let stride = std::mem::size_of::<mesh::Vertex>() as i32;
            for (idx, n, offset) in [(0, 3, 0usize), (1, 3, 12), (2, 1, 24), (3, 1, 28)] {
                gl::EnableVertexAttribArray(idx);
                gl::VertexAttribPointer(idx, n, gl::FLOAT, gl::FALSE, stride, offset as *const _);
            }
            gl::BindVertexArray(0);
            gl::BindBuffer(gl::ARRAY_BUFFER, 0);
            Ok(renderer)
        }
    }

    pub fn draw(&self, scene: &Scene, w: f32, h: f32) {
        if w <= 0. || h <= 0. {
            return;
        }
        unsafe {
            let mut target = 0;
            gl::GetIntegerv(gl::DRAW_FRAMEBUFFER_BINDING, &mut target);
            let mut view = [0; 4];
            gl::GetIntegerv(gl::VIEWPORT, view.as_mut_ptr());
            let size = (view[2], view[3]);
            if size.0 <= 0 || size.1 <= 0 {
                return;
            }
            let mut msaa = self.msaa.take();
            if let Some(m) = msaa.filter(|m| m.size != size) {
                m.delete();
                msaa = None;
            }
            if msaa.is_none() && !self.msaa_failed.get() {
                msaa = Msaa::new(size.0, size.1);
                self.msaa_failed.set(msaa.is_none());
            }
            let Some(mut m) = msaa else {
                gl::BindFramebuffer(gl::FRAMEBUFFER, target as u32);
                self.scene(scene, w, h);
                return;
            };
            gl::BindFramebuffer(gl::FRAMEBUFFER, m.fbo);
            gl::Viewport(0, 0, size.0, size.1);
            self.scene(scene, w, h);
            if !m.verified {
                for _ in 0..16 {
                    if gl::GetError() == gl::NO_ERROR {
                        break;
                    }
                }
            }
            gl::BindFramebuffer(gl::READ_FRAMEBUFFER, m.fbo);
            gl::BindFramebuffer(gl::DRAW_FRAMEBUFFER, target as u32);
            gl::Viewport(view[0], view[1], size.0, size.1);
            gl::BlitFramebuffer(
                0,
                0,
                size.0,
                size.1,
                view[0],
                view[1],
                view[0] + size.0,
                view[1] + size.1,
                gl::COLOR_BUFFER_BIT,
                gl::NEAREST,
            );
            gl::BindFramebuffer(gl::FRAMEBUFFER, target as u32);
            // GLES refuses to resolve into a framebuffer of another format.
            // Check once per FBO creation/resize to avoid per-frame GPU stalls.
            if !m.verified {
                if gl::GetError() != gl::NO_ERROR {
                    m.delete();
                    self.msaa_failed.set(true);
                    self.scene(scene, w, h);
                    return;
                }
                m.verified = true;
            }
            self.msaa.set(Some(m));
        }
    }

    fn scene(&self, scene: &Scene, w: f32, h: f32) {
        let cam = scene.camera.borrow();
        let u = &self.uniforms;
        unsafe {
            gl::UseProgram(self.program);
            gl::Uniform2f(u.size, w, h);
            gl::Uniform1f(u.panel, super::PANEL as f32);
            gl::Uniform1f(u.time, scene.time.get());
            gl::Uniform1f(u.pulse, cam.pulse);
            gl::Uniform1f(u.power, cam.power);
            gl::Uniform4fv(u.pose, 1, cam.pose.as_ptr());
            gl::Uniform3fv(u.accent, 1, scene.accent.get().as_ptr());
            gl::Uniform3fv(u.led, 1, scene.led.get().as_ptr());
            gl::ActiveTexture(gl::TEXTURE0);
            gl::BindTexture(gl::TEXTURE_2D, self.atlas);
            gl::BindVertexArray(self.vao);

            // 1. Background wave (no depth test/write or blending).
            gl::Disable(gl::BLEND);
            gl::Disable(gl::DEPTH_TEST);
            gl::DepthMask(gl::FALSE);
            gl::DrawArrays(gl::TRIANGLES, 0, 3);

            // 2. Opaque mouse mesh (depth test/write, no blending).
            gl::Enable(gl::DEPTH_TEST);
            gl::DepthMask(gl::TRUE);
            gl::Clear(gl::DEPTH_BUFFER_BIT);
            let opaque = (self.count - 9).max(0);
            gl::DrawArrays(gl::TRIANGLES, 3, opaque);

            // 3. Translucent floor shadow (skip when viewing from below the desk).
            if cam.pose[1].sin() > 0.02 {
                gl::DepthMask(gl::FALSE);
                gl::Enable(gl::BLEND);
                gl::BlendFuncSeparate(gl::SRC_ALPHA, gl::ONE_MINUS_SRC_ALPHA, gl::ZERO, gl::ONE);
                gl::DrawArrays(gl::TRIANGLES, self.count - 6, 6);
                gl::Disable(gl::BLEND);
                gl::DepthMask(gl::TRUE);
            }

            gl::BindVertexArray(0);
            gl::BindTexture(gl::TEXTURE_2D, 0);
            gl::UseProgram(0);
            gl::Disable(gl::DEPTH_TEST);
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            if let Some(m) = self.msaa.take() {
                m.delete();
            }
            gl::DeleteTextures(1, &self.atlas);
            gl::DeleteBuffers(1, &self.buffer);
            gl::DeleteVertexArrays(1, &self.vao);
            gl::DeleteProgram(self.program);
        }
    }
}
