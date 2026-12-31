#![allow(dead_code)]

use crate::tools::aabb::Aabb;
use crate::tools::hittable::{HitRecord, Hittable};
use crate::tools::hittable_list::HittableList;
use crate::tools::interval::Interval;
use crate::tools::ray::Ray;
use crate::tools::triangle::Triangle;
use crate::tools::vector3::{Point3, Vec3};

const BINS: usize = 12;
const MAX_DEPTH: usize = 64;

#[derive(Default)]
pub struct BvhNode {
    nodes: Vec<Node>,
    primitives: Primitives,
    lights: Vec<Light>,
}

enum Primitives {
    Objects(Vec<Box<dyn Hittable>>),
    Mesh(Vec<Triangle>),
}

impl Default for Primitives {
    fn default() -> Self {
        Self::Objects(Vec::new())
    }
}

struct Light {
    object: usize,
    start: usize,
    end: usize,
}

#[derive(Default)]
struct Node {
    bbox: Aabb,
    // Zero count denotes a branch with adjacent children at first and first + 1.
    first: usize,
    count: usize,
}

struct Item {
    bbox: Aabb,
    center: [f64; 3],
    source: usize,
}

#[derive(Clone, Copy, Default)]
struct Bin {
    bbox: Aabb,
    count: usize,
}

impl Bin {
    fn add(&mut self, bbox: Aabb, count: usize) {
        self.bbox = Aabb::new_with_boxes(&self.bbox, &bbox);
        self.count += count;
    }

    fn cost(self) -> f64 {
        self.bbox.half_area() * self.count as f64
    }
}

fn bin(x: f64, min: f64, scale: f64) -> usize {
    (((x - min) * scale) as usize).min(BINS - 1)
}

fn split(items: &mut [Item], bbox: Aabb) -> Option<usize> {
    let leaf_cost = bbox.half_area() * (items.len() - 1) as f64;
    if let [a, b] = items {
        return (a.bbox.half_area() + b.bbox.half_area() < leaf_cost).then_some(1);
    }
    let mut best = None;
    let mut cost = f64::INFINITY;
    for axis in 0..3 {
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        for item in items.iter() {
            min = min.min(item.center[axis]);
            max = max.max(item.center[axis]);
        }
        let scale = BINS as f64 / (max - min);
        if !scale.is_finite() || scale <= 0.0 {
            continue;
        }
        let mut bins = [Bin::default(); BINS];
        for item in items.iter() {
            bins[bin(item.center[axis], min, scale)].add(item.bbox, 1);
        }
        let mut right = Bin::default();
        let mut suffix = [0.0; BINS];
        for i in (1..BINS).rev() {
            right.add(bins[i].bbox, bins[i].count);
            suffix[i] = right.cost();
        }
        let mut left = Bin::default();
        for i in 1..BINS {
            left.add(bins[i - 1].bbox, bins[i - 1].count);
            let candidate = left.cost() + suffix[i];
            if candidate < cost && left.count > 0 && left.count < items.len() {
                cost = candidate;
                best = Some((axis, min, scale, i));
            }
        }
    }
    // Charge one intersection for traversal; bound leaf size even for coincident centers.
    if items.len() <= 4 && cost >= leaf_cost {
        return None;
    }
    let Some((axis, min, scale, boundary)) = best else {
        return Some(items.len() / 2);
    };
    let mut mid = 0;
    for i in 0..items.len() {
        if bin(items[i].center[axis], min, scale) < boundary {
            items.swap(mid, i);
            mid += 1;
        }
    }
    Some(mid)
}

fn build(nodes: &mut Vec<Node>, index: usize, items: &mut [Item], first: usize, depth: usize) {
    let bbox = items[1..].iter().fold(items[0].bbox, |b, item| {
        Aabb::new_with_boxes(&b, &item.bbox)
    });
    nodes[index] = Node {
        bbox,
        first,
        count: items.len(),
    };
    if items.len() == 1 || depth == MAX_DEPTH {
        return;
    }
    if let Some(mid) = split(items, bbox) {
        let child = nodes.len();
        nodes[index].first = child;
        nodes[index].count = 0;
        nodes.extend([Node::default(), Node::default()]);
        let (left, right) = items.split_at_mut(mid);
        build(nodes, child, left, first, depth + 1);
        build(nodes, child + 1, right, first + mid, depth + 1);
    }
}

