//! Device placement on the shared canvas. All coordinates are normalised to `0.0..=1.0` so a
//! wave can travel from keyboard to mousepad to LED strip regardless of LED counts.

use crate::device::{DeviceId, DeviceInfo};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Clockwise rotation in degrees, multiples of 90.
    #[serde(default)]
    pub rotation: u16,
}

impl Placement {
    pub fn sanitized(self) -> Self {
        let f = |v: f32, d: f32| if v.is_finite() { v } else { d };
        let w = f(self.w, 0.2).clamp(0.01, 1.0);
        let h = f(self.h, 0.1).clamp(0.01, 1.0);
        Self {
            x: f(self.x, 0.0).clamp(0.0, 1.0 - w),
            y: f(self.y, 0.0).clamp(0.0, 1.0 - h),
            w,
            h,
            rotation: (self.rotation / 90 % 4) * 90,
        }
    }

    /// Map a local normalised point into canvas space.
    #[inline]
    pub fn map(&self, p: [f32; 2]) -> [f32; 2] {
        let [u, v] = match self.rotation {
            90 => [1.0 - p[1], p[0]],
            180 => [1.0 - p[0], 1.0 - p[1]],
            270 => [p[1], 1.0 - p[0]],
            _ => p,
        };
        [self.x + u * self.w, self.y + v * self.h]
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub placements: BTreeMap<DeviceId, Placement>,
}

impl Layout {
    /// Placement for a device, creating a sensible default (stacked rows) if it is new.
    pub fn placement_or_default(&mut self, info: &DeviceInfo) -> Placement {
        if let Some(p) = self.placements.get(&info.id) {
            return p.sanitized();
        }
        let n = self.placements.len();
        let p = Placement {
            x: 0.05,
            y: (0.05 + (n % 6) as f32 * 0.15).min(0.85),
            w: 0.9,
            h: 0.1,
            rotation: 0,
        };
        self.placements.insert(info.id.clone(), p);
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_maps_corners() {
        let p = Placement {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
            rotation: 90,
        };
        assert_eq!(p.map([0.0, 0.0]), [1.0, 0.0]);
        let p = Placement { rotation: 180, ..p };
        assert_eq!(p.map([0.0, 0.0]), [1.0, 1.0]);
    }

    #[test]
    fn sanitize_clamps_garbage() {
        let p = Placement {
            x: f32::NAN,
            y: 5.0,
            w: 3.0,
            h: -1.0,
            rotation: 135,
        }
        .sanitized();
        assert!(p.x.is_finite() && p.x >= 0.0);
        assert!(p.y + p.h <= 1.0 + f32::EPSILON);
        assert_eq!(p.w, 1.0);
        assert_eq!(p.rotation, 90);
    }
}
