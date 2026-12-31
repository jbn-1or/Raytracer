use crate::tools::{
    camera::Camera,
    hittable_list::HittableList,
    material::{DiffuseLight, Lambertian},
    quad::Quad,
    sphere::Sphere,
    vector3::Vec3,
};
use std::sync::Arc;

pub fn render() {
    let mut world = HittableList::new();
    let white = Arc::new(Lambertian::new(Vec3::new(0.73, 0.73, 0.73)));
    let x = Vec3::new(2., 0., 0.);
    let y = Vec3::new(0., 2., 0.);
    let z = Vec3::new(0., 0., 2.);
    let corner = Vec3::new(-1., 0., -1.);
    let mut face = |p, u, v, m: Arc<Lambertian>| world.add(Box::new(Quad::new(p, u, v, m)));
    face(corner, x, z, white.clone());
    face(corner + y, x, z, white.clone());
    face(corner, x, y, white.clone());
    face(
        corner,
        y,
        z,
        Arc::new(Lambertian::new(Vec3::new(0.65, 0.05, 0.05))),
    );
    face(
        corner + x,
        y,
        z,
        Arc::new(Lambertian::new(Vec3::new(0.12, 0.45, 0.15))),
    );
    world.add(Box::new(Quad::new(
        Vec3::new(-0.2, 1.99, -0.2),
        0.2 * x,
        0.2 * z,
        Arc::new(DiffuseLight::new(Vec3::new(15., 15., 15.))),
    )));
    world.add(Box::new(Sphere::new_with_material(
        Vec3::new(-0.3, 0.48, -0.2),
        0.48,
        white,
    )));
    let mut cam = Camera::new();
    cam.aspect_ratio = 1.;
    cam.image_width = 400;
    cam.samples_per_pixel = 64;
    cam.max_depth = 12;
    cam.lookfrom = Vec3::new(0., 1., 3.8);
    cam.lookat = Vec3::new(0., 1., 0.);
    cam.vfov = 40.;
    cam.defocus_angle = 0.;
    super::renderer::render(cam, &world, |_| Vec3::zero(), "output/work/cornell.png");
}
