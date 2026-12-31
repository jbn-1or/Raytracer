use crate::tools::color::Color;

#[derive(Default, Copy, Clone)]
pub(super) struct Pixel {
    pub count: u32,
    pub mean: Color,
    pub m2: Color,
}

impl Pixel {
    pub fn push(&mut self, sample: Color) {
        self.count += 1;
        let delta = sample - self.mean;
        self.mean += delta / f64::from(self.count);
        self.m2 += delta * (sample - self.mean);
    }

    pub fn converged(&self, min_samples: u32, tolerance: f64) -> bool {
        if tolerance == 0. || self.count < min_samples || self.count % 8 != 0 {
            return false;
        }
        // Welford variance, approximate 95% confidence interval per channel.
        let n = f64::from(self.count);
        (0..3).all(|c| {
            let error = 1.96 * (self.m2[c] / (n * (n - 1.))).sqrt();
            error <= tolerance * self.mean[c].abs().max(0.001)
        })
    }
}

#[test]
fn convergence_requires_all_channels() {
    let mut pixel = Pixel::default();
    for _ in 0..32 {
        pixel.push(Color::new(1., 1., 1.));
    }
    assert!(pixel.converged(32, 0.01));
    assert!(!pixel.converged(33, 0.01));
    assert!(!pixel.converged(32, 0.));
    for _ in 0..8 {
        pixel.push(Color::new(1., 1., 6.));
    }
    assert!(!pixel.converged(32, 0.01));
    assert!((pixel.mean.z() - 2.).abs() < 1e-10);
    assert!((pixel.m2.z() - 160.).abs() < 1e-10);
}
