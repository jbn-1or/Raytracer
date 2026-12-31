#![allow(dead_code)]

use std::sync::Arc;

use crate::tools::camera::Camera;
use crate::tools::color::Color;
use crate::tools::hittable_list::HittableList;
use crate::tools::material::{DiffuseLight, Water};
use crate::tools::quad::Quad;
use crate::tools::ray::Ray;
use crate::tools::sphere::Sphere;
use crate::tools::texture::ImageTexture;
use crate::tools::vector3::{Point3, Vec3};

/// 图像宽度（16:9）
const IMAGE_WIDTH: u32 = 1600;

/// 每像素采样数
const SAMPLES: u32 = 200;

/// 最大反弹次数
const MAX_DEPTH: u32 = 20;

/// 视野角度
const VFOV: f64 = 30.0;

/// 纯黑背景
fn black_sky(_r: &Ray) -> Color {
    Color::new(0.0, 0.0, 0.0)
}

// ======================== 场景构建 ========================

pub fn render() {
    // ============ 材质 ============

    // 照片发光平面（NASA 全球夜光图）
    let night_tex = Arc::new(ImageTexture::new("images/earth_night.jpg"));
    let light_mat = Arc::new(DiffuseLight::new_with_texture(night_tex));
    let water_surface = Arc::new(Water::new(
        Color::new(0.78, 0.92, 0.98),
        10.0, // 波纹空间频率
        0.2,  // 波纹强度
    ));
    let light = Arc::new(DiffuseLight::new(Color::new(1.0, 2.0, 2.0)));

    // ============ 世界 ============
    let mut world = HittableList::new();

    // ---- 发光照片平面（正面朝向相机） ----
    world.add(Box::new(Quad::new(
        Point3::new(-1.9, -1.8, 0.0),
        Vec3::new(4.0, 0.0, 0.0),
        Vec3::new(0.0, 2.0, 0.0),
        light_mat,
    )));

    // 波纹水面，法线朝上
    world.add(Box::new(Quad::new(
        Point3::new(-10.0, -1.0, -10.0),
        Vec3::new(0.0, 0.0, 20.0),
        Vec3::new(20.0, 0.0, 0.0),
        water_surface,
    )));

    // 球光源
    world.add(Box::new(Sphere::new_with_material(
        Point3::new(-2.0, 2.0, 2.0),
        1.0,
        light,
    )));

    // ============ 相机 ============
    let mut cam: Camera = Camera::new();
    cam.aspect_ratio = 16.0 / 9.0;
    cam.image_width = IMAGE_WIDTH;
    cam.samples_per_pixel = SAMPLES;
    cam.max_depth = MAX_DEPTH;

    cam.vfov = VFOV;

    // 相机正对照片平面中心
    cam.lookfrom = Point3::new(0.0, -0.99, 4.0);
    cam.lookat = Point3::new(0.0, -0.99, 0.0);
    cam.vup = Vec3::new(0.0, 1.0, 0.0);

    cam.defocus_angle = 0.0;

    super::renderer::render(cam, &world, black_sky, "output/work/earth_night.png");
}
