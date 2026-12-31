use crate::work;
use clap::{Parser, ValueEnum};
use std::{path::PathBuf, sync::OnceLock};

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
pub enum Integrator {
    Path,
    Mixture,
    Mis,
}

fn tolerance(value: &str) -> Result<f64, String> {
    value
        .parse::<f64>()
        .ok()
        .filter(|x| (0.0..=1.0).contains(x))
        .ok_or_else(|| "expected a relative error between 0 and 1".into())
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum Scene {
    Model,
    Cornell,
    Final,
    Sportcar,
    Ball,
    Bridge,
    EarthNight,
    GlassTower,
    GoldStripe,
}

impl Scene {
    pub fn renderer(self) -> fn() {
        match self {
            Self::Model => work::model::render,
            Self::Cornell => work::cornell::render,
            Self::Final => work::final_scene::render,
            Self::Sportcar => work::sportcar::render,
            Self::Ball => work::ball::render,
            Self::Bridge => work::bridge::render,
            Self::EarthNight => work::earth_night::render,
            Self::GlassTower => work::glass_tower::render,
            Self::GoldStripe => work::gold_stripe::render,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Preset {
    Preview,
    Low,
    Medium,
    High,
    Ultra,
    Final,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum Tonemap {
    Gamma,
    Aces,
}

fn finite(value: &str) -> Result<f64, String> {
    value
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or("expected a finite number".into())
}

#[derive(Parser, Debug)]
#[command(
    version,
    about = "Render a scene. Use --preset preview for a quick first frame."
)]
pub struct Config {
    /// Run the Cornell NEE compute shader (requires --features gpu).
    #[cfg(feature = "gpu")]
    #[arg(long, conflicts_with_all=["model","environment","checkpoint","adaptive","integrator"])]
    pub gpu: bool,
    /// Samples per progressive pass; zero selects automatic batching.
    #[arg(long, default_value_t = 0)]
    pub batch: u32,
    /// Atomically save the linear accumulation after each pass.
    #[arg(long)]
    pub checkpoint: Option<PathBuf>,
    /// Continue from --checkpoint up to the specified total sample count.
    #[arg(long, requires = "checkpoint")]
    pub resume: bool,
    /// Show each completed pass in a window.
    #[arg(long)]
    pub preview: bool,
    /// Filter the final linear output using oidnDenoise from PATH.
    #[arg(long)]
    pub denoise: bool,
    /// Load an OBJ, glTF or GLB instead of a built-in scene.
    #[arg(long)]
    pub model: Option<PathBuf>,
    /// Latitude-longitude HDR/EXR sky map.
    #[arg(long)]
    pub environment: Option<PathBuf>,
    #[arg(long, default_value_t=0., value_parser=finite,allow_negative_numbers=true)]
    pub env_rotation: f64,
    /// Environment gain in stops.
    #[arg(long, default_value_t=0., value_parser=finite,allow_negative_numbers=true)]
    pub env_ev: f64,
    #[arg(long, default_value_t=0., value_parser=finite,allow_negative_numbers=true)]
    pub exposure: f64,
    #[arg(long, value_enum, default_value = "gamma")]
    pub tonemap: Tonemap,
    #[arg(long, value_enum, default_value = "mis")]
    pub integrator: Integrator,
    /// First bounce eligible for Russian roulette; zero disables it.
    #[arg(long, default_value_t = 5)]
    pub rr_depth: u32,
    /// Relative per-channel error target (0 disables early stopping).
    #[arg(long, default_value_t = 0.0, value_parser = tolerance)]
    pub adaptive: f64,
    #[arg(long, default_value_t = 32, value_parser = clap::value_parser!(u32).range(2..))]
    pub min_samples: u32,
    #[arg(long, value_enum, default_value = "final")]
    pub scene: Scene,
    /// Explicit width, samples and depth override the preset.
    #[arg(long, value_enum)]
    preset: Option<Preset>,
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=16384))]
    pub width: Option<u32>,
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
    pub samples: Option<u32>,
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=128))]
    pub depth: Option<u32>,
    #[arg(long, default_value_t = 42)]
    pub seed: u64,
    #[arg(long, short)]
    pub output: Option<PathBuf>,
}

impl Config {
    fn resolved(mut self) -> Self {
        if self.model.is_some() {
            self.scene = Scene::Model;
        } else if matches!(self.scene, Scene::Model) {
            use clap::CommandFactory;
            Self::command()
                .error(
                    clap::error::ErrorKind::MissingRequiredArgument,
                    "--scene model needs --model PATH",
                )
                .exit();
        }
        let (width, samples, depth) = match self.preset {
            None => return self,
            Some(Preset::Preview) => (640, 16, 5),
            Some(Preset::Low) => (960, 32, 8),
            Some(Preset::Medium) => (1280, 128, 12),
            Some(Preset::High) => (1920, 256, 20),
            Some(Preset::Ultra) => (3840, 800, 30),
            Some(Preset::Final) => (5760, 800, 20),
        };
        self.width.get_or_insert(width);
        self.samples.get_or_insert(samples);
        self.depth.get_or_insert(depth);
        self
    }
}

static CONFIG: OnceLock<Config> = OnceLock::new();

pub fn init() -> &'static Config {
    CONFIG.get_or_init(|| Config::parse().resolved())
}

pub fn get() -> &'static Config {
    CONFIG.get_or_init(|| Config::parse_from(["raytracer"]).resolved())
}

#[test]
fn explicit_settings_win() {
    let cfg = Config::parse_from(["rt", "--width", "25", "--preset", "preview"]).resolved();
    assert_eq!(
        (cfg.width, cfg.samples, cfg.depth),
        (Some(25), Some(16), Some(5))
    );
    for arg in ["--samples", "--width", "--depth"] {
        assert!(Config::try_parse_from(["rt", arg, "0"]).is_err());
    }
}
