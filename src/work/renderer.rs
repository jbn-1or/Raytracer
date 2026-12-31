use super::{checkpoint, post};
use super::{integrator::radiance, pixel::Pixel};
use crate::tools::camera::Camera;
use crate::tools::color::Color;
use crate::tools::hittable::Hittable;
use crate::tools::ray::Ray;
use crate::tools::render_utils::{create_progress_bar, prepare_output_path};
use crate::tools::rtweekend::seed_sample;
use image::{Rgb32FImage, RgbImage};
use rayon::prelude::*;
use std::hash::{DefaultHasher, Hash, Hasher};

const TILE: u32 = 16;

fn identity(path: &std::path::Path) -> std::path::PathBuf {
    path.canonicalize().unwrap_or_else(|_| {
        let absolute = std::path::absolute(path).expect("Invalid output path");
        match (absolute.parent(), absolute.file_name()) {
            (Some(parent), Some(name)) => parent
                .canonicalize()
                .unwrap_or_else(|_| parent.to_owned())
                .join(name),
            _ => absolute,
        }
    })
}

fn fingerprint(cam: &Camera) -> u64 {
    let c = crate::config::get();
    let mut h = DefaultHasher::new();
    format!(
        "cpu-v1:{TILE}:{:?}:{:?}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
        c.scene,
        c.integrator,
        cam.image_width,
        cam.image_height(),
        cam.max_depth,
        c.seed,
        c.rr_depth,
        c.adaptive,
        c.min_samples,
        c.env_rotation,
        c.env_ev
    )
    .hash(&mut h);
    for path in [&c.model, &c.environment].into_iter().flatten() {
        path.hash(&mut h);
        if let Ok(m) = path.metadata() {
            m.len().hash(&mut h);
            m.modified().ok().hash(&mut h);
        }
    }
    h.finish()
}

fn linear_image(pixels: &[Pixel], w: u32, h: u32) -> Rgb32FImage {
    Rgb32FImage::from_fn(w, h, |x, y| {
        let tile = y / TILE * w.div_ceil(TILE) + x / TILE;
        let idx = tile * TILE * TILE + (y % TILE) * TILE + x % TILE;
        let c = pixels[idx as usize].mean;
        image::Rgb([c.x() as f32, c.y() as f32, c.z() as f32])
    })
}

pub(super) fn to_display(img: &Rgb32FImage) -> RgbImage {
    let cfg = crate::config::get();
    RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let [r, g, b] = img.get_pixel(x, y).0.map(f64::from);
        let mut p = image::Rgb([0; 3]);
        Color::write_color_gamma(display(Color::new(r, g, b), cfg), &mut p);
        p
    })
}

pub(super) fn finish(mut img: Rgb32FImage, path: &std::path::Path) {
    if crate::config::get().denoise {
        match post::denoise(&img) {
            Ok(filtered) => img = filtered,
            Err(e) => eprintln!("OIDN: {e}; saving unfiltered image"),
        }
    }
    if path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("exr"))
    {
        img.save(path)
    } else {
        to_display(&img).save(path)
    }
    .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    println!("Output image as {}", path.display());
}

pub(super) fn render(
    mut cam: Camera,
    world: &dyn Hittable,
    sky: fn(&Ray) -> Color,
    default_output: &str,
) {
    let config = crate::config::get();
    let env = config.environment.as_ref().map(|p| {
        super::environment::Environment::load(world, p, config.env_rotation, config.env_ev)
            .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    });
    let world = env.as_ref().map_or(world, |e| e as &dyn Hittable);
    cam.image_width = config.width.unwrap_or(cam.image_width);
    cam.samples_per_pixel = config.samples.unwrap_or(cam.samples_per_pixel);
    cam.max_depth = config.depth.unwrap_or(cam.max_depth);
    cam.initialize();

    let path = match &config.output {
        Some(path) => {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("Cannot create output directory");
            }
            path.clone()
        }
        None => prepare_output_path(default_output),
    };
    let output = identity(&path);
    for input in [&config.environment, &config.model, &config.checkpoint]
        .into_iter()
        .flatten()
    {
        assert_ne!(
            output,
            identity(input),
            "Output must differ from inputs and checkpoint"
        );
    }
    let width = cam.image_width;
    let height = cam.image_height();
    #[cfg(feature = "gpu")]
    if config.gpu {
        if let Err(e) = pollster::block_on(super::gpu::render(&cam, &path)) {
            eprintln!("wgpu: {e}");
            std::process::exit(1);
        }
        return;
    }
    let nx = width.div_ceil(TILE);
    let ny = height.div_ceil(TILE);
    let tile_len = (TILE * TILE) as usize;
    let mut pixels = vec![Pixel::default(); (nx * ny) as usize * tile_len];
    let key = fingerprint(&cam);
    let spp = cam.samples_per_pixel;
    if let Some(file) = &config.checkpoint {
        if config.resume {
            checkpoint::load(file, &mut pixels, key, spp).expect("Invalid checkpoint");
        } else if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent).expect("Cannot create checkpoint directory");
        }
    }
    let mut preview = config
        .preview
        .then(|| post::Preview::new(width, height).expect("Cannot open preview"));
    let batch = match config.batch {
        0 if config.preview => 1,
        0 if config.checkpoint.is_some() => 32,
        0 => spp,
        n => n,
    };
    let mut done = pixels.iter().map(|p| p.count).max().unwrap_or(0);
    let progress =
        create_progress_bar(u64::from(nx * ny) * u64::from((spp - done).div_ceil(batch)));
    while done < spp {
        done = done.saturating_add(batch).min(spp);
        let active = pixels
            .par_chunks_mut(tile_len)
            .enumerate()
            .map(|(tile, chunk)| {
                let x0 = (tile as u32 % nx) * TILE;
                let y0 = (tile as u32 / nx) * TILE;
                let mut active = false;
                for (k, pixel) in chunk.iter_mut().enumerate() {
                    let i = x0 + k as u32 % TILE;
                    let j = y0 + k as u32 / TILE;
                    if i >= width || j >= height {
                        continue;
                    }
                    while pixel.count < done
                        && !pixel.converged(config.min_samples, config.adaptive)
                    {
                        seed_sample(config.seed, i, j, pixel.count);
                        pixel.push(radiance(cam.get_ray(i, j), cam.max_depth, sky, world));
                    }
                    active |= !pixel.converged(config.min_samples, config.adaptive);
                }
                progress.inc(1);
                active
            })
            .reduce(|| false, |a, b| a || b);
        if let Some(file) = &config.checkpoint {
            checkpoint::save(file, &pixels, key).expect("Cannot save checkpoint");
        }
        if let Some(window) = &mut preview {
            window
                .show(&to_display(&linear_image(&pixels, width, height)), done)
                .expect("Preview failed");
        }
        if !active {
            break;
        }
    }
    progress.finish();
    finish(linear_image(&pixels, width, height), &path);
}

pub(super) fn display(color: Color, cfg: &crate::config::Config) -> Color {
    let linear = color * cfg.exposure.clamp(-64., 64.).exp2();
    match cfg.tonemap {
        crate::config::Tonemap::Gamma => linear,
        crate::config::Tonemap::Aces => {
            Color::new(aces(linear.x()), aces(linear.y()), aces(linear.z()))
        }
    }
}

fn aces(x: f64) -> f64 {
    let x = x.max(0.);
    ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0., 1.)
}

#[test]
fn highlights_roll_off() {
    assert_eq!(aces(-1.), 0.);
    assert!(aces(1.) < aces(4.) && aces(4.) < 1.);
}
