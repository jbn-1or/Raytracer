use crate::config::{self, Integrator};
use crate::tools::color::Color;
use crate::tools::hittable::{HitRecord, Hittable};
use crate::tools::material::Bsdf;
use crate::tools::ray::Ray;
use crate::tools::rtweekend::{INFINITY, random_double};
use crate::tools::vector3::{Point3, Vec3};

const T_MIN: f64 = 0.001;

fn power_weight(sampled: f64, other: f64) -> f64 {
    1.0 / (1.0 + (other / sampled).powi(2))
}

fn light_direction(world: &dyn Hittable, count: usize, p: Point3, time: f64) -> Option<Vec3> {
    let index = (random_double() * count as f64) as usize;
    let d = world.sample_light(p, time, index);
    let length = d.length();
    (length > 0.0 && length.is_finite()).then(|| d / length)
}

fn direct(world: &dyn Hittable, count: usize, p: Point3, time: f64, bsdf: &Bsdf) -> Color {
    let Some(d) = light_direction(world, count, p, time) else {
        return Color::zero();
    };
    let (f, pdf) = bsdf.evaluate(d);
    if pdf <= 0.0 {
        return Color::zero();
    }
    let shadow = Ray::new_with_time(p, d, time);
    let mut hit = HitRecord::default();
    if !world.hit(&shadow, T_MIN, INFINITY, &mut hit) {
        return Color::zero();
    }
    let Some(light) = hit.mat.filter(|mat| mat.is_light()) else {
        return Color::zero();
    };
    let light_pdf = world.light_pdf(p, time, d);
    if light_pdf <= 0.0 || !light_pdf.is_finite() {
        return Color::zero();
    }
    f * light.emitted(hit.u, hit.v, hit.p) * (power_weight(light_pdf, pdf) / light_pdf)
}

pub(super) fn radiance(
    ray: Ray,
    depth: u32,
    sky: fn(&Ray) -> Color,
    world: &dyn Hittable,
) -> Color {
    let cfg = config::get();
    trace(ray, depth, sky, world, cfg.integrator, cfg.rr_depth)
}

