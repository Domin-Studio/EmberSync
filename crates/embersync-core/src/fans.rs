//! Fan control configuration. The elevated helper applies it; the BIOS stays in charge of any
//! fan left on [`FanMode::Bios`]. Safety limits (minimum duty per fan, emergency full speed,
//! restore on exit) are enforced in the helper and in `embersync_hw::superio`, not here.

use serde::{Deserialize, Serialize};

/// CPU temperature at which every controlled fan goes to 100 %, whatever its setting.
pub const EMERGENCY_C: f32 = 85.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum FanMode {
    /// The motherboard's own fan control (default).
    #[default]
    Bios,
    /// A constant duty.
    Fixed { percent: u8 },
    /// Duty from CPU temperature: points `(°C, %)`, linear between them, flat outside.
    Curve { points: Vec<(f32, u8)> },
}

/// Ready-made curves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Silent,
    Balanced,
    Performance,
}

impl Preset {
    pub const ALL: [Preset; 3] = [Preset::Silent, Preset::Balanced, Preset::Performance];

    pub fn label(self) -> &'static str {
        match self {
            Preset::Silent => "Silent",
            Preset::Balanced => "Balanced",
            Preset::Performance => "Performance",
        }
    }

    pub fn points(self) -> Vec<(f32, u8)> {
        match self {
            Preset::Silent => vec![(40.0, 30), (60.0, 45), (72.0, 70), (82.0, 100)],
            Preset::Balanced => vec![(35.0, 35), (55.0, 50), (68.0, 75), (78.0, 100)],
            Preset::Performance => vec![(30.0, 50), (50.0, 65), (62.0, 85), (72.0, 100)],
        }
    }

    pub fn matching(points: &[(f32, u8)]) -> Option<Preset> {
        Self::ALL.into_iter().find(|p| p.points() == points)
    }
}

impl FanMode {
    /// Target duty for a CPU temperature. `None` = leave the fan to the BIOS.
    /// With no temperature reading a curve runs at its highest point (fail safe, not quiet).
    pub fn duty_for(&self, cpu_c: Option<f32>) -> Option<u8> {
        match self {
            FanMode::Bios => None,
            FanMode::Fixed { percent } => Some((*percent).min(100)),
            FanMode::Curve { points } => {
                let max = points.iter().map(|p| p.1).max().unwrap_or(100).min(100);
                let Some(t) = cpu_c.filter(|t| t.is_finite()) else {
                    return Some(max);
                };
                let (first, last) = (points.first()?, points.last()?);
                if t <= first.0 {
                    return Some(first.1.min(100));
                }
                if t >= last.0 {
                    return Some(last.1.min(100));
                }
                let w = points.windows(2).find(|w| t >= w[0].0 && t <= w[1].0)?;
                let f = (t - w[0].0) / (w[1].0 - w[0].0).max(0.01);
                Some(
                    (w[0].1 as f32 + f * (w[1].1 as f32 - w[0].1 as f32))
                        .round()
                        .clamp(0.0, 100.0) as u8,
                )
            }
        }
    }

    /// Repair a mode loaded from disk: sorted, finite, 2..=8 points, duties ≤ 100.
    pub fn sanitized(self) -> Self {
        match self {
            FanMode::Fixed { percent } => FanMode::Fixed {
                percent: percent.min(100),
            },
            FanMode::Curve { points } => {
                let mut p: Vec<(f32, u8)> = points
                    .into_iter()
                    .filter(|(t, _)| t.is_finite())
                    .map(|(t, d)| (t.clamp(0.0, 110.0), d.min(100)))
                    .take(8)
                    .collect();
                p.sort_by(|a, b| a.0.total_cmp(&b.0));
                if p.len() < 2 {
                    FanMode::Curve {
                        points: Preset::Balanced.points(),
                    }
                } else {
                    FanMode::Curve { points: p }
                }
            }
            FanMode::Bios => FanMode::Bios,
        }
    }
}

/// One fan's setting as sent to the helper (`fan` = chip pin name, e.g. `CPUFAN`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FanSetting {
    pub fan: String,
    pub mode: FanMode,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_interpolates_and_clamps() {
        let m = FanMode::Curve {
            points: vec![(40.0, 30), (60.0, 50), (80.0, 100)],
        };
        assert_eq!(m.duty_for(Some(20.0)), Some(30));
        assert_eq!(m.duty_for(Some(50.0)), Some(40));
        assert_eq!(m.duty_for(Some(70.0)), Some(75));
        assert_eq!(m.duty_for(Some(95.0)), Some(100));
        assert_eq!(
            m.duty_for(None),
            Some(100),
            "no reading: highest point, not quiet"
        );
        assert_eq!(FanMode::Bios.duty_for(Some(50.0)), None);
        assert_eq!(FanMode::Fixed { percent: 250 }.duty_for(None), Some(100));
    }

    #[test]
    fn sanitize_repairs_garbage() {
        let m = FanMode::Curve {
            points: vec![(f32::NAN, 10), (70.0, 200), (30.0, 40)],
        }
        .sanitized();
        assert_eq!(
            m,
            FanMode::Curve {
                points: vec![(30.0, 40), (70.0, 100)]
            }
        );
        assert!(
            matches!(FanMode::Curve { points: vec![] }.sanitized(), FanMode::Curve { points } if points.len() == 4)
        );
    }

    #[test]
    fn presets_are_monotonic_and_end_at_full_speed() {
        for p in Preset::ALL {
            let pts = p.points();
            assert!(
                pts.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 <= w[1].1),
                "{p:?}"
            );
            assert_eq!(pts.last().unwrap().1, 100);
            assert_eq!(Preset::matching(&pts), Some(p));
        }
    }
}
