use crate::tools::{
    bvh::BvhNode,
    camera::Camera,
    color::Color,
    hittable_list::HittableList,
    material::DiffuseLight,
    model,
    quad::Quad,
    ray::Ray,
    vector3::{Vec3, unit_vector},
};
use std::sync::Arc;

fn sky(ray: &Ray) -> Color {
    let y = unit_vector(ray.direction()).y();
    Color::new(0.45, 0.52, 0.65) * (0.7 + 0.5 * y)
}

pub fn render() {
    let path = crate::config::get().model.as_ref().unwrap();
    let mut triangles =
        model::load(path).unwrap_or_else(|e| panic!("Cannot load {}: {e}", path.display()));
    let mut min = triangles[0].vertices()[0];
    let mut max = min;
    for p in triangles.iter().flat_map(|tri| tri.vertices()) {
        for i in 0..3 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    // Fit a unit bounding sphere so the integrator's ray epsilon is independent of asset units.
    let center = (min + max) * 0.5;
    let radius = (max - min).length() * 0.5;
    for tri in &mut triangles {
        tri.reframe(center, radius);
    }
    let mut world = HittableList::new();
    world.add(Box::new(BvhNode::from_triangles(triangles)));
    world.add(Box::new(Quad::new(
        Vec3::new(-2., 2., 0.),
        Vec3::new(2., 0., 0.),
        Vec3::new(0., 0., 2.),
        Arc::new(DiffuseLight::new(Color::new(6., 5.8, 5.5))),
    )));

    let mut cam = Camera::new();
    cam.aspect_ratio = 1.;
    cam.image_width = 800;
    cam.samples_per_pixel = 64;
    cam.max_depth = 10;
    cam.vfov = 35.;
    cam.lookat = Vec3::zero();
    cam.lookfrom =
        unit_vector(Vec3::new(0.4, 0.25, 1.)) * (1.08 / (cam.vfov.to_radians() * 0.5).sin());
    cam.vup = Vec3::new(0., 1., 0.);
    cam.defocus_angle = 0.;
    super::renderer::render(cam, &world, sky, "output/work/model.png");
}
