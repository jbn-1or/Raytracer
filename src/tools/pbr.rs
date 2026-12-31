use super::color::Color;
use super::hittable::HitRecord;
use super::material::{Bsdf, Material};
use super::ray::Ray;
use super::rtweekend::random_double;
use super::sampling::cosine_direction;
use super::vector3::{Vec3, cross, dot, reflect, unit_vector};
use std::f64::consts::{FRAC_1_PI, TAU};

const WHITE: Color = Color::new(1.0, 1.0, 1.0);
const COAT_ALPHA: f64 = 0.025;

/// Linear metallic-roughness surface under a neutral dielectric clearcoat.
#[derive(Clone, Copy)]
pub struct Pbr {
    diffuse: Color,
    f0: Color,
    alpha: f64,
    coat: f64,
    diffuse_probability: f64,
}

impl Material for Pbr {
    fn bsdf(&self, r_in: &Ray, rec: &HitRecord) -> Option<Bsdf> {
        Some(Bsdf::Pbr {
            material: *self,
            normal: rec.normal,
            view: -unit_vector(r_in.direction()),
        })
    }
}

impl Pbr {
    pub fn new(base: Color, metallic: f64, roughness: f64, clearcoat: f64) -> Self {
        let unit = |x: f64| x.clamp(0.0, 1.0);
        let base = Color::new(unit(base.x()), unit(base.y()), unit(base.z()));
        let metal = unit(metallic);
        Self {
            diffuse: base * (1.0 - metal),
            f0: WHITE * (0.04 * (1.0 - metal)) + base * metal,
            // Keep even polished surfaces continuous for solid-angle MIS.
            alpha: unit(roughness).powi(2).max(0.001),
            coat: unit(clearcoat),
            diffuse_probability: 0.7 * (1.0 - metal),
        }
    }

    pub(super) fn sample(self, n: Vec3, v: Vec3) -> Vec3 {
        let coat_probability = 0.2 * self.coat;
        let u = random_double();
        if u < coat_probability {
            sample_ggx(n, v, COAT_ALPHA)
        } else if u < coat_probability + (1.0 - coat_probability) * self.diffuse_probability {
            cosine_direction(n)
        } else {
            sample_ggx(n, v, self.alpha)
        }
    }

    pub(super) fn evaluate(self, n: Vec3, v: Vec3, direction: Vec3) -> (Color, f64) {
        let l = unit_vector(direction);
        let nv = dot(n, v);
        let nl = dot(n, l);
        if !(nv > 0.0 && nl > 0.0) {
            return (Color::zero(), 0.0);
        }
        let h = unit_vector(v + l);
        let nh = dot(n, h).min(1.0);
        let grazing = (1.0 - dot(v, h).clamp(0.0, 1.0)).powi(5);
        let fresnel = self.f0 + (WHITE - self.f0) * grazing;
        let (spec, spec_pdf) = ggx(self.alpha, nh, nv, nl);
        let diffuse_pdf = nl * FRAC_1_PI;
        let mut f = self.diffuse * (WHITE - fresnel) * diffuse_pdf + fresnel * spec;
        let mut pdf =
            self.diffuse_probability * diffuse_pdf + (1.0 - self.diffuse_probability) * spec_pdf;
        if self.coat > 0.0 {
            let (coat, coat_pdf) = ggx(COAT_ALPHA, nh, nv, nl);
            let weight = self.coat * (0.04 + 0.96 * grazing);
            f = f * (1.0 - weight) + WHITE * (weight * coat);
            let p = 0.2 * self.coat;
            pdf = (1.0 - p) * pdf + p * coat_pdf;
        }
        (f, pdf)
    }
}

// Visible GGX normals via spherical caps (Dupuy & Benyoub). Stretch into the
// isotropic hemisphere, sample a cap around n, then unstretch the halfway vector.
fn sample_ggx(n: Vec3, v: Vec3, alpha: f64) -> Vec3 {
    let stretch = |w| alpha * w + ((1.0 - alpha) * dot(n, w)) * n;
    let view = unit_vector(stretch(v));
    let axis = if n.x().abs() < 0.9 {
        Vec3::new(1.0, 0.0, 0.0)
    } else {
        Vec3::new(0.0, 1.0, 0.0)
    };
    let t = unit_vector(cross(n, axis));
    let z = 1.0 - random_double() * (1.0 + dot(n, view));
    let (sin, cos) = (TAU * random_double()).sin_cos();
    let cap = z * n + (1.0 - z * z).max(0.0).sqrt() * (cos * t + sin * cross(n, t));
    // Do not retry below-horizon reflections: they carry zero throughput.
    reflect(-v, unit_vector(stretch(view + cap)))
}

// VNDF reflection PDF = D * G1(v) / (4 n.v). The projected Smith BRDF
// without Fresnel differs from this density only by G1(l).
fn ggx(alpha: f64, nh: f64, nv: f64, nl: f64) -> (f64, f64) {
    let a2 = alpha * alpha;
    let d = FRAC_1_PI * a2 / (1.0 + (a2 - 1.0) * nh * nh).powi(2);
    let smith_den = |x: f64| x + (a2 + (1.0 - a2) * x * x).sqrt();
    let pdf = 0.5 * d / smith_den(nv);
    (pdf * 2.0 * nl / smith_den(nl), pdf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oblique_metal_is_reciprocal_and_peaks_at_reflection() {
        let n = Vec3::new(0.0, 1.0, 0.0);
        let v = Vec3::new(0.8, 0.6, 0.0);
        let metal = Pbr::new(WHITE, 1.0, 0.0, 0.0);
        let hit = HitRecord {
            normal: n,
            ..HitRecord::default()
        };
        let bsdf = metal.bsdf(&Ray::new(v, -3.0 * v), &hit).unwrap();
        let (peak, pdf) = bsdf.evaluate(reflect(-v, n));
        let (off, _) = bsdf.evaluate(n);
        assert!(peak.x().is_finite() && peak.x() > off.x() && pdf > 0.0);
        assert!((off.x() - metal.evaluate(n, n, v).0.x() / 0.6).abs() < 1e-12);
        assert_eq!(bsdf.evaluate(-n), (Color::zero(), 0.0));
    }
}