fn layout<T>(data: &mut [T], bounds: impl Fn(&T) -> Aabb) -> Vec<Node> {
    if data.is_empty() {
        return Vec::new();
    }
    let mut items: Vec<_> = data
        .iter()
        .enumerate()
        .map(|(source, obj)| {
            let bbox = bounds(obj);
            let center = [bbox.x, bbox.y, bbox.z].map(|a| 0.5 * a.min + 0.5 * a.max);
            Item {
                bbox,
                center,
                source,
            }
        })
        .collect();
    let mut nodes = Vec::with_capacity(data.len());
    nodes.push(Node::default());
    build(&mut nodes, 0, &mut items, 0, 0);
    // Apply destination -> source cycles once, without a second mesh allocation.
    for start in 0..items.len() {
        let mut i = start;
        while items[i].source != start {
            let next = items[i].source;
            data.swap(i, next);
            items[i].source = i;
            i = next;
        }
        items[i].source = i;
    }
    nodes
}

impl BvhNode {
    pub fn from_list(list: HittableList) -> Self {
        let mut objects = list.objects;
        let nodes = layout(&mut objects, |o| o.bounding_box());
        let mut lights = Vec::new();
        let mut start = 0;
        for (object, obj) in objects.iter().enumerate() {
            let end = start + obj.light_count();
            if end > start {
                lights.push(Light { object, start, end });
                start = end;
            }
        }
        Self {
            nodes,
            primitives: Primitives::Objects(objects),
            lights,
        }
    }

    pub fn from_triangles(mut triangles: Vec<Triangle>) -> Self {
        Self {
            nodes: layout(&mut triangles, Triangle::bounding_box),
            primitives: Primitives::Mesh(triangles),
            // Triangle uses Hittable's default (non-sampleable) light implementation.
            lights: Vec::new(),
        }
    }
}

impl Hittable for BvhNode {
    fn light_count(&self) -> usize {
        self.lights.last().map_or(0, |light| light.end)
    }

    fn sample_light(&self, origin: Point3, time: f64, index: usize) -> Vec3 {
        let Primitives::Objects(objects) = &self.primitives else {
            return Vec3::zero();
        };
        let i = self.lights.partition_point(|light| light.end <= index);
        self.lights.get(i).map_or_else(Vec3::zero, |light| {
            objects[light.object].sample_light(origin, time, index - light.start)
        })
    }

    fn light_pdf(&self, origin: Point3, time: f64, direction: Vec3) -> f64 {
        let Primitives::Objects(objects) = &self.primitives else {
            return 0.0;
        };
        if self.lights.is_empty() {
            return 0.0;
        }
        self.lights
            .iter()
            .map(|light| {
                (light.end - light.start) as f64
                    * objects[light.object].light_pdf(origin, time, direction)
            })
            .sum::<f64>()
            / self.light_count() as f64
    }

