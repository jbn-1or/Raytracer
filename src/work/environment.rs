use crate::tools::{
    color::Color,
    hittable::{HitRecord, Hittable},
    material::Material,
    ray::Ray,
    rtweekend::random_double,
    vector3::{Vec3, unit_vector},
};
use image::Rgb32FImage;
use std::{
    f64::consts::{PI, TAU},
    sync::Arc,
};

struct Map {
    image: Rgb32FImage,
    cdf: Vec<f64>,
    rotation: f64,
    gain: f64,
}

fn row_area(y: u32, w: u32, h: u32) -> f64 {
    let step = PI / h as f64;
    TAU / w as f64 * ((y as f64 * step).cos() - ((y + 1) as f64 * step).cos())
}

impl Map {
    fn new(image: Rgb32FImage, rotation: f64, gain: f64) -> Self {
        let (w, h) = image.dimensions();
        let mut cdf = Vec::with_capacity(1 + w as usize * h as usize);
        cdf.push(0.);
        for (y, row) in image.rows().enumerate() {
            let area = row_area(y as u32, w, h);
            for p in row {
                let [r, g, b] = p.0.map(f64::from);
                let power = (0.2126 * r + 0.7152 * g + 0.0722 * b).max(0.);
                cdf.push(cdf.last().unwrap() + area * power);
            }
        }
        Self {
            image,
            cdf,
            rotation,
            gain,
        }
    }
    fn total(&self) -> f64 {
        *self.cdf.last().unwrap()
    }
    fn uv(&self, d: Vec3) -> (f64, f64) {
        let n = unit_vector(d);
        (
            (0.5 + (n.z().atan2(n.x()) - self.rotation) / TAU).rem_euclid(1.),
            n.y().clamp(-1., 1.).acos() / PI,
        )
    }
    fn texel(&self, u: f64, v: f64) -> (u32, u32) {
        let (w, h) = self.image.dimensions();
        (
            ((u * w as f64) as u32).min(w - 1),
            ((v * h as f64) as u32).min(h - 1),
        )
    }
    fn sample(&self) -> Vec3 {
        let (w, h) = self.image.dimensions();
        let target = random_double() * self.total();
        let i = self
            .cdf
            .partition_point(|x| *x <= target)
            .min(self.cdf.len() - 1)
            - 1;
        let x = i % w as usize;
        let y = i / w as usize;
        let az = ((x as f64 + random_double()) / w as f64 - 0.5) * TAU + self.rotation;
        let step = PI / h as f64;
        let top = (y as f64 * step).cos();
        let cos = top + random_double() * (((y + 1) as f64 * step).cos() - top);
        let sin = (1. - cos * cos).max(0.).sqrt();
        Vec3::new(sin * az.cos(), cos, sin * az.sin())
    }
    fn pdf(&self, d: Vec3) -> f64 {
        if self.total() == 0. {
            return 0.;
        }
        let (u, v) = self.uv(d);
        let (x, y) = self.texel(u, v);
        let (w, h) = self.image.dimensions();
        let i = y as usize * w as usize + x as usize;
        (self.cdf[i + 1] - self.cdf[i]) / (self.total() * row_area(y, w, h))
    }
}

impl Material for Map {
    fn is_light(&self) -> bool {
        true
    }
    fn emitted(&self, u: f64, v: f64, _: Vec3) -> Color {
        let (x, y) = self.texel(u, v);
        let [r, g, b] = self.image.get_pixel(x, y).0.map(|c| f64::from(c.max(0.)));
        Color::new(r, g, b) * self.gain
    }
}

/// The environment is an emitter at infinity, never a finite shadow blocker.
pub(super) struct Environment<'a> {
    world: &'a dyn Hittable,
    map: Arc<Map>,
    lights: usize,
}

