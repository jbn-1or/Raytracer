#![allow(dead_code)]

use std::sync::Arc;

use crate::tools::color::Color;
use crate::tools::hittable::HitRecord;
use crate::tools::pbr::Pbr;
use crate::tools::perlin::Perlin;
use crate::tools::ray::Ray;
use crate::tools::rtweekend::random_double;
use crate::tools::sampling::{cosine_direction, cosine_pdf};
use crate::tools::texture::{SolidColor, Texture};
use crate::tools::vector3::{Point3, Vec3, dot, random_unit_vector, reflect, refract, unit_vector};

pub enum Bsdf {
    Lambertian {
        normal: Vec3,
        albedo: Color,
    },
    Isotropic {
        albedo: Color,
    },
    Pbr {
        material: Pbr,
        normal: Vec3,
        view: Vec3,
    },
}

impl Bsdf {
    pub fn sample(&self) -> Vec3 {
        match *self {
            Self::Lambertian { normal, .. } => cosine_direction(normal),
            Self::Isotropic { .. } => random_unit_vector(),
            Self::Pbr {
                material,
                normal,
                view,
            } => material.sample(normal, view),
        }
    }

    /// Projected BSDF (or volume phase function) and solid-angle PDF.
    pub fn evaluate(&self, direction: Vec3) -> (Color, f64) {
        let (albedo, pdf) = match *self {
            Self::Lambertian { normal, albedo } => (albedo, cosine_pdf(normal, direction)),
            Self::Isotropic { albedo } => (albedo, 0.25 * std::f64::consts::FRAC_1_PI),
            Self::Pbr {
                material,
                normal,
                view,
            } => return material.evaluate(normal, view, direction),
        };
        (albedo * pdf, pdf)
    }
}

/// 材质 trait，定义光线与表面交互时的散射行为
pub trait Material: Send + Sync {
    fn is_light(&self) -> bool {
        false
    }

    fn bsdf(&self, _r_in: &Ray, _rec: &HitRecord) -> Option<Bsdf> {
        None
    }

    /// 产生散射光线（或说明它吸收了入射光线），若散射，说明光线应该衰减多少
    /// # 返回值：true 表示光线被散射，false 表示光线被吸收
    fn scatter(
        &self,
        r_in: &Ray,
        rec: &HitRecord,
        attenuation: &mut Color,
        scattered: &mut Ray,
    ) -> bool {
        let Some(bsdf) = self.bsdf(r_in, rec) else {
            return false;
        };
        let d = bsdf.sample();
        let (f, pdf) = bsdf.evaluate(d);
        if pdf <= 0.0 || !pdf.is_finite() {
            return false;
        }
        *scattered = Ray::new_with_time(rec.p, d, r_in.time());
        *attenuation = f / pdf;
        true
    }

    /// 返回材质发射（自发光）的颜色
    /// 非发光材质默认返回黑色
    fn emitted(&self, _u: f64, _v: f64, _p: Point3) -> Color {
        Color::new(0.0, 0.0, 0.0)
    }
}

/// 朗伯（漫反射）材质（泛型版本，纹理类型静态分发）
pub struct Lambertian<T: Texture = SolidColor> {
    /// 材质的纹理
    tex: Arc<T>,
}

impl Lambertian<SolidColor> {
    /// 从颜色创建朗伯材质（内部包装为 SolidColor 纹理）
    pub fn new(albedo: Color) -> Self {
        Self {
            tex: Arc::new(SolidColor::from_color(albedo)),
        }
    }
}

impl<T: Texture> Lambertian<T> {
    /// 从纹理创建朗伯材质
    pub fn new_with_texture(texture: Arc<T>) -> Self {
        Self { tex: texture }
    }
}

impl<T: Texture> Material for Lambertian<T> {
    fn bsdf(&self, _r_in: &Ray, rec: &HitRecord) -> Option<Bsdf> {
        Some(Bsdf::Lambertian {
            normal: rec.normal,
            albedo: self.tex.value(rec.u, rec.v, rec.p),
        })
    }
}

/// 镜面反射材质（金属）
pub struct Metal {
    /// 材质的反照率（颜色）
    albedo: Color,
    /// 表面粗糙度（0=完美镜面，1=极度粗糙），使反射方向加入随机扰动
    fuzz: f64,
}

impl Metal {
    /// 创建金属材质
    pub fn new(albedo: Color) -> Self {
        Self { albedo, fuzz: 0.0 }
    }

