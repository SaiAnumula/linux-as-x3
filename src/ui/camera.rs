use std::f32::consts::FRAC_PI_2;

/// Radians per logical pixel of pointer travel.
const DRAG_GAIN: f32 = 0.0052;
/// How quickly the model catches up with the pointer, per second.
const DRAG_FOLLOW: f32 = 26.;
/// How quickly a released spin bleeds off, per second.
const COAST_DAMPING: f32 = 4.2;
const MAX_SPIN: f32 = 7.;
/// Angular frequency of the glide between section views.
const GLIDE: f32 = 7.5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Focus {
    #[default]
    Hero,
    Dpi,
    Clicks,
    Sensor,
    Power,
}

impl Focus {
    fn pose(self) -> [f32; 4] {
        match self {
            Self::Hero => [-0.76, 0.73, 1.08, 0.],
            Self::Dpi => [-0.29, -1.37, 1.06, 0.],
            Self::Clicks => [-0.32, 0.82, 1.48, 21.],
            Self::Sensor => [-1.05, -0.58, 1.1, 0.],
            Self::Power => [-0.23, 0.14, 1.39, 25.],
        }
    }
}

#[derive(Clone, Copy)]
struct Grab {
    start: [f32; 2],
    aim: [f32; 2],
}

/// Yaw, pitch, zoom and the model offset along its length.
pub struct Camera {
    focus: Focus,
    pub pose: [f32; 4],
    velocity: [f32; 4],
    grab: Option<Grab>,
    // After a drag the camera holds the user's angle until a section asks for it.
    free: bool,
    hover_pan: bool,
    pub pulse: f32,
    pub power: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            focus: Focus::Hero,
            pose: Focus::Hero.pose(),
            velocity: [0.; 4],
            grab: None,
            free: false,
            hover_pan: true,
            pulse: 0.,
            power: 0.,
        }
    }
}

impl Camera {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn focus(&self) -> Focus {
        self.focus
    }

    pub fn set_hover_pan(&mut self, enabled: bool) {
        self.hover_pan = enabled;
        if !enabled && self.focus != Focus::Hero {
            self.focus = Focus::Hero;
        }
    }

    pub fn hover_focus(&mut self, focus: Focus) {
        if !self.hover_pan || self.grab.is_some() {
            return;
        }
        self.set_focus(focus);
    }

    pub fn set_focus(&mut self, focus: Focus) {
        if focus != self.focus {
            self.free = false;
        }
        self.focus = focus;
    }

    /// Leaves a held angle and glides back to the current section view.
    pub fn settle(&mut self) {
        self.free = false;
    }

    pub fn flash(&mut self) {
        self.pulse = 1.;
        self.free = false;
    }

    pub fn grab(&mut self) {
        let start = [self.pose[0], self.pose[1]];
        self.grab = Some(Grab { start, aim: start });
        self.free = true;
        self.velocity = [0.; 4];
    }

    /// `offset` is the pointer travel since the grab, in logical pixels.
    pub fn drag(&mut self, offset: [f32; 2]) {
        if let Some(grab) = &mut self.grab {
            grab.aim = [
                grab.start[0] + offset[0] * DRAG_GAIN,
                (grab.start[1] + offset[1] * DRAG_GAIN).clamp(-FRAC_PI_2, FRAC_PI_2),
            ];
        }
    }

    pub fn release(&mut self) {
        self.grab = None;
    }