    fn hit(&self, r: &Ray, ray_tmin: f64, ray_tmax: f64, rec: &mut HitRecord) -> bool {
        let mut range = Interval::new(ray_tmin, ray_tmax);
        if self.nodes.is_empty() || !self.nodes[0].bbox.hit(r, range) {
            return false;
        }
        // At most one deferred sibling per level, bounded by the builder.
        let mut stack = [(0, 0.0); MAX_DEPTH];
        let mut len = 0;
        let mut current = 0;
        let mut hit = false;
        'trace: loop {
            let node = &self.nodes[current];
            let first = node.first;
            if node.count == 0 {
                let left = self.nodes[first].bbox.entry(r, range);
                let right = self.nodes[first + 1].bbox.entry(r, range);
                match (left, right) {
                    (Some(a), Some(b)) => {
                        let near = usize::from(b < a);
                        stack[len] = (first + 1 - near, a.max(b));
                        len += 1;
                        current = first + near;
                        continue;
                    }
                    (Some(_), None) => {
                        current = first;
                        continue;
                    }
                    (None, Some(_)) => {
                        current = first + 1;
                        continue;
                    }
                    _ => {}
                }
            } else {
                for i in first..first + node.count {
                    let found = match &self.primitives {
                        Primitives::Objects(v) => v[i].hit(r, ray_tmin, range.max, rec),
                        Primitives::Mesh(v) => v[i].hit(r, ray_tmin, range.max, rec),
                    };
                    if found {
                        range.max = rec.t;
                        hit = true;
                    }
                }
            }
            while len > 0 {
                len -= 1;
                let (next, entry) = stack[len];
                if entry <= range.max {
                    current = next;
                    continue 'trace;
                }
            }
            return hit;
        }
    }

    fn bounding_box(&self) -> Aabb {
        self.nodes.first().map_or(Aabb::EMPTY, |node| node.bbox)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::hittable::{RotateY, Translate};
    use crate::tools::material::DiffuseLight;
    use crate::tools::quad::Quad;
    use crate::tools::sphere::Sphere;
    use crate::tools::vector3::{Point3, Vec3};
    use rand::{Rng, SeedableRng, rngs::StdRng};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    #[test]
    fn moving_light_solid_angle() {
        use std::f64::consts::PI;
        let origin = Point3::zero();
        let z = Vec3::new(0.0, 0.0, 2.0);
        let light = Arc::new(DiffuseLight::new(Vec3::new(1.0, 1.0, 1.0)));
        let sphere = Sphere::new_move_with_material(-z, z, 1.0, light);
        let pdf = 1.0 / (2.0 * PI * (1.0 - 0.75_f64.sqrt()));
        assert_eq!(sphere.light_pdf(origin, 0.0, z), 0.0);
        assert_eq!(sphere.light_pdf(origin, 0.5, z), 1.0 / (4.0 * PI));
        assert!((sphere.light_pdf(origin, 1.0, z) - pdf).abs() < 1e-12);
        for time in [0.0, 0.5, 1.0] {
            let dir = sphere.sample_light(origin, time, 0);
            assert!(sphere.light_pdf(origin, time, dir) > 0.0);
        }
    }

    #[test]
    fn light_mixture_weights_primitives_not_branches() {
        let origin = Point3::new(1.0, 2.0, 3.0);
        let x = Vec3::new(1.0, 0.0, 0.0);
        let light = Arc::new(DiffuseLight::new(Vec3::new(1.0, 1.0, 1.0)));
        let panel = |z| {
            let quad = Quad::new(
                Point3::new(-1.0, -1.0, z),
                x * 2.0,
                Vec3::new(0.0, 2.0, 0.0),
                light.clone(),
            );
            Box::new(Translate::new(
                Arc::new(RotateY::new(Arc::new(quad), 90.0)),
                origin,
            ))
        };
        let mut pair = HittableList::new();
        pair.add(panel(2.0));
        pair.add(panel(4.0));
        let mut list = HittableList::new();
        list.add(Box::new(Sphere::new(origin, 0.5)));
        list.add(Box::new(pair));
        list.add(panel(-6.0));
        let check = |world: &dyn Hittable| {
            assert_eq!(world.light_count(), 3);
            assert!((world.light_pdf(origin, 0.0, x * 7.0) - 5.0 / 3.0).abs() < 1e-12);
            assert!((world.light_pdf(origin, 0.0, -x) - 3.0).abs() < 1e-12);
            assert_eq!(world.sample_light(origin, 0.0, 3), Vec3::zero());
            let mut distances = [0; 3];
            for (i, d) in distances.iter_mut().enumerate() {
                let dir = world.sample_light(origin, 0.0, i);
                assert!(world.light_pdf(origin, 0.0, dir) > 0.0);
                *d = dir.x().round() as i32;
            }
            distances.sort();
            assert_eq!(distances, [-6, 2, 4]);
        };
        check(&list);
        check(&BvhNode::from_list(list));
    }

    #[test]
    fn cleared_list_builds_empty_tree() {
        let mut list = scene(3);
        list.clear();
        assert!(list.bounding_box().x.size() < 0.0);
        let tree = BvhNode::from_list(list);
        assert!(tree.bounding_box().x.size() < 0.0);
        assert!(!tree.hit(&rays(1)[0], 0.0, f64::INFINITY, &mut HitRecord::default()));
    }

    #[test]
    fn singleton_is_tested_once() {
        struct Counter(Arc<AtomicUsize>);
        impl Hittable for Counter {
            fn bounding_box(&self) -> Aabb {
                Aabb::UNIVERSE
            }

            fn hit(&self, _: &Ray, _: f64, _: f64, _: &mut HitRecord) -> bool {
                self.0.fetch_add(1, Ordering::Relaxed);
                false
            }
        }
        let calls = Arc::new(AtomicUsize::new(0));
        let mut list = HittableList::new();
        list.add(Box::new(Counter(calls.clone())));
        let tree = BvhNode::from_list(list);
        assert!(!tree.hit(&rays(1)[0], 0.0, 10.0, &mut HitRecord::default()));
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn near_hit_prunes_far_child() {
        struct Far;
        impl Hittable for Far {
            fn bounding_box(&self) -> Aabb {
                Aabb::new_with_points(Point3::zero(), Point3::new(1., 1., 1.))
            }

            fn hit(&self, _: &Ray, _: f64, _: f64, _: &mut HitRecord) -> bool {
                panic!("far child should have been pruned")
            }
        }
        let mut list = HittableList::new();
        list.add(Box::new(Far));
        list.add(Box::new(Sphere::new(Point3::new(0.5, 0.5, 8.), 1.)));
        let ray = Ray::new(Point3::new(0.5, 0.5, 10.), Vec3::new(0., 0., -1.));
        let mut rec = HitRecord::default();
        assert!(BvhNode::from_list(list).hit(&ray, 0., 20., &mut rec));
        assert_eq!(rec.t, 1.);
    }

    #[test]
    fn contiguous_mesh_matches_brute_force() {
        let triangle = |i: usize| {
            let x = (i * 17 % 61) as f64;
            Triangle::new(
                Point3::new(x, 0., 1.),
                Point3::new(x + 1., 0., 1.),
                Point3::new(x, 1., 1.),
            )
        };
        for count in [0, 1, 61] {
            let mesh = BvhNode::from_triangles((0..count).map(triangle).collect());
            let mut list = HittableList::new();
            for i in 0..count {
                list.add(Box::new(triangle(i)));
            }
            for i in 0..122 {
                let p = Point3::new(i as f64 * 0.5 + 0.25, 0.4, 0.);
                let ray = Ray::new(p, Vec3::new(-0., 0., 1.));
                let trace = |world: &dyn Hittable| {
                    let mut rec = HitRecord::default();
                    world
                        .hit(&ray, 0., 2., &mut rec)
                        .then_some((rec.t, rec.u, rec.v, rec.normal))
                };
                assert_eq!(trace(&mesh), trace(&list));
            }
        }
    }

    fn scene(count: usize) -> HittableList {
        let mut rng = StdRng::seed_from_u64(42);
        let mut list = HittableList::new();
        for _ in 0..count {
            let center = Point3::new(
                rng.gen_range(-5.0..5.0),
                rng.gen_range(-5.0..5.0),
                rng.gen_range(-5.0..5.0),
            );
            list.add(Box::new(Sphere::new(center, rng.gen_range(0.2..0.8))));
        }
        list
    }

    fn rays(count: usize) -> Vec<Ray> {
        let mut rng = StdRng::seed_from_u64(17);
        (0..count)
            .map(|i| {
                let x = rng.gen_range(-7.0..7.0);
                let y = rng.gen_range(-7.0..7.0);
                match i % 3 {
                    0 => Ray::new(Point3::new(x, y, -10.0), Vec3::new(-0.0, 0.0, 1.0)),
                    1 => Ray::new(Point3::new(0.0, 0.0, 10.0), Vec3::new(x, y, -10.0)),
                    _ => Ray::new(Point3::zero(), Vec3::new(x, y, 1.0)),
                }
            })
            .collect()
    }

    #[test]
    fn nearest_hit_matches_brute_force() {
        let rays = rays(1024);
        for n in [0, 1, 2, 3, 32, 101] {
            let list = scene(n);
            let tree = BvhNode::from_list(scene(n));
            for (i, ray) in rays.iter().enumerate() {
                for (min, max) in [(0.001, f64::INFINITY), (0.5, 1.5)] {
                    let nearest = |world: &dyn Hittable| {
                        let mut rec = HitRecord::default();
                        world.hit(ray, min, max, &mut rec).then_some(rec.t)
                    };
                    assert_eq!(nearest(&tree), nearest(&list), "n={n}, ray={i}, min={min}");
                }
            }
        }
    }

    // cargo test --release bvh_microbenchmark -- --ignored --nocapture
    #[test]
    #[ignore = "repeatable BVH build and traversal timings"]
    fn bvh_microbenchmark() {
        let list = scene(1000);
        let input = scene(1000);
        let rays = rays(20_000);
        let start = Instant::now();
        let tree = BvhNode::from_list(input);
        let build = start.elapsed();
        let trace = |world: &dyn Hittable| {
            let mut rec = HitRecord::default();
            let mut hits = 0;
            let mut sum = 0.0;
            let start = Instant::now();
            for ray in &rays {
                if world.hit(ray, 0.001, f64::INFINITY, &mut rec) {
                    hits += 1;
                    sum += rec.t;
                }
            }
            (start.elapsed(), (hits, sum))
        };
        let (brute, expected) = trace(&list);
        let (bvh, actual) = trace(&tree);
        assert_eq!(actual, expected);
        println!("build={build:?} brute={brute:?} bvh={bvh:?} hits/checksum={actual:?}");
    }
}
