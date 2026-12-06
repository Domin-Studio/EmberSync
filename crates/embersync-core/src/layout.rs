//! Device placement on the shared canvas. All coordinates are normalised to `0.0..=1.0` so a
//! wave can travel from keyboard to mousepad to LED strip regardless of LED counts.

use crate::device::{DeviceId, DeviceInfo, DeviceKind};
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
    /// Placement for a device, creating a realistic default ([`default_placement`]) if it is new:
    /// the first free slot for its kind.
    pub fn placement_or_default(&mut self, info: &DeviceInfo) -> Placement {
        if let Some(p) = self.placements.get(&info.id) {
            return p.sanitized();
        }
        let taken = |p: &Placement| {
            self.placements
                .values()
                .any(|q| (q.x - p.x).abs() < 0.005 && (q.y - p.y).abs() < 0.005)
        };
        let p = (0..32)
            .map(|n| default_placement(info.kind, n))
            .find(|p| !taken(p))
            .unwrap_or_else(|| default_placement(info.kind, 0));
        self.placements.insert(info.id.clone(), p);
        p
    }

    /// A tidy layout for all devices: each gets its kind's slot, in the given order.
    pub fn arranged(devices: &[(DeviceId, DeviceKind)]) -> Vec<(DeviceId, Placement)> {
        let mut seen: std::collections::HashMap<DeviceKind, usize> = Default::default();
        devices
            .iter()
            .map(|(id, kind)| {
                let n = seen.entry(*kind).or_default();
                let p = default_placement(*kind, *n);
                *n += 1;
                (id.clone(), p)
            })
            .collect()
    }
}

/// Where the `n`-th device of a kind goes on a desk-like canvas (16:9 on screen): PC parts on the
/// right like a tower, keyboard front and centre, mouse to its right, audio on the left, strips
/// along the top. Later devices of the same kind step to the side.
pub fn default_placement(kind: DeviceKind, n: usize) -> Placement {
    use DeviceKind::*;
    // (x, y, w, h, rotation, step x, step y)
    let (x, y, w, h, rotation, dx, dy) = match kind {
        Motherboard => (0.70, 0.10, 0.20, 0.36, 0, -0.22, 0.0),
        Memory => (0.915, 0.12, 0.014, 0.20, 90, 0.019, 0.0),
        Gpu => (0.70, 0.52, 0.22, 0.08, 0, 0.0, 0.10),
        Cooler => (0.70, 0.66, 0.08, 0.14, 0, 0.09, 0.0),
        LedStrip => (0.05, 0.04, 0.58, 0.04, 0, 0.0, 0.06),
        Keyboard => (0.18, 0.70, 0.36, 0.14, 0, 0.0, -0.17),
        Mousepad => (0.56, 0.66, 0.13, 0.28, 0, 0.0, 0.0),
        Mouse => (0.605, 0.73, 0.035, 0.10, 0, 0.05, 0.0),
        Headset => (0.04, 0.50, 0.08, 0.18, 0, 0.0, -0.21),
        Microphone => (0.13, 0.46, 0.04, 0.16, 0, 0.05, 0.0),
        Controller => (0.04, 0.78, 0.10, 0.10, 0, 0.11, 0.0),
        Virtual | Other => (0.05, 0.14, 0.25, 0.07, 0, 0.0, 0.09),
    };
    Placement {
        x: x + dx * n as f32,
        y: y + dy * n as f32,
        w,
        h,
        rotation,
    }
    .sanitized()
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
    fn defaults_are_inside_the_canvas_and_do_not_collide() {
        use DeviceKind::*;
        let kinds = [
            Motherboard,
            Memory,
            Memory,
            Memory,
            Memory,
            Gpu,
            Keyboard,
            Mouse,
            Headset,
            Microphone,
            LedStrip,
            Cooler,
            Controller,
            Other,
        ];
        let devs: Vec<_> = kinds
            .iter()
            .enumerate()
            .map(|(i, k)| (DeviceId(format!("d{i}")), *k))
            .collect();
        let placed = Layout::arranged(&devs);
        for (_, p) in &placed {
            assert!(
                p.x >= 0.0 && p.y >= 0.0 && p.x + p.w <= 1.0 + 1e-6 && p.y + p.h <= 1.0 + 1e-6,
                "{p:?}"
            );
        }
        let overlap = |a: &Placement, b: &Placement| {
            a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
        };
        for i in 0..placed.len() {
            for j in i + 1..placed.len() {
                assert!(
                    !overlap(&placed[i].1, &placed[j].1),
                    "{:?} overlaps {:?}",
                    kinds[i],
                    kinds[j]
                );
            }
        }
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