    pub fn advance(&mut self, dt: f32) {
        self.pulse *= (-3. * dt).exp();
        if self.pulse < 1e-4 {
            self.pulse = 0.;
        }
        self.power +=
            ((self.focus == Focus::Power) as u8 as f32 - self.power) * (1. - (-6. * dt).exp());
        if self.power < 1e-4 && self.focus != Focus::Power {
            self.power = 0.;
        } else if (1. - self.power).abs() < 1e-4 && self.focus == Focus::Power {
            self.power = 1.;
        }
        if dt <= 0. {
            return;
        }
        if let Some(grab) = self.grab {
            let follow = 1. - (-DRAG_FOLLOW * dt).exp();
            // Track the spin the pointer imparts so a flick keeps turning on release.
            let smooth = 1. - (-30. * dt).exp();
            for i in 0..2 {
                let step = (grab.aim[i] - self.pose[i]) * follow;
                self.pose[i] += step;
                let spin = (step / dt).clamp(-MAX_SPIN, MAX_SPIN);
                self.velocity[i] += (spin - self.velocity[i]) * smooth;
            }
            return;
        }
        if self.free {
            let decay = (-COAST_DAMPING * dt).exp();
            for i in 0..2 {
                // Integral of the decaying spin over this frame.
                self.pose[i] += self.velocity[i] * (1. - decay) / COAST_DAMPING;
                self.velocity[i] *= decay;
                if self.velocity[i].abs() < 1e-4 {
                    self.velocity[i] = 0.;
                }
            }
            if self.pose[1].abs() >= FRAC_PI_2 {
                self.pose[1] = self.pose[1].clamp(-FRAC_PI_2, FRAC_PI_2);
                self.velocity[1] = 0.;
            }
            return;
        }
        let focus = if self.pulse > 0.04 && self.focus == Focus::Hero {
            Focus::Dpi
        } else {
            self.focus
        };
        let target = focus.pose();
        let decay = (-GLIDE * dt).exp();
        for (i, ((x, v), goal)) in self
            .pose
            .iter_mut()
            .zip(&mut self.velocity)
            .zip(target)
            .enumerate()
        {
            let mut d = *x - goal;
            if d.abs() > std::f32::consts::PI && i < 2 {
                d = d.sin().atan2(d.cos());
            }
            // Critically damped spring, solved exactly for this step.
            let c = *v + GLIDE * d;
            *x = goal + (d + c * dt) * decay;
            *v = (*v - GLIDE * c * dt) * decay;
            if (*x - goal).abs() < 1e-5 && v.abs() < 1e-5 {
                *x = goal;
                *v = 0.;
            }
        }
    }
    pub fn at_rest(&self) -> bool {
        if self.grab.is_some() || self.pulse > 0. {
            return false;
        }
        let target_power = (self.focus == Focus::Power) as u8 as f32;
        if (self.power - target_power).abs() > 1e-4 {
            return false;
        }
        if self.velocity.iter().any(|&v| v != 0.) {
            return false;
        }
        self.free || self.pose == self.focus.pose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1. / 60.;

    #[test]
    fn release_after_multiple_turns_takes_the_short_path_to_the_sensor() {
        let mut camera = Camera::new();
        camera.set_focus(Focus::Dpi);
        let goal = Focus::Dpi.pose();
        camera.pose[0] = goal[0] + 4. * std::f32::consts::TAU + 0.1;
        camera.advance(FRAME);
        assert!((camera.pose[0] - goal[0]).abs() < 0.1);
        for _ in 0..120 {
            camera.advance(FRAME);
        }
        for (value, target) in camera.pose.into_iter().zip(goal) {
            assert!((value - target).abs() < 1e-4);
        }
    }

    #[test]
    fn a_flick_coasts_to_a_stop_and_holds_until_a_section_asks() {
        let mut camera = Camera::new();
        camera.grab();
        for i in 1..=12 {
            camera.drag([i as f32 * 12., 0.]);
            camera.advance(FRAME);
        }
        camera.release();
        let released = camera.pose[0];
        for _ in 0..240 {
            camera.advance(FRAME);
        }
        let rest = camera.pose[0];
        assert!(rest > released + 0.05, "the spin carries on after release");
        for _ in 0..120 {
            camera.advance(FRAME);
        }
        assert!((camera.pose[0] - rest).abs() < 1e-4, "the angle holds");
        camera.set_focus(Focus::Dpi);
        for _ in 0..180 {
            camera.advance(FRAME);
        }
        assert!((camera.pose[1] - Focus::Dpi.pose()[1]).abs() < 1e-3);
    }

    #[test]
    fn dragging_cannot_tip_the_model_past_the_poles() {
        let mut camera = Camera::new();
        camera.grab();
        camera.drag([0., 5000.]);
        for _ in 0..60 {
            camera.advance(FRAME);
        }
        camera.release();
        for _ in 0..60 {
            camera.advance(FRAME);
        }
        assert!(camera.pose[1] <= FRAC_PI_2);
    }

    #[test]
    fn idle_hero_stays_still_and_hover_pan_toggle_gates_hover_focus() {
        let mut camera = Camera::new();
        let start = camera.pose;
        for _ in 0..180 {
            camera.advance(FRAME);
        }
        assert_eq!(camera.pose, start);
        camera.set_hover_pan(false);
        camera.hover_focus(Focus::Dpi);
        assert_eq!(camera.focus(), Focus::Hero);
        camera.set_hover_pan(true);
        camera.hover_focus(Focus::Dpi);
        assert_eq!(camera.focus(), Focus::Dpi);
    }
}