    /// 创建带粗糙度的金属材质，`fuzz` 超出 [0,1] 时自动钳位到 1
    pub fn new_with_fuzz(albedo: Color, fu: f64) -> Self {
        let mut fuz = fu;
        if fuz > 1.0 {
            fuz = 1.0
        }
        Self { albedo, fuzz: fuz }
    }
}

impl Material for Metal {
    /// 计算金属材质的散射光线和衰减
    /// 光线沿法线反射
    /// # 返回值：光线是否被反射
    fn scatter(
        &self,
        r_in: &Ray,
        rec: &HitRecord,
        attenuation: &mut Color,
        scattered: &mut Ray,
    ) -> bool {
        let mut reflected = reflect(r_in.direction(), rec.normal);
        reflected = unit_vector(reflected) + (self.fuzz * random_unit_vector());
        *scattered = Ray::new_with_time(rec.p, reflected, r_in.time());
        *attenuation = self.albedo;
        dot(scattered.direction(), rec.normal) > 0.0
    }
}

/// 波纹水面：用 Perlin 噪声扰动反射与折射共用的法线。
pub struct Water {
    transmission: Color,
    /// 波纹空间频率（值越大，波纹越密集）
    wave_scale: f64,
    /// 波纹强度
    wave_strength: f64,
    /// Perlin 噪声实例，用于生成空间连续的扰动
    noise: Perlin,
}

impl Water {
    pub fn new(transmission: Color, wave_scale: f64, wave_strength: f64) -> Self {
        Self {
            transmission,
            wave_scale,
            wave_strength,
            noise: Perlin::new(),
        }
    }
}

impl Material for Water {
    fn scatter(
        &self,
        r_in: &Ray,
        rec: &HitRecord,
        attenuation: &mut Color,
        scattered: &mut Ray,
    ) -> bool {
        // 在击中点 p 的 XZ 平面采样 Perlin 噪声，构造空间连续的扰动
        // 采样点偏移确保两个方向获得不同的噪声值
        let nx = self.noise.noise(&(self.wave_scale * rec.p));
        let nz = self
            .noise
            .noise(&(self.wave_scale * (rec.p + Vec3::new(7.31, 3.17, 0.0))));
        let perturbation = Vec3::new(nx, 0.0, nz) * self.wave_strength;

        let slope = if rec.front_face {
            perturbation
        } else {
            -perturbation
        };
        let normal = unit_vector(rec.normal + slope);
        let incident = unit_vector(r_in.direction());
        let eta = if rec.front_face { 1.0 / 1.333 } else { 1.333 };
        let (d, weight) = interface(incident, rec.normal, normal, eta, self.transmission);
        *scattered = Ray::new_with_time(rec.p, d, r_in.time());
        *attenuation = weight;
        true
    }
}

/// 自发光材质（泛型版本，纹理类型静态分发）
pub struct DiffuseLight<T: Texture = SolidColor> {
    /// 材质的发光纹理
    tex: Arc<T>,
}

impl DiffuseLight<SolidColor> {
    /// 从颜色创建自发光材质（内部包装为 SolidColor 纹理）
    pub fn new(emit: Color) -> Self {
        Self {
            tex: Arc::new(SolidColor::from_color(emit)),
        }
    }
}

impl<T: Texture> DiffuseLight<T> {
    /// 从纹理创建自发光材质
    pub fn new_with_texture(texture: Arc<T>) -> Self {
        Self { tex: texture }
    }
}

impl<T: Texture> Material for DiffuseLight<T> {
    fn is_light(&self) -> bool {
        true
    }

    fn emitted(&self, u: f64, v: f64, p: Point3) -> Color {
        self.tex.value(u, v, p)
    }
}

/// 电介质材质（如玻璃、水），同时支持折射和菲涅尔反射
pub struct Dielecric {
    /// 材质的折射率（相对于真空），常见值：玻璃≈1.5，水≈1.33
    refraction_index: f64,
}

impl Dielecric {
    /// 创建电介质材质
    pub fn new(refraction_index: f64) -> Self {
        Self { refraction_index }
    }
}

/// Unpolarized Fresnel reflectance, eta = incident IOR / transmitted IOR.
fn reflectance(cos_i: f64, eta: f64) -> f64 {
    if eta == 1.0 {
        return 0.0;
    }
    let sin2_t = eta * eta * (1.0 - cos_i * cos_i);
    if sin2_t >= 1.0 {
        return 1.0;
    }
    let cos_t = (1.0 - sin2_t).sqrt();
    let rs = (eta * cos_i - cos_t) / (eta * cos_i + cos_t);
    let rp = (cos_i - eta * cos_t) / (cos_i + eta * cos_t);
    0.5 * (rs * rs + rp * rp)
}