pub(super) fn trace(
    mut ray: Ray,
    depth: u32,
    sky: fn(&Ray) -> Color,
    world: &dyn Hittable,
    mode: Integrator,
    rr_depth: u32,
) -> Color {
    let count = match mode {
        Integrator::Path => 0,
        _ => world.light_count(),
    };
    let mut result = Color::zero();
    let mut beta = Color::new(1.0, 1.0, 1.0);
    let mut previous_pdf = None;
    for bounce in 0..depth {
        let mut hit = HitRecord::default();
        if !world.hit(&ray, T_MIN, INFINITY, &mut hit) {
            result += beta * sky(&ray);
            break;
        }
        let Some(mat) = &hit.mat else { break };
        // Only emission on this edge competes with the previous NEE sample.
        let emitted = mat.emitted(hit.u, hit.v, hit.p);
        if emitted != Color::zero() {
            let weight = previous_pdf.map_or(1.0, |pdf| {
                power_weight(
                    pdf,
                    world.light_pdf(ray.origin(), ray.time(), ray.direction()),
                )
            });
            result += beta * emitted * weight;
        }
        if bounce + 1 == depth {
            break;
        }
        previous_pdf = None;
        if let Some(bsdf) = mat.bsdf(&ray, &hit) {
            let time = ray.time();
            let mixture = count > 0 && matches!(mode, Integrator::Mixture);
            let d = if mixture && random_double() >= 0.5 {
                let Some(d) = light_direction(world, count, hit.p, time) else {
                    break;
                };
                d
            } else {
                bsdf.sample()
            };
            let (f, mut pdf) = bsdf.evaluate(d);
            if mixture {
                pdf = 0.5 * (pdf + world.light_pdf(hit.p, time, d));
            } else if count > 0 {
                // NEE still contributes when a GGX reflection lands below the horizon.
                result += beta * direct(world, count, hit.p, time, &bsdf);
                previous_pdf = Some(pdf);
            }
            if pdf <= 0.0 || !pdf.is_finite() {
                break;
            }
            beta = beta * (f / pdf);
            ray = Ray::new_with_time(hit.p, d, time);
        } else {
            let mut next = Ray::zero();
            let mut attenuation = Color::zero();
            if !mat.scatter(&ray, &hit, &mut attenuation, &mut next) {
                break;
            }
            beta = beta * attenuation;
            ray = next;
        }
        if beta == Color::zero() {
            break;
        }
        if rr_depth > 0 && bounce + 1 >= rr_depth {
            let survival = beta.x().max(beta.y()).max(beta.z()).clamp(0.05, 0.95);
            if random_double() >= survival {
                break;
            }
            beta /= survival;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::hittable_list::HittableList;
    use crate::tools::material::{DiffuseLight, Lambertian, Material};
    use crate::tools::pbr::Pbr;
    use crate::tools::rtweekend::seed_scene;
    use crate::tools::sphere::Sphere;
    use std::sync::Arc;

    #[test]
    fn coated_paint_matches_sphere_light_quadrature() {
        let up = Vec3::new(0.0, 1.0, 0.0);
        let paint = Arc::new(Pbr::new(Color::new(0.7, 0.1, 0.1), 0.6, 0.5, 1.0));
        let mut world = HittableList::new();
        world.add(Box::new(Sphere::new_with_material(-up, 1.0, paint.clone())));
        world.add(Box::new(Sphere::new_with_material(
            2.0 * up,
            1.0,
            Arc::new(DiffuseLight::new(Color::new(1.0, 1.0, 1.0))),
        )));

        // At normal incidence, integrate over the light cone using dOmega = 2 pi dcos.
        let hit = HitRecord {
            normal: up,
            ..HitRecord::default()
        };
        let bsdf = paint.bsdf(&Ray::new(0.5 * up, -up), &hit).unwrap();
        let step = (1.0 - 0.75_f64.sqrt()) / 4096.0;
        let mut expected = 0.0;
        for i in 0..4096 {
            let c = 1.0 - (i as f64 + 0.5) * step;
            let l = Vec3::new((1.0 - c * c).sqrt(), c, 0.0);
            expected += bsdf.evaluate(l).0.x() * std::f64::consts::TAU * step;
        }
        for mode in [Integrator::Path, Integrator::Mixture, Integrator::Mis] {
            seed_scene(72);
            let mut sum = 0.0;
            for _ in 0..20_000 {
                let ray = Ray::new(0.5 * up, -up);
                sum += trace(ray, 2, |_| Color::zero(), &world, mode, 0).x();
            }
            let mean = sum / 20_000.0;
            assert!((mean - expected).abs() < 0.012, "{mean} vs {expected}");
        }
    }

    #[test]
    fn sphere_light_matches_projected_solid_angle() {
        let up = Vec3::new(0.0, 1.0, 0.0);
        let white = Color::new(1.0, 1.0, 1.0);
        let mut world = HittableList::new();
        world.add(Box::new(Sphere::new_with_material(
            -up,
            1.0,
            Arc::new(Lambertian::new(0.5 * white)),
        )));
        world.add(Box::new(Sphere::new_with_material(
            2.0 * up,
            1.0,
            Arc::new(DiffuseLight::new(2.0 * white)),
        )));
        assert_eq!(world.light_count(), 1);
        // On-axis sphere: albedo * Le * (radius / distance)^2 = 0.25.
        for (mode, rr) in [
            (Integrator::Path, 0),
            (Integrator::Mixture, 0),
            (Integrator::Mis, 0),
            (Integrator::Mis, 1),
        ] {
            seed_scene(17);
            let mut sum = 0.0;
            for _ in 0..20_000 {
                let ray = Ray::new(0.5 * up, -up);
                sum += trace(ray, 2, |_| Color::zero(), &world, mode, rr).x();
            }
            let mean = sum / 20_000.0;
            assert!((mean - 0.25).abs() < 0.015, "mean: {mean}");
        }
    }
}
