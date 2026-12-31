use super::rtweekend::random_double;
use super::vector3::{Vec3, cross, dot, unit_vector};
use std::f64::consts::{FRAC_1_PI, TAU};

/// Lift a uniform disk sample into the orthonormal frame of a unit normal.
pub fn cosine_direction(normal: Vec3) -> Vec3 {
    let axis = if normal.x().abs() > 0.9 {
        Vec3::new(0.0, 1.0, 0.0)
    } else {
        Vec3::new(1.0, 0.0, 0.0)
    };
    let u = unit_vector(cross(axis, normal));
    let v = cross(normal, u);
    let r2 = random_double();
    let (sin, cos) = (TAU * random_double()).sin_cos();
    r2.sqrt() * (cos * u + sin * v) + (1.0 - r2).sqrt() * normal
}

pub fn cosine_pdf(normal: Vec3, direction: Vec3) -> f64 {
    (dot(normal, direction) / direction.length()).max(0.0) * FRAC_1_PI
}
