#![allow(dead_code)]

use std::sync::Arc;

use crate::tools::bvh::BvhNode;
use crate::tools::camera::Camera;
use crate::tools::color::Color;
use crate::tools::hittable_list::HittableList;
use crate::tools::material::{DiffuseLight, Lambertian, Water};
use crate::tools::obj_loader::load_obj_transformed;
use crate::tools::pbr::Pbr;
use crate::tools::quad::Quad;
use crate::tools::ray::Ray;
use crate::tools::sphere::Sphere;
use crate::tools::texture::ImageTexture;
use crate::tools::vector3::{Point3, Vec3};

/// 图像宽度（16:9）
const IMAGE_WIDTH: u32 = 5760;

/// 每像素采样数
const SAMPLES: u32 = 800;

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

    // 波纹水面
    let water_surface = Arc::new(Water::new(
        Color::new(0.78, 0.92, 0.98),
        8.0,  // 波纹空间频率
        0.15, // 波纹强度
    ));

    // 光源
    let light = Arc::new(DiffuseLight::new(Color::new(1.0, 1.0, 1.0)));

    // 星球
    let planet_texture1 = Arc::new(ImageTexture::new("images/planet/2k_jupiter.jpg"));
    let planet_mat1 = Arc::new(Lambertian::new_with_texture(planet_texture1));

    let planet_texture2 = Arc::new(ImageTexture::new("images/planet/2k_mercury.jpg"));
    let planet_mat2 = Arc::new(Lambertian::new_with_texture(planet_texture2));

    // 海王星
    let neptune_tex = Arc::new(ImageTexture::new("images/planet/2k_neptune.jpg"));
    let neptune_mat = Arc::new(Lambertian::new_with_texture(neptune_tex));
    // 红色金属车漆与透明罩光层
    let paint = Arc::new(Pbr::new(Color::new(0.8, 0.04, 0.04), 0.55, 0.3, 1.0));

    // ============ 世界 ============
    let mut world = HittableList::new();

    // ---- 发光照片平面（正面朝向相机） ----
    world.add(Box::new(Quad::new(
        Point3::new(-1.9, -1.6, 0.0),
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

    // 海王星
    world.add(Box::new(Sphere::new_with_material(
        Point3::new(-0.3, -0.97, 2.0),
        0.03,
        neptune_mat,
    )));

    // 星球
    world.add(Box::new(Sphere::new_with_material(
        Point3::new(1.0, -0.80, 1.0),
        0.12,
        planet_mat1,
    )));

    // 月球 - 带向左的运动模糊
    world.add(Box::new(Sphere::new_move_with_material(
        Point3::new(0.6, -0.95, 1.5),
        Point3::new(0.35, -0.95, 1.5),
        0.05,
        planet_mat2,
    )));

    // 发光平面1
    world.add(Box::new(Quad::new(
        Point3::new(-10.0, 1.0, -10.0),
        Vec3::new(20.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 20.0),
        light.clone(),
    )));

    // 发光平面2
    world.add(Box::new(Quad::new(
        Point3::new(-10.0, -10.0, 5.0),
        Vec3::new(20.0, 0.0, 0.0),
        Vec3::new(0.0, 20.0, 0.0),
        light,
    )));

    // ---- 跑车模型 ----
    // 原始尺寸：X[-3.81, 3.81], Y[-0.93, 2.67], Z[-6.96, 6.94]
    println!("Loading car model...");
    let car_triangles = load_obj_transformed(
        "assets/sportcar.obj",
        paint,
        0.065,
        Vec3::new(0.0, -0.945, 1.0),
        -55.0,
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

    // 相机正对照片平面中心（保持 earth_night 原有设置）
    cam.lookfrom = Point3::new(-0.1, -0.85, 3.2);
    cam.lookat = Point3::new(-0.1, -0.65, 0.0);
    cam.vup = Vec3::new(0.0, 1.0, 0.0);

    cam.defocus_angle = 0.0;

    super::renderer::render(cam, &world, black_sky, "output/work/final_scene.png");
}