/// 各向同性材质，主要用于恒定密度体（Volume）模拟（泛型版本，纹理类型静态分发）
pub struct Isotropic<T: Texture = SolidColor> {
    tex: Arc<T>,
}

impl Isotropic<SolidColor> {
    /// 从颜色创建各向同性材质
    pub fn new(albedo: Color) -> Self {
        Self {
            tex: Arc::new(SolidColor::from_color(albedo)),
        }
    }
}

impl<T: Texture> Isotropic<T> {
    /// 从纹理创建各向同性材质
    pub fn new_with_texture(texture: Arc<T>) -> Self {
        Self { tex: texture }
    }
}

impl<T: Texture> Material for Isotropic<T> {
    fn bsdf(&self, _r_in: &Ray, rec: &HitRecord) -> Option<Bsdf> {
        Some(Bsdf::Isotropic {
            albedo: self.tex.value(rec.u, rec.v, rec.p),
        })
    }
}

fn interface(
    incident: Vec3,
    geometric: Vec3,
    normal: Vec3,
    eta: f64,
    tint: Color,
) -> (Vec3, Color) {
    // Reject slopes that would reflect or transmit into the wrong medium.
    let n = if dot(incident, normal) < 0.0
        && dot(reflect(incident, normal), geometric) > 0.0
        && (eta <= 1.0 || dot(refract(incident, normal, eta), geometric) < 0.0)
    {
        normal
    } else {
        geometric
    };
    let cos_i = dot(-incident, n).clamp(0.0, 1.0);
    if random_double() < reflectance(cos_i, eta) {
        (reflect(incident, n), Color::new(1.0, 1.0, 1.0))
    } else {
        // Fresnel cancels the branch PDF; radiance scales across the interface.
        (refract(incident, n, eta), tint * (eta * eta))
    }
}

impl Material for Dielecric {
    /// 电介质材质的散射：根据入射角度和折射率决定反射或折射，模拟全内反射与菲涅尔效应
    /// # 返回值：始终返回 true（光线总是被散射，不会吸收）
    fn scatter(
        &self,
        r_in: &Ray,
        rec: &HitRecord,
        attenuation: &mut Color,
        scattered: &mut Ray,
    ) -> bool {
        let ri = if rec.front_face {
            1.0 / self.refraction_index
        } else {
            self.refraction_index
        };

        let (direction, weight) = interface(
            unit_vector(r_in.direction()),
            rec.normal,
            rec.normal,
            ri,
            Color::new(1.0, 1.0, 1.0),
        );
        *attenuation = weight;
        *scattered = Ray::new_with_time(rec.p, direction, r_in.time());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::rtweekend::seed_scene;

    #[test]
    fn dielectric_fresnel_and_total_internal_reflection() {
        assert!((reflectance(1.0, 1.0 / 1.5) - 0.04).abs() < 1e-12);
        assert!((reflectance(0.5, 1.0 / 1.5) - 0.089187).abs() < 1e-6);
        assert_eq!(reflectance(0.5, 1.5), 1.0);
        let n = Vec3::new(0.0, 1.0, 0.0);
        let incident = Vec3::new(0.8, -0.6, 0.0);
        let (d, weight) = interface(incident, n, n, 1.5, Color::zero());
        assert_eq!(d, reflect(incident, n));
        assert_eq!(weight, Color::new(1.0, 1.0, 1.0));
    }

    #[test]
    fn water_refracts_and_tints_only_transmission() {
        seed_scene(123);
        let tint = Color::new(0.7, 0.9, 1.0);
        let water = Water::new(tint, 10.0, 0.0);
        let ray = Ray::new_with_time(Point3::zero(), Vec3::new(0.6, -0.8, 0.0), 0.3);
        let hit = HitRecord {
            normal: Vec3::new(0.0, 1.0, 0.0),
            front_face: true,
            ..HitRecord::default()
        };
        let mut reflected = 0;
        for _ in 0..1024 {
            let mut d = Ray::zero();
            let mut weight = Color::zero();
            assert!(water.scatter(&ray, &hit, &mut weight, &mut d));
            assert_eq!(d.time(), ray.time());
            if d.direction().y() > 0.0 {
                reflected += 1;
                assert_eq!(weight, Color::new(1.0, 1.0, 1.0));
            } else {
                assert!((d.direction().x() - 0.6 / 1.333).abs() < 1e-12);
                assert!((weight - tint / 1.333_f64.powi(2)).length() < 1e-12);
            }
        }
        assert!((1..60).contains(&reflected));
    }
}
