use super::{
    color::Color,
    hittable::HitRecord,
    material::{Bsdf, Material},
    pbr::Pbr,
    ray::Ray,
    triangle::{Triangle, try_normalize},
    vector3::{Vec3, cross, dot},
};
use gltf::{
    image::{Data, Format},
    texture::WrappingMode,
};
use std::{path::Path, sync::Arc};

pub fn load(path: &Path) -> Result<Vec<Triangle>, String> {
    let triangles = match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "obj" => super::obj_loader::load_mtl_model(path)?,
        "gltf" | "glb" => load_gltf(path)?,
        _ => return Err("expected .obj, .gltf or .glb".into()),
    };
    if triangles.is_empty() {
        return Err("no usable triangles".into());
    }
    Ok(triangles)
}

pub(super) struct Map {
    image: Arc<Data>,
    wrap: [WrappingMode; 2],
    flip_v: bool,
}

impl Map {
    pub(super) fn obj(path: &Path) -> Result<Self, String> {
        let img = image::open(path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .into_rgb8();
        Ok(Self {
            image: Arc::new(Data {
                width: img.width(),
                height: img.height(),
                format: Format::R8G8B8,
                pixels: img.into_raw(),
            }),
            wrap: [WrappingMode::Repeat; 2],
            flip_v: true,
        })
    }

    fn sample(&self, [u, v]: [f64; 2]) -> Color {
        use Format::*;
        let img = &self.image;
        let coord = |t: f64, wrap: WrappingMode, n: u32| {
            let x = match wrap {
                WrappingMode::Repeat => t.rem_euclid(1.),
                WrappingMode::MirroredRepeat => 1. - (t.rem_euclid(2.) - 1.).abs(),
                WrappingMode::ClampToEdge => t.clamp(0., 1.),
            };
            ((x * f64::from(n)) as usize).min(n as usize - 1)
        };
        let x = coord(u, self.wrap[0], img.width);
        let y = coord(v, self.wrap[1], img.height);
        let y = if self.flip_v {
            img.height as usize - 1 - y
        } else {
            y
        };
        let (channels, size) = match img.format {
            R8 => (1, 1),
            R8G8 => (2, 1),
            R8G8B8 => (3, 1),
            R8G8B8A8 => (4, 1),
            R16 => (1, 2),
            R16G16 => (2, 2),
            R16G16B16 => (3, 2),
            R16G16B16A16 => (4, 2),
            R32G32B32FLOAT => (3, 4),
            R32G32B32A32FLOAT => (4, 4),
        };
        let channel = |i: usize| {
            let offset =
                ((y * img.width as usize + x) * channels + if channels < 3 { 0 } else { i }) * size;
            let p = &img.pixels[offset..offset + size];
            match size {
                1 => f64::from(p[0]) / 255.,
                2 => f64::from(u16::from_ne_bytes(p.try_into().unwrap())) / 65535.,
                _ => f64::from(f32::from_ne_bytes(p.try_into().unwrap())),
            }
        };
        Color::new(channel(0), channel(1), channel(2))
    }
}

#[derive(Default)]
pub(super) struct Surface {
    pub base: Color,
    pub metallic: f64,
    pub roughness: f64,
    pub color_map: Option<Map>,
    pub packed: Option<Map>,
    pub metal_map: Option<Map>,
    pub rough_map: Option<Map>,
    pub normal_map: Option<Map>,
    pub normal_scale: f64,
}

impl Surface {
    fn parameters(&self, uv: [f64; 2], mr: [f64; 2]) -> (Color, f64, f64) {
        let mut base = self.base;
        if let Some(map) = &self.color_map {
            let c = map.sample(uv);
            let linear = |x: f64| {
                if x <= 0.04045 {
                    x / 12.92
                } else {
                    ((x + 0.055) / 1.055).powf(2.4)
                }
            };
            base = base * Color::new(linear(c.x()), linear(c.y()), linear(c.z()));
        }
        let mut m = self.metallic;
        let mut r = self.roughness;
        if let Some(map) = &self.packed {
            let c = map.sample(mr);
            m *= c.z();
            r *= c.y();
        }
        if let Some(map) = &self.metal_map {
            m *= map.sample(mr).x();
        }
        if let Some(map) = &self.rough_map {
            r *= map.sample(mr).x();
        }
        (base, m, r)
    }

