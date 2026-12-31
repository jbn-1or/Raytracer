#![allow(unused_variables)]
#![allow(dead_code)]

// 常量
/// 无穷大，用于表示光线未与物体相交时的最大距离
pub const INFINITY: f64 = f64::INFINITY;
use std::cell::Cell;
use std::f64::consts::PI;

thread_local! { static STATE: Cell<u64> = Cell::new(rand::random()); }

// SplitMix64: decorrelate adjacent pixels before stepping the per-path stream.
fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

pub fn seed_scene(seed: u64) {
    STATE.set(mix(seed ^ 0x7363656e65));
}

pub fn seed_sample(seed: u64, i: u32, j: u32, sample: u32) {
    let pixel = (u64::from(j) << 32) | u64::from(i);
    STATE.set(mix(mix(pixel ^ mix(seed)) ^ u64::from(sample)));
}

// 工具函数
/// 将角度转换为弧度
/// # 参数`degrees`-角度值
#[inline]
pub fn degrees_to_radians(degrees: f64) -> f64 {
    degrees * PI / 180.0
}

/// 返回 [0,1) 范围内的随机实数
#[inline]
pub fn random_double() -> f64 {
    let next = STATE.get().wrapping_add(0x9e3779b97f4a7c15);
    STATE.set(next);
    (mix(next) >> 11) as f64 / (1_u64 << 53) as f64
}

/// 返回 [min,max) 范围内的随机实数
#[inline]
pub fn random_double_range(min: f64, max: f64) -> f64 {
    min + (max - min) * random_double()
}

#[inline]
pub fn random_int(min: u32, max: u32) -> u32 {
    random_double_range(min as f64, max as f64 + 1.0) as u32
}
