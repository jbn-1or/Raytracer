use std::process::Command;

#[cfg(feature = "gpu")]
#[test]
#[ignore = "requires a wgpu compute adapter"]
fn cornell_compute_matches_cpu() {
    let dir = tempfile::tempdir().unwrap();
    let frame = |gpu: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_raytracer"));
        if gpu {
            cmd.arg("--gpu");
        }
        let status = cmd
            .current_dir(dir.path())
            .args([
                "--scene",
                "cornell",
                "--width",
                "47",
                "--samples",
                "96",
                "--batch",
                "13",
                "--depth",
                "6",
                "--output",
                "frame.exr",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        image::open(dir.path().join("frame.exr"))
            .unwrap()
            .into_rgb32f()
    };
    let cpu = frame(false);
    let gpu = frame(true);
    assert_eq!(gpu.dimensions(), (47, 47));
    // Independent samplers: compare diffuse wall patches, excluding the emitter.
    for x in [0, 16, 32] {
        let mean = |img: &image::Rgb32FImage, c: usize| {
            let mut sum = 0.;
            for i in x..x + 15 {
                for j in 12..44 {
                    sum += img.get_pixel(i, j)[c];
                }
            }
            sum / 480.
        };
        for c in 0..3 {
            let (a, b) = (mean(&cpu, c), mean(&gpu, c));
            assert!(
                a > 0. && (a - b).abs() < 0.1 * a + 0.002,
                "{x} channel {c}: CPU {a}, GPU {b}"
            );
        }
    }
}

fn render_scene(scene: &str, threads: u32, seed: u64, options: &[&str]) -> image::RgbImage {
    let path = std::env::temp_dir().join(format!(
        "raytracer-{}-{threads}-{seed}.png",
        std::process::id()
    ));
    let result = Command::new(env!("CARGO_BIN_EXE_raytracer"))
        .env("RAYON_NUM_THREADS", threads.to_string())
        .args([
            "--scene",
            scene,
            "--preset",
            "preview",
            "--width",
            "48",
            "--samples",
            "4",
            "--seed",
        ])
        .arg(seed.to_string())
        .args(options)
        .arg("--output")
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let img = image::open(&path).unwrap().into_rgb8();
    std::fs::remove_file(path).unwrap();
    assert_eq!(img.width(), 48);
    assert!(img.pixels().any(|p| p != img.get_pixel(0, 0)));
    img
}

#[test]
fn sampling_is_independent_of_worker_count() {
    let first = render_scene("ball", 1, 42, &[]);
    assert_eq!(first, render_scene("ball", 4, 42, &[]));
    assert_ne!(first, render_scene("ball", 4, 43, &[]));
}

#[test]
fn area_lighting_modes() {
    for mode in ["path", "mixture", "mis"] {
        let img = render_scene("cornell", 2, 19, &["--integrator", mode, "--rr-depth", "0"]);
        let lit = img.rows().skip(12).flatten().filter(|p| p[0] > 0).count();
        assert!(lit > 20, "no diffuse lighting with {mode}");
    }
}

#[test]
#[ignore = "loads the full car mesh"]
fn final_scene_smoke() {
    assert_eq!(render_scene("final", 2, 7, &[]).height(), 27);
}

#[test]
fn floating_point_sky_reaches_the_camera() {
    let file = std::env::temp_dir().join(format!("rt-env-{}.exr", std::process::id()));
    let mesh = file.with_extension("obj");
    std::fs::write(&mesh, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    image::Rgb32FImage::from_pixel(8, 4, image::Rgb([4., 2., 1.]))
        .save(&file)
        .unwrap();
    let img = render_scene(
        "model",
        2,
        71,
        &[
            "--model",
            mesh.to_str().unwrap(),
            "--environment",
            file.to_str().unwrap(),
            "--env-rotation",
            "45",
            "--exposure=-3",
        ],
    );
    std::fs::remove_file(file).unwrap();
    std::fs::remove_file(mesh).unwrap();
    assert!(img.pixels().any(|p| p.0 == [181, 128, 90]));
}

#[test]
fn checkpoint_reproduces_linear_render() {
    let dir = tempfile::tempdir().unwrap();
    let run = |samples: &str, threads: &str, flags: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_raytracer"))
            .current_dir(dir.path())
            .env("RAYON_NUM_THREADS", threads)
            .args([
                "--scene",
                "cornell",
                "--width",
                "37",
                "--depth",
                "5",
                "--samples",
                samples,
                "--output",
                "frame.exr",
            ])
            .args(flags)
            .output()
            .unwrap()
    };
    let frame = || {
        image::open(dir.path().join("frame.exr"))
            .unwrap()
            .into_rgb32f()
    };
    assert!(
        run("3", "1", &["--batch", "2", "--checkpoint", "state"])
            .status
            .success()
    );
    assert!(
        !run(
            "9",
            "2",
            &["--checkpoint", "state", "--resume", "--seed", "12"]
        )
        .status
        .success()
    );
    assert!(
        run(
            "9",
            "3",
            &["--batch", "4", "--checkpoint", "state", "--resume"]
        )
        .status
        .success()
    );
    let resumed = frame();
    assert!(
        run("9", "1", &["--tonemap", "aces", "--exposure", "-2"])
            .status
            .success()
    );
    assert!(resumed.as_raw().iter().any(|v| *v > 1.));
    assert_eq!(resumed, frame());
}
