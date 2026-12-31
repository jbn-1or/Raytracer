#![allow(dead_code)]

use std::sync::Arc;

use crate::tools::aabb::Aabb;
use crate::tools::hittable::{HitRecord, Hittable};
use crate::tools::material::Material;
use crate::tools::ray::Ray;
use crate::tools::rtweekend::random_double;
use crate::tools::vector3::{Point3, Vec3, cross, dot, random_unit_vector, unit_vector};
use std::f64::consts::PI;

pub struct Sphere {
    /// 球心坐标
    center: Ray,
    /// 球体半径
    radius: f64,
    /// 球体材质
    pub mat: Option<Arc<dyn Material>>,
    /// 包围盒
    bbox: Aabb,
}

impl Sphere {
    // Rationalized 1 - cos(theta_max) avoids cancellation for distant lights.
    fn cone_height(&self, distance_sq: f64) -> f64 {
        let sin_sq = self.radius * self.radius / distance_sq;
        sin_sq / (1.0 + (1.0 - sin_sq).sqrt())
    }

    /// 创建一个球体，若半径为负数则自动钳位为 0
    pub fn new(static_center: Point3, radius: f64) -> Self {
        let mut r = radius;
        if radius < 0.0 {
            r = 0.0;
        }
        let rvec = Vec3::new(r, r, r);
        Self {
            center: Ray::new(static_center, Vec3::new(0.0, 0.0, 0.0)),
            radius: r,
            mat: None,
            bbox: Aabb::new_with_points(static_center - rvec, static_center + rvec),
        }
    }

    /// 创建一个带有材质的球体（dyn 版本，兼容旧代码）
    pub fn new_with_material(static_center: Point3, radius: f64, mat: Arc<dyn Material>) -> Self {
        let mut r = radius;
        if radius < 0.0 {
            r = 0.0;
        }
        let rvec = Vec3::new(r, r, r);
        Self {
            center: Ray::new(static_center, Vec3::new(0.0, 0.0, 0.0)),
            radius: r,
            mat: Some(mat),
            bbox: Aabb::new_with_points(static_center - rvec, static_center + rvec),
        }
    }

    /// 创建一个带有材质的球体（泛型版本，接受具体材质类型）
    pub fn new_with_material_static<M: Material + 'static>(
        static_center: Point3,
        radius: f64,
        mat: Arc<M>,
    ) -> Self {
        Self::new_with_material(static_center, radius, mat as Arc<dyn Material>)
    }

    /// 创建带运动模糊的球体（dyn 版本）
    pub fn new_move_with_material(
        center1: Point3,
        center2: Point3,
        radius: f64,
        mat: Arc<dyn Material>,
    ) -> Self {
        let mut r = radius;
        if radius < 0.0 {
            r = 0.0;
        }
        let rvec = Vec3::new(r, r, r);
        let box1 = Aabb::new_with_points(center1 - rvec, center1 + rvec);
        let box2 = Aabb::new_with_points(center2 - rvec, center2 + rvec);
        Self {
            center: Ray::new(center1, center2 - center1),
            radius: r,
            mat: Some(mat),
            bbox: Aabb::new_with_boxes(&box1, &box2),
        }
    }

    /// p: 单位球（中心在原点、半径为 1）上的一个点
    /// 返回 (u, v)，均落在 [0, 1]
    pub fn get_sphere_uv(p: &Point3, u: &mut f64, v: &mut f64) {
        let theta = (-p.y()).acos();
        let phi = (-p.z()).atan2(p.x()) + PI;

        *u = phi / (2.0 * PI);
        *v = theta / PI;
    }
}

impl Hittable for Sphere {
    fn light_count(&self) -> usize {
        usize::from(self.radius > 0.0 && self.mat.as_ref().is_some_and(|m| m.is_light()))
    }

    fn sample_light(&self, origin: Point3, time: f64, index: usize) -> Vec3 {
        if index >= self.light_count() {
            return Vec3::zero();
        }
        let axis = self.center.at(time) - origin;
        let distance_sq = axis.length_squared();
        if distance_sq < self.radius * self.radius {
            return random_unit_vector();
        }

        let w = axis / distance_sq.sqrt();
        let helper = if w.x().abs() > 0.9 {
            Vec3::new(0.0, 1.0, 0.0)
        } else {
            Vec3::new(1.0, 0.0, 0.0)
        };
        let u = unit_vector(cross(w, helper));
        let v = cross(w, u);
        let h = random_double() * self.cone_height(distance_sq);
        let (sin, cos) = (2.0 * PI * random_double()).sin_cos();
        w * (1.0 - h) + (u * cos + v * sin) * (h * (2.0 - h)).sqrt()
    }

    fn light_pdf(&self, origin: Point3, time: f64, direction: Vec3) -> f64 {
        let len_sq = direction.length_squared();
        if self.light_count() == 0 || len_sq == 0.0 || !len_sq.is_finite() {
            return 0.0;
        }
        let axis = self.center.at(time) - origin;
        let distance_sq = axis.length_squared();
        let radius_sq = self.radius * self.radius;
        if distance_sq < radius_sq {
            return 1.0 / (4.0 * PI);
        }
        if dot(axis, direction) <= 0.0
            || cross(axis, direction).length_squared() > radius_sq * len_sq
        {
            return 0.0;
        }
        1.0 / (2.0 * PI * self.cone_height(distance_sq))
    }

    /// 检测光线是否与球体相交，若相交则更新 HitRecord
    fn hit(&self, r: &Ray, ray_tmin: f64, ray_tmax: f64, rec: &mut HitRecord) -> bool {
        let current_center: Point3 = self.center.at(r.time());
        let oc = current_center - r.origin();
        let a = r.direction().length_squared();
        let half_b = dot(r.direction(), oc);
        let c = oc.length_squared() - self.radius * self.radius;

        let discriminant = half_b * half_b - a * c;

        if discriminant < 0.0 {
            return false;
        }

        let sqrtd = discriminant.sqrt();

        let mut root = (half_b - sqrtd) / a;
        if root <= ray_tmin || root >= ray_tmax {
            root = (half_b + sqrtd) / a;
            if root <= ray_tmin || root >= ray_tmax {
                return false;
            }
        }

        rec.t = root;
        rec.p = r.at(rec.t);
        let outward_normal = (rec.p - current_center) / self.radius;
        rec.set_face_normal(r, outward_normal);
        Sphere::get_sphere_uv(&outward_normal, &mut rec.u, &mut rec.v);
        rec.mat = self.mat.clone();

        true
    }

    fn bounding_box(&self) -> Aabb {
        self.bbox
    }
}
