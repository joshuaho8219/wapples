//! Spring animation with an exact closed-form step, so motion looks identical at 60 Hz and 240 Hz
//! and never blows up after a long frame.

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    omega: f32,
    zeta: f32,
    eps: f32,
}

impl Spring {
    /// `response` is roughly the settle time in seconds; `damping` of 1.0 has no overshoot.
    pub fn new(value: f32, response: f32, damping: f32) -> Self {
        Spring { value, velocity: 0.0, target: value, omega: std::f32::consts::TAU / response, zeta: damping, eps: 0.001 }
    }

    /// Distance from the target at which the spring is considered at rest.
    pub fn eps(mut self, eps: f32) -> Self {
        self.eps = eps;
        self
    }

    pub fn to(&mut self, target: f32) {
        self.target = target;
    }

    /// Head for `target`, or be there at once when motion is unwanted.
    pub fn go(&mut self, target: f32, calm: bool) {
        if calm {
            self.snap(target);
        } else {
            self.to(target);
        }
    }

    pub fn snap(&mut self, v: f32) {
        self.value = v;
        self.target = v;
        self.velocity = 0.0;
    }

    pub fn settled(&self) -> bool {
        self.value == self.target && self.velocity == 0.0
    }

    /// Advance by `dt` seconds. Returns true while still moving.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.settled() {
            return false;
        }
        let (w, z) = (self.omega, self.zeta);
        let x0 = self.value - self.target;
        let v0 = self.velocity;
        let (x, v) = if z < 0.999 {
            let wd = w * (1.0 - z * z).sqrt();
            let e = (-z * w * dt).exp();
            let (s, c) = (wd * dt).sin_cos();
            let b = (v0 + z * w * x0) / wd;
            let x = e * (x0 * c + b * s);
            (x, -z * w * x + e * (b * wd * c - x0 * wd * s))
        } else {
            let e = (-w * dt).exp();
            let b = v0 + w * x0;
            (e * (x0 + b * dt), e * (v0 - w * b * dt))
        };
        self.value = self.target + x;
        self.velocity = v;
        if x.abs() < self.eps && v.abs() < self.eps * w {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(mut s: Spring, dt: f32, secs: f32) -> (f32, bool) {
        let mut moving = true;
        let mut t = 0.0;
        while t < secs {
            moving = s.step(dt);
            t += dt;
        }
        (s.value, moving)
    }

    #[test]
    fn reaches_target_and_stops() {
        for z in [0.6, 0.8, 1.0] {
            let mut s = Spring::new(0.0, 0.35, z);
            s.to(1.0);
            let (v, moving) = run(s, 1.0 / 60.0, 3.0);
            assert_eq!(v, 1.0);
            assert!(!moving, "a settled spring must report idle so the app can sleep");
        }
    }

    #[test]
    fn frame_rate_independent() {
        for z in [0.7, 1.0] {
            let mut s = Spring::new(0.0, 0.4, z);
            s.to(100.0);
            let a = run(s, 1.0 / 60.0, 0.2).0;
            let b = run(s, 1.0 / 240.0, 0.2).0;
            assert!((a - b).abs() < 1.2, "z={z}: {a} vs {b}");
        }
    }

    #[test]
    fn survives_a_long_stall() {
        let mut s = Spring::new(0.0, 0.3, 0.7);
        s.to(50.0);
        s.step(5.0);
        assert!((s.value - 50.0).abs() < 0.01);
    }
}
