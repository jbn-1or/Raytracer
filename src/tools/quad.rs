#![allow(dead_code)]

use std::sync::Arc;

use crate::tools::aabb::Aabb;
use crate::tools::hittable::{HitRecord, Hittable};
use crate::tools::hittable_list::HittableList;
use crate::tools::material::Material;
use crate::tools::ray::Ray;
use crate::tools::rtweekend::random_double;
use crate::tools::vector3::{Point3, Vec3, cross, dot, unit_vector};

/// 四边形（平行四边形）图元，由起始角点 Q 和两条边向量 u、v 定义
#[allow(non_snake_case)]
pub struct Quad {
    /// 起始角点
    Q: Point3,
    /// 第一条边向量
    u: Vec3,
    /// 第二条边向量
    v: Vec3,
    /// 缓存向量 w = n / dot(n, n)，用于快速计算平面坐标 (α, β)
    w: Vec3,
    /// 材质
    mat: Option<Arc<dyn Material>>,
    /// 包围盒
    bbox: Aabb,
    /// 平面单位法向量
    normal: Vec3,
    area: f64,
    /// 平面方程常数 D（满足 n·p = D）
    d: f64,
}

impl Quad {
    /// 创建一个新的四边形（接受泛型材质类型，内部转为 dyn）
    #[allow(non_snake_case)]
    pub fn new<M: Material + 'static>(Q: Point3, u: Vec3, v: Vec3, mat: Arc<M>) -> Self {
        let n = cross(u, v);
        let normal = unit_vector(n);
        let d = dot(normal, Q);
        let w = n / dot(n, n);

        let mut quad = Self {
            Q,
            u,
            v,
            w,
            mat: Some(mat as Arc<dyn Material>),
            bbox: Aabb::default(),
            normal,
            area: n.length(),
            d,
        };
        quad.set_bounding_box();
        quad
    }

    /// 计算并设置四边形的包围盒（四个顶点的 AABB 的合并）
    fn set_bounding_box(&mut self) {
        let bbox_diagonal1 = Aabb::new_with_points(self.Q, self.Q + self.u + self.v);
        let bbox_diagonal2 = Aabb::new_with_points(self.Q + self.u, self.Q + self.v);
        self.bbox = Aabb::new_with_boxes(&bbox_diagonal1, &bbox_diagonal2);
    }

    /// 判断平面坐标 (a, b) 是否位于四边形内部，若是则设置 `rec` 的 UV 坐标
    fn is_interior(a: f64, b: f64, rec: &mut HitRecord) -> bool {
        if !(0.0..=1.0).contains(&a) || !(0.0..=1.0).contains(&b) {
            return false;
        }

        rec.u = a;
        rec.v = b;
        true
    }
}

impl Hittable for Quad {
    fn light_count(&self) -> usize {
        usize::from(self.area > 0.0 && self.mat.as_ref().is_some_and(|m| m.is_light()))
    }

    fn sample_light(&self, origin: Point3, _time: f64, index: usize) -> Vec3 {
        if index >= self.light_count() {
            return Vec3::zero();
        }
        self.Q - origin + self.u * random_double() + self.v * random_double()
    }

    fn light_pdf(&self, origin: Point3, time: f64, direction: Vec3) -> f64 {
        let len = direction.length();
        if self.light_count() == 0 || len == 0.0 || !len.is_finite() {
            return 0.0;
        }
        let ray = Ray::new_with_time(origin, direction / len, time);
        let mut rec = HitRecord::default();
        if !self.hit(&ray, 0.0, f64::INFINITY, &mut rec) {
            return 0.0;
        }
        rec.t * rec.t / (self.area * dot(self.normal, ray.direction()).abs())
    }

    /// 检测光线是否与四边形相交
    fn hit(&self, r: &Ray, ray_tmin: f64, ray_tmax: f64, rec: &mut HitRecord) -> bool {
        let denom = dot(self.normal, r.direction());

        // 若光线与平面平行，则无交点
        if denom.abs() < 1e-8 {
            return false;
        }

        // 计算光线与平面的交点参数 t
        let t = (self.d - dot(self.normal, r.origin())) / denom;

        // 检查 t 是否在有效范围内
        if t <= ray_tmin || t >= ray_tmax {
            return false;
        }

        // 计算交点
        let intersection = r.at(t);

        // 将交点转换到平面坐标系，计算平面坐标 (α, β)
        let planar_hitpt_vector = intersection - self.Q;
        let alpha = dot(self.w, cross(planar_hitpt_vector, self.v));
        let beta = dot(self.w, cross(self.u, planar_hitpt_vector));

        // 判断交点是否在四边形内部
        if !Self::is_interior(alpha, beta, rec) {
            return false;
        }

        // 填充相交记录
        rec.t = t;
        rec.p = intersection;
        rec.mat = self.mat.clone();
        rec.set_face_normal(r, self.normal);

        true
    }

    /// 返回四边形的包围盒
    fn bounding_box(&self) -> Aabb {
        self.bbox
    }
}

/// 创建一个 3D 盒子（六个面），通过两个对角顶点 a 和 b 定义
#[allow(non_snake_case)]
pub fn create_box<M: Material + 'static>(a: Point3, b: Point3, mat: Arc<M>) -> HittableList {
    let mut sides = HittableList::new();

    let min = Point3::new(
        f64::min(a.x(), b.x()),
        f64::min(a.y(), b.y()),
        f64::min(a.z(), b.z()),
    );
    let max = Point3::new(
        f64::max(a.x(), b.x()),
        f64::max(a.y(), b.y()),
        f64::max(a.z(), b.z()),
    );

    let dx = Vec3::new(max.x() - min.x(), 0.0, 0.0);
    let dy = Vec3::new(0.0, max.y() - min.y(), 0.0);
    let dz = Vec3::new(0.0, 0.0, max.z() - min.z());

    sides.add(Box::new(Quad::new(
        Point3::new(min.x(), min.y(), max.z()),
        dx,
        dy,
        mat.clone(),
    ))); // front
    sides.add(Box::new(Quad::new(
        Point3::new(max.x(), min.y(), max.z()),
        -dz,
        dy,
        mat.clone(),
    ))); // right
    sides.add(Box::new(Quad::new(
        Point3::new(max.x(), min.y(), min.z()),
        -dx,
        dy,
        mat.clone(),
    ))); // back
    sides.add(Box::new(Quad::new(
        Point3::new(min.x(), min.y(), min.z()),
        dz,
        dy,
        mat.clone(),
    ))); // left
    sides.add(Box::new(Quad::new(
        Point3::new(min.x(), max.y(), max.z()),
        dx,
        -dz,
        mat.clone(),
    ))); // top
    sides.add(Box::new(Quad::new(
        Point3::new(min.x(), min.y(), min.z()),
        dx,
        dz,
        mat,
    ))); // bottom

    sides
}
