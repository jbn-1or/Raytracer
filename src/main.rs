mod book1;
mod book2;
mod config;
mod tools;
mod work;

fn main() {
    let cfg = config::init();
    #[cfg(feature = "gpu")]
    if cfg.gpu && !matches!(cfg.scene, config::Scene::Cornell) {
        eprintln!("GPU currently requires --scene cornell");
        std::process::exit(2);
    }
    tools::rtweekend::seed_scene(cfg.seed);
    let start = std::time::Instant::now();
    (cfg.scene.renderer())();
    eprintln!("Total: {:.3}s", start.elapsed().as_secs_f64());
}
