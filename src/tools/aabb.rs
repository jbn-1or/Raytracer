#![allow(dead_code)]

use crate::tools::{interval::Interval, ray::Ray, vector3::Point3, vector3::Vec3};

/// 轴对齐包围盒（Axis-Aligned Bounding Box），由 x/y/z 三个区间的笛卡尔积定义
#[derive(Clone, Copy)]
pub struct Aabb {
    /// x 轴区间
    pub x: Interval,
    /// y 轴区间
    pub y: Interval,
    /// z 轴区间
    pub z: Interval,
}

impl Default for Aabb {
    fn default() -> Self {
        Self {
            x: Interval::EMPTY,
            y: Interval::EMPTY,
            z: Interval::EMPTY,
        }
    }
}

impl Aabb {
    /// 从三个轴区间直接构造 AABB，自动调用 `pad_to_minimums` 避免零厚度
    pub fn new(x: Interval, y: Interval, z: Interval) -> Self {
        let mut bbox = Self { x, y, z };
        bbox.pad_to_minimums();
        bbox
    }

    /// 从两个 AABB 构造一个能紧密包围二者的新 AABB，自动调用 `pad_to_minimums`
    pub fn new_with_boxes(box0: &Self, box1: &Self) -> Self {
        let mut bbox = Self {
            x: Interval::from_intervals(box0.x, box1.x),
            y: Interval::from_intervals(box0.y, box1.y),
            z: Interval::from_intervals(box0.z, box1.z),
        };
        bbox.pad_to_minimums();
        bbox
    }

    /// 以 a、b 为对角顶点构造 AABB，自动处理大小顺序并调用 `pad_to_minimums`
    pub fn new_with_points(a: Point3, b: Point3) -> Self {
        let intervalx: Interval = if a[0] > b[0] {
            Interval::new(b[0], a[0])
        } else {
            Interval::new(a[0], b[0])
        };
        let intervaly: Interval = if a[1] > b[1] {
            Interval::new(b[1], a[1])
        } else {
            Interval::new(a[1], b[1])
        };
        let intervalz: Interval = if a[2] > b[2] {
            Interval::new(b[2], a[2])
        } else {
            Interval::new(a[2], b[2])
        };

        let mut bbox = Self {
            x: intervalx,
            y: intervaly,
            z: intervalz,
        };
        bbox.pad_to_minimums();
        bbox
    }

    /// 调整 AABB，确保每个维度至少有一定厚度，避免零尺寸导致的数值问题
    fn pad_to_minimums(&mut self) {
        let delta = 0.0001;
        if self.x.size() < delta {
            self.x = self.x.expand(delta);
        }
        if self.y.size() < delta {
            self.y = self.y.expand(delta);
        }
        if self.z.size() < delta {
            self.z = self.z.expand(delta);
        }
    }

    /// 返回指定轴的区间：0→x, 1→y, 2→z
    pub fn axis_interval(&self, n: usize) -> Interval {
        if n == 1 {
            self.y
        } else if n == 2 {
            self.z
        } else {
            self.x
        }
    }

    /// 返回最长轴的索引：0→x, 1→y, 2→z
    pub fn longest_axis(&self) -> usize {
        if self.x.size() > self.y.size() {
            if self.x.size() > self.z.size() { 0 } else { 2 }
        } else if self.y.size() > self.z.size() {
            1
        } else {
            2
        }
    }

    /// 使用平板法检测光线是否与 AABB 相交
    pub fn hit(&self, r: &Ray, ray_t: Interval) -> bool {
        self.entry(r, ray_t).is_some()
    }

    pub(super) fn half_area(&self) -> f64 {
        let (x, y, z) = (self.x.size(), self.y.size(), self.z.size());
        x * y + y * z + z * x
    }

    #[inline]
    pub(super) fn entry(&self, r: &Ray, mut ray_t: Interval) -> Option<f64> {
        if ray_t.min > ray_t.max {
            return None;
        }
        let ray_orig = r.origin();
        let ray_dir = r.direction();

        for axis in 0..3 {
            let ax = self.axis_interval(axis);
            if ax.min > ax.max {
                return None;
            }
            let d = ray_dir[axis];
            if d == 0.0 {
                if !ax.contains(ray_orig[axis]) {
                    return None;
                }
                continue;
            }

            let t0 = (ax.min - ray_orig[axis]) / d;
            let t1 = (ax.max - ray_orig[axis]) / d;
            ray_t.min = ray_t.min.max(t0.min(t1));
            ray_t.max = ray_t.max.min(t0.max(t1));
            // 保留擦过边界的候选交点，由物体自身判断是否命中。
            if ray_t.max < ray_t.min {
                return None;
            }
        }
        Some(ray_t.min)
    }

    /// 空包围盒常量（所有轴区间为空）
    pub const EMPTY: Self = Self {
        x: Interval::EMPTY,
        y: Interval::EMPTY,
        z: Interval::EMPTY,
    };

    /// 全空间包围盒常量（所有轴区间为全空间）
    pub const UNIVERSE: Self = Self {
        x: Interval::UNIVERSE,
        y: Interval::UNIVERSE,
        z: Interval::UNIVERSE,
    };
}

impl std::ops::Add<Vec3> for Aabb {
    type Output = Aabb;

    /// 将包围盒整体平移 offset，返回新包围盒
    fn add(self, offset: Vec3) -> Aabb {
        Aabb::new(
            self.x + offset.x(),
            self.y + offset.y(),
            self.z + offset.z(),
        )
    }
}

impl std::ops::Add<Aabb> for Vec3 {
    type Output = Aabb;

    /// Vec3 + Aabb，交换律，委托给 Aabb + Vec3
    fn add(self, bbox: Aabb) -> Aabb {
        bbox + self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_and_grazing_rays() {
        let bbox = Aabb::new_with_points(Point3::zero(), Point3::new(1.0, 1.0, 1.0));
        let range = Interval::new(0.0, 5.0);
        for dx in [0.0, -0.0] {
            for x in [-0.1, 0.0, 0.5, 1.0, 1.1] {
                let ray = Ray::new(Point3::new(x, 0.5, 2.0), Vec3::new(dx, 0.0, -1.0));
                assert_eq!(bbox.hit(&ray, range), (0.0..=1.0).contains(&x));
                assert!(!bbox.hit(&ray, Interval::new(0.0, 0.9)));
            }
        }
        let ray = Ray::new(Point3::new(-1.0, 0.0, 0.5), Vec3::new(1.0, 1.0, 0.0));
        assert!(bbox.hit(&ray, range));
        let diagonal = Ray::new(Point3::zero(), Vec3::new(1.0, 1.0, 1.0));
        assert!(!Aabb::EMPTY.hit(&diagonal, range));
    }
}
