#![allow(dead_code)]

use std::sync::Arc;

use crate::tools::bvh::BvhNode;
use crate::tools::camera::Camera;
use crate::tools::color::Color;
use crate::tools::hittable_list::HittableList;
use crate::tools::material::{DiffuseLight, Lambertian};
use crate::tools::obj_loader::load_obj_transformed;
use crate::tools::pbr::Pbr;
use crate::tools::quad::Quad;
use crate::tools::ray::Ray;
use crate::tools::sphere::Sphere;
use crate::tools::vector3::{Point3, Vec3, unit_vector};

/// 图像宽度
const IMAGE_WIDTH: u32 = 800;

/// 每像素采样数
const SAMPLES: u32 = 100;

/// 最大反弹次数
const MAX_DEPTH: u32 = 10;

/// 视野角度
const VFOV: f64 = 30.0;

/// 渐变背景（白到蓝）
fn gradient_sky(r: &Ray) -> Color {
    let unit = unit_vector(r.direction());
    let a = 0.5 * (unit.y() + 1.0);
    Color::new(1.0, 1.0, 1.0) * (1.0 - a) + Color::new(0.5, 0.7, 1.0) * a
}

// ======================== 场景构建 ========================

pub fn render() {
    // ============ 材质 ============

    // 蓝色金属车漆与透明罩光层
    let paint = Arc::new(Pbr::new(Color::new(0.04, 0.04, 0.4), 0.65, 0.32, 1.0));

    // 地面材质
    let ground_mat = Arc::new(Lambertian::new(Color::new(0.5, 0.5, 0.55)));

    // 顶部矩形面光源
    let light_mat = Arc::new(DiffuseLight::new(Color::new(3.0, 3.0, 3.0)));

    // ============ 世界 ============
    let mut world = HittableList::new();

    // 大地面
    world.add(Box::new(Sphere::new_with_material(
        Point3::new(0.0, -1000.5, 0.0),
        1000.0,
        ground_mat,
    )));

    // 顶部面光源
    world.add(Box::new(Quad::new(
        Point3::new(-3.0, 6.0, -4.0),
        Vec3::new(6.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 4.0),
        light_mat,
    )));

    // 加载跑车模型并用 BVH 加速
    // 原始尺寸：X[-3.81, 3.81], Y[-0.93, 2.67], Z[-6.96, 6.94], 中心(0.02, 0.45, -1.03)
    // 缩放 0.35 → 约 5 单位长，Y 方向约 0.8 单位高
    // 绕 Y 旋转 15 度展示侧面，下移使车轮着地
    println!("Loading car model...");
    let car_triangles = load_obj_transformed(
        "assets/sportcar.obj",
        paint,
        0.15,
        Vec3::new(0.0, -0.45 * 0.35, -2.0),
        -35.0,
    );
    println!("Loaded {} triangles, building BVH...", car_triangles.len());

    let car_bvh = BvhNode::from_triangles(car_triangles);
    world.add(Box::new(car_bvh));
    println!("BVH built.");

    // ============ 相机 ============
    let mut cam: Camera = Camera::new();
    cam.aspect_ratio = 16.0 / 9.0;
    cam.image_width = IMAGE_WIDTH;
    cam.samples_per_pixel = SAMPLES;
    cam.max_depth = MAX_DEPTH;

    cam.vfov = VFOV;

    // 从前方略高处看向车身
    cam.lookfrom = Point3::new(3.0, 1.5, 5.0);
    cam.lookat = Point3::new(0.0, -0.2, -2.0);
    cam.vup = Vec3::new(0.0, 1.0, 0.0);

    cam.defocus_angle = 0.0;

    super::renderer::render(cam, &world, gradient_sky, "output/work/sportcar.png");
}