impl<'a> Environment<'a> {
    pub fn load(
        world: &'a dyn Hittable,
        path: &std::path::Path,
        rotation: f64,
        ev: f64,
    ) -> image::ImageResult<Self> {
        let decoded = image::open(path)?;
        let linear = matches!(
            decoded.color(),
            image::ColorType::Rgb32F | image::ColorType::Rgba32F
        );
        let mut img = decoded.into_rgb32f();
        for c in img.as_mut() {
            *c = if !c.is_finite() {
                0.
            } else if linear {
                c.max(0.)
            } else if *c <= 0.04045 {
                *c / 12.92
            } else {
                ((*c + 0.055) / 1.055).powf(2.4)
            };
        }
        let map = Arc::new(Map::new(
            img,
            rotation.to_radians(),
            ev.clamp(-64., 64.).exp2(),
        ));
        Ok(Self {
            world,
            map,
            lights: world.light_count(),
        })
    }
}
impl Hittable for Environment<'_> {
    fn hit(&self, ray: &Ray, min: f64, max: f64, rec: &mut HitRecord) -> bool {
        if self.world.hit(ray, min, max, rec) {
            return true;
        }
        if max != f64::INFINITY {
            return false;
        }
        let (u, v) = self.map.uv(ray.direction());
        *rec = HitRecord {
            u,
            v,
            t: max,
            mat: Some(self.map.clone()),
            ..Default::default()
        };
        true
    }
    fn light_count(&self) -> usize {
        self.lights + usize::from(self.map.total() > 0.)
    }
    fn sample_light(&self, p: Vec3, time: f64, index: usize) -> Vec3 {
        if index < self.lights {
            self.world.sample_light(p, time, index)
        } else if index < self.light_count() {
            self.map.sample()
        } else {
            Vec3::zero()
        }
    }
    fn light_pdf(&self, p: Vec3, time: f64, d: Vec3) -> f64 {
        (self.world.light_pdf(p, time, d) * self.lights as f64 + self.map.pdf(d))
            / self.light_count().max(1) as f64
    }
}

#[test]
fn hdr_preserves_highlights_and_solid_angle() {
    let mut img = Rgb32FImage::from_pixel(8, 4, image::Rgb([8.; 3]));
    let flat = Map::new(img.clone(), 1., 0.5);
    assert_eq!(flat.emitted(0., 0., Vec3::zero()), Color::new(4., 4., 4.));
    assert!((flat.pdf(flat.sample()) - 1. / (4. * PI)).abs() < 1e-12);
    img.fill(0.);
    img.put_pixel(3, 1, image::Rgb([100.; 3]));
    let spot = Map::new(img, 0.37, 1.);
    for _ in 0..100 {
        let d = spot.sample();
        assert!((spot.pdf(d) * row_area(1, 8, 4) - 1.).abs() < 1e-10);
    }
}

#[test]
fn constant_radiance_on_a_diffuse_surface() {
    use crate::tools::{material::Lambertian, quad::Quad, rtweekend::seed_scene};
    let albedo = Color::new(0.8, 0.5, 0.25);
    let plane = Quad::new(
        Vec3::new(-1., -1., 0.),
        Vec3::new(2., 0., 0.),
        Vec3::new(0., 2., 0.),
        Arc::new(Lambertian::new(albedo)),
    );
    let env = Environment {
        world: &plane,
        lights: 0,
        map: Arc::new(Map::new(
            Rgb32FImage::from_pixel(4, 2, image::Rgb([2.; 3])),
            0.,
            1.,
        )),
    };
    seed_scene(92);
    use crate::config::Integrator::*;
    for mode in [Path, Mixture, Mis] {
        let mut sum = Color::zero();
        for _ in 0..8192 {
            let r = Ray::new(Vec3::new(0., 0., 1.), Vec3::new(0., 0., -1.));
            sum += super::integrator::trace(r, 2, |_| Color::zero(), &env, mode, 0);
        }
        assert!(
            (sum / 8192. - albedo * 2.).length() < 0.04,
            "{mode:?}: {sum:?}"
        );
    }
}
