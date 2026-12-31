#![allow(dead_code)]

use super::model::{Map, Surface};
use std::{fs::File, io::BufReader, path::Path, sync::Arc};

use crate::tools::material::Material;
use crate::tools::triangle::{Triangle, try_normalize};
use crate::tools::vector3::{Vec3, cross};

pub(super) fn load_mtl_model(path: &Path) -> Result<Vec<Triangle>, String> {
    let mut reader = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
    let options = tobj::LoadOptions {
        triangulate: true,
        single_index: true,
        ignore_lines: true,
        ignore_points: true,
    };
    let dirs = std::cell::RefCell::new(Vec::new());
    let (models, materials) = tobj::load_obj_buf(&mut reader, &options, |name| {
        let mtl = path.parent().unwrap_or(Path::new(".")).join(name);
        let result = tobj::load_mtl(&mtl)?;
        dirs.borrow_mut().extend(std::iter::repeat_n(
            mtl.parent().unwrap().to_owned(),
            result.0.len(),
        ));
        Ok(result)
    })
    .map_err(|e| e.to_string())?;
    let materials = materials.map_err(|e| e.to_string())?;
    let surfaces = materials
        .iter()
        .zip(dirs.into_inner())
        .map(|(m, dir)| mtl_surface(m, &dir).map(Arc::new))
        .collect::<Result<Vec<_>, _>>()?;
    let default = Arc::new(Surface {
        base: Vec3::new(0.7, 0.7, 0.7),
        roughness: 0.6,
        ..Default::default()
    });
    let mut triangles = Vec::new();
    for model in models {
        let surface = model
            .mesh
            .material_id
            .and_then(|i| surfaces.get(i))
            .unwrap_or(&default);
        triangles
            .extend(mesh_triangles(&model.mesh, 1., Vec3::zero(), 0.).map(|tri| surface.bind(tri)));
    }
    Ok(triangles)
}

fn mtl_surface(m: &tobj::Material, dir: &Path) -> Result<Surface, String> {
    let param = |key: &str| m.unknown_param.get(key).and_then(|s| s.parse::<f64>().ok());
    let map = |name: Option<&String>| name.map(|s| Map::obj(&dir.join(s))).transpose();
    let [r, g, b] = m.diffuse.unwrap_or([1.; 3]);
    let metal_map = map(m.unknown_param.get("map_Pm"))?;
    let rough_map = map(m.unknown_param.get("map_Pr"))?;
    let roughness = param("Pr").unwrap_or_else(|| {
        if rough_map.is_some() {
            1.
        } else {
            m.shininess
                .map_or(0.6, |ns| (2. / (f64::from(ns) + 2.)).sqrt())
        }
    });
    let normal = m
        .unknown_param
        .get("norm")
        .or(m.unknown_param.get("map_Kn"))
        .or(m.normal_texture.as_ref());
    let (normal_scale, normal_map) = if let Some(args) = normal.and_then(|s| s.strip_prefix("-bm "))
    {
        let (scale, name) = args.split_once(' ').ok_or("bad -bm normal map")?;
        (
            scale.parse().map_err(|_| "bad -bm scale")?,
            Some(Map::obj(&dir.join(name.trim()))?),
        )
    } else {
        (1., map(normal)?)
    };
    Ok(Surface {
        base: Vec3::new(r.into(), g.into(), b.into()),
        metallic: param("Pm").unwrap_or(if metal_map.is_some() { 1. } else { 0. }),
        roughness,
        color_map: map(m.diffuse_texture.as_ref())?,
        metal_map,
        rough_map,
        normal_scale,
        normal_map,
        ..Default::default()
    })
}

pub fn load_obj(path: &str, mat: Arc<dyn Material>) -> Vec<Triangle> {
    load_obj_transformed(path, mat, 1.0, Vec3::default(), 0.0)
}

/// Apply uniform scale, Y rotation, then translation.
pub fn load_obj_transformed(
    path: &str,
    mat: Arc<dyn Material>,
    scale: f64,
    translate: Vec3,
    rotate_y_deg: f64,
) -> Vec<Triangle> {
    let options = tobj::LoadOptions {
        triangulate: true,
        single_index: true,
        ..Default::default()
    };
    let (models, _) = tobj::load_obj(path, &options)
        .unwrap_or_else(|err| panic!("Failed to load OBJ file {path}: {err}"));

    let mut triangles = Vec::new();
    for model in models {
        for tri in mesh_triangles(&model.mesh, scale, translate, rotate_y_deg) {
            triangles.push(tri.with_material(mat.clone()));
        }
    }
    triangles
}