    pub(super) fn pbr(&self, uv: [f64; 2], mr: [f64; 2]) -> Pbr {
        let (base, m, r) = self.parameters(uv, mr);
        Pbr::new(base, m, r, 0.)
    }

    pub(super) fn normal(&self, uv: [f64; 2]) -> Option<Vec3> {
        let rgb = self.normal_map.as_ref()?.sample(uv);
        Some(
            (rgb * 2. - Vec3::new(1., 1., 1.))
                * Vec3::new(self.normal_scale, self.normal_scale, 1.),
        )
    }

    pub(super) fn bind(self: &Arc<Self>, mut tri: Triangle) -> Triangle {
        if self.normal_map.is_some() || tri.extra_uvs.is_some() {
            tri.surface = Some(self.clone());
        }
        tri.with_material(self.clone())
    }
}

impl Material for Surface {
    fn bsdf(&self, ray: &Ray, rec: &HitRecord) -> Option<Bsdf> {
        let uv = [rec.u, rec.v];
        self.pbr(uv, uv).bsdf(ray, rec)
    }
}

// Column-major affine transform. Normals use the inverse transpose, not the linear part.
#[derive(Clone, Copy)]
struct Transform([Vec3; 4]);

impl Transform {
    fn vector(self, v: Vec3) -> Vec3 {
        self.0[0] * v.x() + self.0[1] * v.y() + self.0[2] * v.z()
    }
    fn point(self, v: Vec3) -> Vec3 {
        self.vector(v) + self.0[3]
    }
    fn child(self, node: &gltf::Node) -> Self {
        let [a, b, c, d] = node
            .transform()
            .matrix()
            .map(|[x, y, z, _]| Vec3::new(x.into(), y.into(), z.into()));
        Self([
            self.vector(a),
            self.vector(b),
            self.vector(c),
            self.point(d),
        ])
    }
}

fn load_gltf(path: &Path) -> Result<Vec<Triangle>, String> {
    let (doc, buffers, images) = gltf::import(path).map_err(|e| e.to_string())?;
    let images: Vec<_> = images.into_iter().map(Arc::new).collect();
    let scene = doc
        .default_scene()
        .or_else(|| doc.scenes().next())
        .ok_or("no glTF scene")?;
    let identity = Transform([
        Vec3::new(1., 0., 0.),
        Vec3::new(0., 1., 0.),
        Vec3::new(0., 0., 1.),
        Vec3::zero(),
    ]);
    let mut stack: Vec<_> = scene.nodes().map(|n| (n, identity)).collect();
    let mut triangles = Vec::new();
    let mut visited = vec![false; doc.nodes().len()];
    while let Some((node, parent)) = stack.pop() {
        if std::mem::replace(&mut visited[node.index()], true) {
            return Err("repeated glTF node".into());
        }
        let world = parent.child(&node);
        stack.extend(node.children().map(|n| (n, world)));
        if let Some(mesh) = node.mesh() {
            for prim in mesh.primitives() {
                primitive(prim, world, &buffers, &images, &mut triangles)?;
            }
        }
    }
    Ok(triangles)
}

fn primitive(
    prim: gltf::Primitive,
    world: Transform,
    buffers: &[gltf::buffer::Data],
    images: &[Arc<Data>],
    out: &mut Vec<Triangle>,
) -> Result<(), String> {
    use gltf::mesh::Mode;
    if !matches!(
        prim.mode(),
        Mode::Triangles | Mode::TriangleStrip | Mode::TriangleFan
    ) {
        return Ok(());
    }
    let mat = prim.material();
    let pbr = mat.pbr_metallic_roughness();
    let map = |t: gltf::Texture| Map {
        image: images[t.source().index()].clone(),
        wrap: [t.sampler().wrap_s(), t.sampler().wrap_t()],
        flip_v: false,
    };
    let color = pbr.base_color_texture();
    let mr = pbr.metallic_roughness_texture();
    let normal = mat.normal_texture();
    let base_set = color
        .as_ref()
        .map(|t| t.tex_coord())
        .or_else(|| mr.as_ref().map(|t| t.tex_coord()))
        .or_else(|| normal.as_ref().map(|t| t.tex_coord()))
        .unwrap_or(0);
    let mr_set = mr.as_ref().map_or(base_set, |t| t.tex_coord());
    let normal_set = normal.as_ref().map_or(base_set, |t| t.tex_coord());
    let [r, g, b, _] = pbr.base_color_factor();
    let surface = Arc::new(Surface {
        base: Color::new(r.into(), g.into(), b.into()),
        metallic: pbr.metallic_factor().into(),
        roughness: pbr.roughness_factor().into(),
        color_map: color.map(|t| map(t.texture())),
        packed: mr.map(|t| map(t.texture())),
        normal_scale: normal.as_ref().map_or(1., |t| t.scale().into()),
        normal_map: normal.map(|t| map(t.texture())),
        ..Default::default()
    });
    let reader = prim.reader(|buffer| Some(&buffers[buffer.index()]));
    let xyz = |[x, y, z]: [f32; 3]| Vec3::new(x.into(), y.into(), z.into());
    let positions: Vec<_> = reader
        .read_positions()
        .ok_or("missing POSITION")?
        .map(|p| world.point(xyz(p)))
        .collect();
    let [a, b, c, _] = world.0;
    let sign = dot(a, cross(b, c)).signum();
    let cofactor = Transform([cross(b, c), cross(c, a), cross(a, b), Vec3::zero()]);
    let normals: Vec<_> = reader
        .read_normals()
        .into_iter()
        .flatten()
        .map(|n| try_normalize(cofactor.vector(xyz(n)) * sign).unwrap_or_default())
        .collect();
    let tangents: Vec<_> = reader
        .read_tangents()
        .into_iter()
        .flatten()
        .map(|[x, y, z, w]| (world.vector(xyz([x, y, z])), f64::from(w) * sign))
        .collect();
    let mut sets = std::collections::HashMap::new();
    for set in [base_set, mr_set, normal_set] {
        sets.entry(set).or_insert_with(|| {
            reader
                .read_tex_coords(set)
                .map(|uv| uv.into_f32().collect::<Vec<_>>())
                .unwrap_or_default()
        });
    }
    let indices: Vec<_> = match reader.read_indices() {
        Some(i) => i.into_u32().map(|i| i as usize).collect(),
        None => (0..positions.len()).collect(),
    };
    let stride = if prim.mode() == Mode::Triangles { 3 } else { 1 };
    for i in (0..indices.len().saturating_sub(2)).step_by(stride) {
        let mut ids = [indices[i], indices[i + 1], indices[i + 2]];
        if prim.mode() == Mode::TriangleFan {
            ids[0] = indices[0];
        }
        if (prim.mode() == Mode::TriangleStrip && i % 2 == 1) ^ (sign < 0.) {
            ids.swap(0, 1);
        }
        if ids.iter().any(|&i| i >= positions.len()) {
            return Err("glTF index out of range".into());
        }
        let [a, b, c] = ids.map(|i| positions[i]);
        if try_normalize(cross(b - a, c - a)).is_none() {
            continue;
        }
        let mut tri = if normals.len() == positions.len() {
            let [x, y, z] = ids.map(|i| normals[i]);
            Triangle::new_with_normals(a, b, c, x, y, z)
        } else {
            Triangle::new(a, b, c)
        };
        let uv = |set| ids.map(|i| sets[&set].get(i).copied().unwrap_or_default());
        tri.uvs = Some(uv(base_set));
        if mr_set != base_set || normal_set != base_set {
            tri.extra_uvs = Some(Box::new((uv(mr_set), uv(normal_set))));
        }
        if surface.normal_map.is_some() && tangents.len() == positions.len() {
            tri.tangents = Some(Box::new(ids.map(|i| tangents[i])));
        }
        out.push(surface.bind(tri));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::hittable::Hittable;
    use std::fs;

    fn fixture(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("raytracer-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn obj_mtl_relative_maps_and_derived_tangents() {
        let dir = fixture("mtl");
        let sub = dir.join("materials");
        fs::create_dir(&sub).unwrap();
        fs::write(dir.join("mesh.obj"),"mtllib materials/test.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 0 1\nvt 1 0\nusemtl test\nf 1/1 2/2 3/3\n").unwrap();
        fs::write(
            sub.join("test.mtl"),
            "newmtl test\nKd 0.5 1 1\nmap_Kd map.png\nPm 0.75\nPr 0.25\nnorm normal.png\n",
        )
        .unwrap();
        image::RgbImage::from_raw(1, 2, vec![0, 0, 0, 128, 255, 0])
            .unwrap()
            .save(sub.join("map.png"))
            .unwrap();
        image::RgbImage::from_pixel(1, 1, image::Rgb([255, 128, 255]))
            .save(sub.join("normal.png"))
            .unwrap();
        let tris = load(&dir.join("mesh.obj")).unwrap();
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(tris.len(), 1);
        let ray = Ray::new(Vec3::new(0.25, 0.5, 1.), Vec3::new(0., 0., -1.));
        let mut rec = HitRecord::default();
        assert!(tris[0].hit(&ray, 0., 2., &mut rec));
        assert_eq!([rec.u, rec.v], [0.5, 0.25]);
        assert!(rec.normal.y() > 0.7 && rec.normal.z() > 0.7);
        let (c, m, r) = tris[0]
            .surface
            .as_ref()
            .unwrap()
            .parameters([rec.u, rec.v], [0.; 2]);
        assert!((c.x() - 0.10793).abs() < 1e-5);
        assert_eq!(
            tris[0]
                .surface
                .as_ref()
                .unwrap()
                .parameters([0.; 2], [0.; 2])
                .0,
            c
        );
        assert_eq!((m, r), (0.75, 0.25));
        assert!(rec.mat.as_ref().unwrap().bsdf(&ray, &rec).is_some());
    }

    #[test]
    fn gltf_and_glb_nested_mirrored_transform_and_packed_channels() {
        let dir = fixture("gltf");
        let json = r#"{
            "asset":{"version":"2.0"},"scenes":[{"nodes":[0]}],
            "nodes":[{"children":[1],"translation":[3,0,0]},{"mesh":0,"scale":[-2,1,1]}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0,"TEXCOORD_0":1},"material":0}]}],
            "buffers":[{"byteLength":60}],
            "bufferViews":[{"buffer":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":24}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]},
                         {"bufferView":1,"componentType":5126,"count":3,"type":"VEC2"}],
            "images":[{"uri":"packed.png"}],"textures":[{"source":0}],
            "materials":[{"pbrMetallicRoughness":{"baseColorFactor":[0.5,1,1,1],"metallicFactor":0.5,
                "metallicRoughnessTexture":{"index":0}},"normalTexture":{"index":0,"scale":0.5}}]
        }"#;
        let bin: Vec<_> = [0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 1.]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        image::RgbImage::from_pixel(1, 1, image::Rgb([255, 128, 204]))
            .save(dir.join("packed.png"))
            .unwrap();
        fs::write(dir.join("data.bin"), &bin).unwrap();
        fs::write(
            dir.join("mesh.gltf"),
            json.replace(
                "\"byteLength\":60",
                "\"uri\":\"data.bin\",\"byteLength\":60",
            ),
        )
        .unwrap();
        let glb = gltf::binary::Glb {
            header: gltf::binary::Header {
                magic: *b"glTF",
                version: 2,
                length: 0,
            },
            json: json.as_bytes().into(),
            bin: Some(bin.into()),
        };
        fs::write(dir.join("mesh.glb"), glb.to_vec().unwrap()).unwrap();
        for name in ["mesh.gltf", "mesh.glb"] {
            let tris = load(&dir.join(name)).unwrap();
            assert_eq!(tris.len(), 1);
            let ray = Ray::new(Vec3::new(2.5, 0.25, 1.), Vec3::new(0., 0., -1.));
            let mut rec = HitRecord::default();
            assert!(tris[0].hit(&ray, 0., 2., &mut rec));
            assert!(rec.front_face && rec.normal.x() < -0.6 && rec.normal.z() > 0.75);
            assert_eq!([rec.u, rec.v], [0.25, 0.25]);
            let (c, m, r) = tris[0]
                .surface
                .as_ref()
                .unwrap()
                .parameters([0.; 2], [0.; 2]);
            assert_eq!((c, m, r), (Color::new(0.5, 1., 1.), 0.4, 128. / 255.));
            assert!(rec.mat.as_ref().unwrap().bsdf(&ray, &rec).is_some());
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
