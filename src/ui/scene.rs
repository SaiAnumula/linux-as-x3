use super::{
    camera::{Camera, Focus},
    render::Renderer,
};
use gtk::{glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone)]
pub struct Scene {
    pub camera: Rc<RefCell<Camera>>,
    pub time: Rc<Cell<f32>>,
    pub accent: Rc<Cell<[f32; 3]>>,
    pub led: Rc<Cell<[f32; 3]>>,
    area: gtk::GLArea,
    /// A tick callback is animating the camera; it removes itself at rest.
    ticking: Rc<Cell<bool>>,
}
impl Scene {
    pub fn new(area: &gtk::GLArea, hint: &gtk::Label) -> Self {
        let scene = Self {
            camera: Rc::new(RefCell::new(Camera::new())),
            time: Rc::default(),
            accent: Rc::default(),
            led: Rc::default(),
            area: area.clone(),
            ticking: Rc::default(),
        };
        let renderer = Rc::new(RefCell::new(None));
        let state = renderer.clone();
        let hint = hint.clone();
        area.set_has_depth_buffer(true);
        area.set_required_version(3, 0);
        area.connect_realize(move |a| {
            a.make_current();
            let result = if let Some(e) = a.error() {
                Err(e.to_string())
            } else if let Some(ctx) = a
                .context()
                .filter(|ctx| ctx.version() >= if ctx.uses_es() { (3, 0) } else { (3, 3) })
            {
                Renderer::new(ctx.uses_es())
            } else {
                Err("Needs OpenGL 3.3 or GLES 3".into())
            };
            match result {
                Ok(r) => {
                    state.replace(Some(r));
                    a.set_opacity(1.);
                    hint.set_visible(false);
                }
                Err(e) => {
                    eprintln!("3D preview unavailable: {e}");
                    hint.set_label("3D preview unavailable");
                    hint.set_visible(true);
                    a.set_opacity(0.);
                }
            }
        });
        let state = renderer.clone();
        area.connect_unrealize(move |a| {
            a.make_current();
            state.take();
        });
        let current = scene.clone();
        let state = renderer.clone();
        area.connect_render(move |a, _| {
            if let Some(r) = state.borrow().as_ref() {
                r.draw(&current, a.width() as f32, a.height() as f32);
            }
            glib::Propagation::Stop
        });
        let drag = gtk::GestureDrag::new();
        let s = scene.clone();
        drag.connect_drag_begin(move |_, _, _| s.update(Camera::grab));
        let s = scene.clone();
        drag.connect_drag_update(move |_, x, y| s.update(|c| c.drag([x as f32, y as f32])));
        let s = scene.clone();
        drag.connect_drag_end(move |_, _, _| s.update(Camera::release));
        let s = scene.clone();
        drag.connect_cancel(move |_, _| s.update(Camera::release));
        area.add_controller(drag);
        scene
    }

    /// Changes the camera and animates until it comes to rest. Nothing is drawn
    /// while the scene is idle, so an open window costs no CPU or GPU time.
    pub fn update(&self, f: impl FnOnce(&mut Camera)) {
        let rest = {
            let mut c = self.camera.borrow_mut();
            f(&mut c);
            c.at_rest()
        };
        // At rest after the change means nothing moved, so the last frame stands.
        if rest || self.ticking.replace(true) {
            return;
        }
        self.area.queue_render();
        let s = self.clone();
        let last = Cell::new(0i64);
        self.area.add_tick_callback(move |a, clock| {
            let now = clock.frame_time();
            let prev = last.replace(now);
            let dt = if prev == 0 || now <= prev {
                0.
            } else {
                ((now - prev) as f32 / 1e6).min(0.05)
            };
            // The background waves drift only while the model moves.
            s.time
                .set((s.time.get() + dt) % (2000. * std::f32::consts::PI));
            let rest = {
                let mut c = s.camera.borrow_mut();
                c.advance(dt);
                c.at_rest()
            };
            a.queue_render();
            if rest {
                s.ticking.set(false);
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    /// Redraws once for a color change.
    pub fn redraw(&self) {
        self.area.queue_render();
    }

    pub fn watch(&self, widget: &impl IsA<gtk::Widget>, focus: Focus) {
        let motion = gtk::EventControllerMotion::new();
        let s = self.clone();
        motion.connect_enter(move |_, _, _| s.update(|c| c.hover_focus(focus)));
        let s = self.clone();
        motion.connect_leave(move |_| s.update(|c| c.hover_focus(Focus::Hero)));
        widget.add_controller(motion);
        let keys = gtk::EventControllerFocus::new();
        let s = self.clone();
        keys.connect_enter(move |k| {
            if k.widget()
                .and_then(|w| w.root())
                .and_then(|r| r.downcast::<gtk::Window>().ok())
                .is_some_and(|w| w.gets_focus_visible())
            {
                s.update(|c| c.hover_focus(focus));
            }
        });
        let s = self.clone();
        keys.connect_leave(move |_| {
            s.update(|c| {
                if c.focus() == focus {
                    c.hover_focus(Focus::Hero);
                }
            })
        });
        widget.add_controller(keys);
    }
}
