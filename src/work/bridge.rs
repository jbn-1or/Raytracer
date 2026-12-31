#![allow(dead_code)]

use std::sync::Arc;

use crate::tools::bvh::BvhNode;
use crate::tools::camera::Camera;
use crate::tools::color::Color;
use crate::tools::hittable_list::HittableList;
use crate::tools::material::{DiffuseLight, Metal};
use crate::tools::obj_loader::load_obj_transformed;
use crate::tools::quad::Quad;
use crate::tools::ray::Ray;
use crate::tools::sphere::Sphere;
use crate::tools::vector3::{Point3, Vec3, unit_vector};

// ======================== 可调参数 ========================

/// 模型缩放因子（1.0 = 原始大小）
const SCALE: f64 = 0.5;

/// 绕 Y 轴旋转角度（度数，0 = 正面朝向 -Z 方向）
const ROTATE_Y_DEG: f64 = 0.0;

/// 模型平移向量（调整桥在场景中的位置）
const TRANSLATE: (f64, f64, f64) = (0.0, 0.0, 0.0);

// ======================== 渲染函数 ========================

/// 生成渐变天空背景色（深色调）
fn sky_background(r: &Ray) -> Color {
    let unit_direction = unit_vector(r.direction());
    let a = 0.5 * (unit_direction.y() + 1.0);
    (1.0 - a) * Color::new(0.1, 0.1, 0.1) + a * Color::new(0.0, 0.0, 0.0)
}

pub fn render() {
    // 加载桥模型
    let bridge_triangles = load_obj_transformed(
        "assets/bridge/source/Bridge-Section01.obj",
        Arc::new(Metal::new_with_fuzz(Color::new(0.75, 0.75, 0.78), 0.1)),
        SCALE,
        Vec3::new(TRANSLATE.0, TRANSLATE.1, TRANSLATE.2),
        ROTATE_Y_DEG,
    );

    // 构建世界
    let mut world = HittableList::new();

    // 添加桥梁三角形
    world.add(Box::new(BvhNode::from_triangles(bridge_triangles)));

    // 太阳：右上方橘黄色发光球体
    let sun = Arc::new(DiffuseLight::new(Color::new(10.0, 2.0, 0.5)));
    world.add(Box::new(Sphere::new_with_material(
        Point3::new(-4.5, 3.5, 1.0),
        0.25,
        sun,
    )));

    // 水面：桥下方的大型反射平面
    let water_mat = Arc::new(Metal::new_with_fuzz(Color::new(0.08, 0.18, 0.30), 0.05));
    world.add(Box::new(Quad::new(
        Point3::new(-10.0, -0.5, -5.0),
        Vec3::new(20.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 10.0),
        water_mat,
    )));

    // BVH 加速
    let bvh_node = BvhNode::from_list(world);
    let mut world = HittableList::new();
    world.add(Box::new(bvh_node));

    // 相机
    let mut cam: Camera = Camera::new();
    cam.aspect_ratio = 16.0 / 9.0;
    cam.image_width = 1200;
    cam.samples_per_pixel = 100;
    cam.max_depth = 50;

    cam.vfov = 40.0;
    cam.lookfrom = Point3::new(0.0, 3.0, -8.0);
    cam.lookat = Point3::new(0.0, 1.5, 0.0);
    cam.vup = Vec3::new(0.0, 1.0, 0.0);

    cam.defocus_angle = 0.0;
    cam.focus_dist = 10.0;

    super::renderer::render(cam, &world, sky_background, "output/work/bridge.png");
}