fn mesh_triangles(
    mesh: &tobj::Mesh,
    scale: f64,
    translate: Vec3,
    rotate_y_deg: f64,
) -> impl Iterator<Item = Triangle> {
    let (sin, cos) = rotate_y_deg.to_radians().sin_cos();
    let rotate = |xyz: &[f32]| {
        let [x, y, z] = [xyz[0], xyz[1], xyz[2]].map(f64::from);
        Vec3::new(cos * x + sin * z, y, -sin * x + cos * z)
    };
    let positions: Vec<_> = mesh
        .positions
        .chunks_exact(3)
        .map(|p| rotate(p) * scale + translate)
        .collect();

    let mut sums = vec![Vec3::default(); positions.len()];
    let mut faces = Vec::with_capacity(mesh.indices.len() / 3);
    for face in mesh.indices.chunks_exact(3) {
        let indices = [face[0], face[1], face[2]].map(|i| i as usize);
        if indices.iter().any(|&i| i >= positions.len()) {
            continue;
        }
        let [a, b, c] = indices.map(|i| positions[i]);
        let area_normal = cross(b - a, c - a);
        let area_squared = area_normal.length_squared();
        if !area_squared.is_finite() || area_squared == 0.0 {
            continue;
        }
        // Unnormalized cross products weight adjacent faces by area.
        for i in indices {
            sums[i] += area_normal;
        }
        faces.push(indices);
    }

    // With single_index, sparse normals are compacted and lose their alignment.
    let aligned = mesh.normals.len() == positions.len() * 3;
    for (i, sum) in sums.iter_mut().enumerate() {
        let supplied = aligned
            .then(|| rotate(&mesh.normals[3 * i..3 * i + 3]))
            .and_then(try_normalize);
        *sum = supplied.or_else(|| try_normalize(*sum)).unwrap_or_default();
    }

    faces.into_iter().map(move |indices| {
        let [a, b, c] = indices.map(|i| positions[i]);
        let [na, nb, nc] = indices.map(|i| sums[i]);
        let mut tri = Triangle::new_with_normals(a, b, c, na, nb, nc);
        if mesh.texcoords.len() == positions.len() * 2 {
            tri.uvs = Some(indices.map(|i| [mesh.texcoords[2 * i], mesh.texcoords[2 * i + 1]]));
        }
        tri
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::hittable::HitRecord;
    use crate::tools::hittable::Hittable;
    use crate::tools::ray::Ray;

    fn mesh() -> tobj::Mesh {
        tobj::Mesh {
            positions: vec![0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 2.],
            indices: vec![0, 1, 2, 0, 3, 1],
            ..Default::default()
        }
    }

    #[test]
    fn skips_invalid_degenerate_and_incomplete_faces() {
        let mut mesh = mesh();
        mesh.positions.extend([f32::NAN, 0., 0., 1.]);
        mesh.indices.extend([0, 1, 5, 0, 1, 4, 0, 1, 1, 0, 1]);
        assert_eq!(mesh_triangles(&mesh, 1., Vec3::default(), 0.).count(), 2);
    }

    #[test]
    fn missing_sparse_or_invalid_normals_use_area_weighted_average() {
        let mut mesh = mesh();
        for normals in [vec![], vec![1., 0., 0.], vec![0.; 12], vec![f32::NAN; 12]] {
            mesh.normals = normals;
            let tri = mesh_triangles(&mesh, 1., Vec3::default(), 0.)
                .next()
                .unwrap();
            let ray = Ray::new(Vec3::new(0.5, 0., 1.), Vec3::new(0., 0., -1.));
            let mut rec = HitRecord::default();
            assert!(tri.hit(&ray, 0., 2., &mut rec));
            assert!((rec.normal - Vec3::new(0., 2., 1.) / 5_f64.sqrt()).near_zero());
        }
    }

    #[test]
    fn supplied_normals_rotate_without_translation() {
        let mut mesh = mesh();
        mesh.normals = [0., 2., 2.].repeat(4);
        let offset = Vec3::new(3., 4., 5.);
        let tri = mesh_triangles(&mesh, 2., offset, 90.).next().unwrap();
        let ray = Ray::new(offset + Vec3::new(1., 1., -0.5), Vec3::new(-1., 0., 0.));
        let mut rec = HitRecord::default();
        assert!(tri.hit(&ray, 0., 2., &mut rec));
        assert!((rec.normal - Vec3::new(1., 1., 0.) / 2_f64.sqrt()).near_zero());
    }
}
