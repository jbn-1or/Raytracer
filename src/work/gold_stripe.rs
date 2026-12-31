#![allow(dead_code)]

use std::sync::Arc;

use crate::tools::camera::Camera;
use crate::tools::color::Color;
use crate::tools::hittable_list::HittableList;
use crate::tools::material::DiffuseLight;
use crate::tools::quad::Quad;
use crate::tools::ray::Ray;
use crate::tools::texture::GoldStripeTexture;
use crate::tools::vector3::{Point3, Vec3};

/// 图像宽度（16:9）
const IMAGE_WIDTH: u32 = 800;

/// 每像素采样数
const SAMPLES: u32 = 500;

/// 最大反弹次数
const MAX_DEPTH: u32 = 50;

/// 视野角度
const VFOV: f64 = 50.0;

/// 纯黑背景
fn black_sky(_r: &Ray) -> Color {
    Color::new(0.0, 0.0, 0.0)
}

// ======================== 场景构建 ========================

pub fn render() {
    // ============ 材质 ============

    // 金色条纹发光纹理
    let gold_tex = Arc::new(GoldStripeTexture::new(1.0));
    let gold_light = Arc::new(DiffuseLight::new_with_texture(gold_tex));

    // ============ 世界 ============
    let mut world = HittableList::new();

    // ---- 大型发光平面（相机正对） ----
    world.add(Box::new(Quad::new(
        Point3::new(-8.0, -4.5, 0.0),
        Vec3::new(16.0, 0.0, 0.0),
        Vec3::new(0.0, 9.0, 0.0),
        gold_light,
    )));

    // ============ 相机 ============
    let mut cam: Camera = Camera::new();
    cam.aspect_ratio = 16.0 / 9.0;
    cam.image_width = IMAGE_WIDTH;
    cam.samples_per_pixel = SAMPLES;
    cam.max_depth = MAX_DEPTH;

    cam.vfov = VFOV;

    // 相机正对平面中心
    cam.lookfrom = Point3::new(0.0, 0.0, -5.0);
    cam.lookat = Point3::new(0.0, 0.0, 0.0);
    cam.vup = Vec3::new(0.0, 1.0, 0.0);

    cam.defocus_angle = 0.0;

    super::renderer::render(cam, &world, black_sky, "output/work/gold_stripe.png");
}
