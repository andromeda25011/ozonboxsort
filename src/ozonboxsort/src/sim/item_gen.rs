//! Item attribute generation (shape + scan calibration).
//! Probabilities follow `doc/specification.md` §0 and §2.4–2.5.

use super::params::{ShapeMix, SimParams};
use libobj::TovarShape;
use rand::Rng;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShapeKind {
    /// Plain box — the stand-in the preview falls back to when no real parcel
    /// is available yet.
    #[default]
    Korobka,
    SoftPack,
    Konvert,
    Cylinder,
    IrregularFilm,
    Rod,
    Round,
}

impl ShapeKind {
    pub fn label(self) -> &'static str {
        match self {
            ShapeKind::Korobka => "box",
            ShapeKind::SoftPack => "soft",
            ShapeKind::Konvert => "envelope",
            ShapeKind::Cylinder => "cylinder",
            ShapeKind::IrregularFilm => "film",
            ShapeKind::Rod => "rod",
            ShapeKind::Round => "round",
        }
    }

    /// Base p_noread from geometry table §2.4 [Д].
    pub fn base_noread(self) -> f32 {
        match self {
            ShapeKind::Korobka => 0.005,
            ShapeKind::Konvert => 0.01,
            ShapeKind::Cylinder => 0.015,
            ShapeKind::Round | ShapeKind::Rod => 0.02,
            ShapeKind::IrregularFilm => 0.02,
            ShapeKind::SoftPack => 0.03,
        }
    }

    /// Extra class multipliers §0.2 [Д] on (singul, fall, noread).
    pub fn class_mult(self) -> (f32, f32, f32) {
        match self {
            ShapeKind::Korobka => (1.0, 1.0, 1.0),
            ShapeKind::SoftPack => (2.0, 1.0, 2.0),
            ShapeKind::Konvert => (1.0, 1.0, 1.0),
            ShapeKind::Cylinder => (1.0, 2.0, 1.0),
            ShapeKind::Round => (1.0, 2.0, 1.0),
            ShapeKind::IrregularFilm => (1.5, 1.0, 2.0),
            ShapeKind::Rod => (3.0, 2.5, 2.0),
        }
    }

    /// Closest [`TovarShape`] for object-trace / libobj calls.
    pub fn to_tovar_shape(self) -> TovarShape {
        match self {
            ShapeKind::Korobka => TovarShape::Korobka,
            ShapeKind::Konvert => TovarShape::Konvert,
            ShapeKind::Cylinder => TovarShape::Cylinder,
            ShapeKind::SoftPack | ShapeKind::IrregularFilm => TovarShape::Bundle,
            ShapeKind::Rod => TovarShape::Tubus,
            ShapeKind::Round => TovarShape::CanPack,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ItemAttrs {
    pub shape: ShapeKind,
    pub direction: u16,
    pub max_side_mm: f32,
    pub is_nonsort: bool,
    /// Damaged label at arrival (`bc_quality`) [Д].
    pub bad_barcode: bool,
    /// Recirculation attempts used (§2.6).
    pub retry_count: u8,
}

pub fn roll_shape(mix: &ShapeMix, rng: &mut impl Rng) -> ShapeKind {
    let total = (mix.korobka
        + mix.soft_pack
        + mix.konvert
        + mix.cylinder
        + mix.irregular_film
        + mix.rod
        + mix.round)
        .max(0.0001);
    let mut t = rng.gen::<f32>() * total;
    let steps = [
        (mix.korobka, ShapeKind::Korobka),
        (mix.soft_pack, ShapeKind::SoftPack),
        (mix.konvert, ShapeKind::Konvert),
        (mix.cylinder, ShapeKind::Cylinder),
        (mix.irregular_film, ShapeKind::IrregularFilm),
        (mix.rod, ShapeKind::Rod),
        (mix.round, ShapeKind::Round),
    ];
    for (w, kind) in steps {
        if t < w {
            return kind;
        }
        t -= w;
    }
    ShapeKind::Korobka
}

/// Precompute discrete Pareto CDF: weight ∝ (rank+1)^(-dir_pareto).
pub fn build_dir_cdf(params: &SimParams) -> (Vec<f32>, f32) {
    let n = params.num_directions.max(1) as usize;
    let alpha = params.dir_pareto.max(0.01);
    let mut cum = Vec::with_capacity(n);
    let mut sum = 0.0_f32;
    for r in 0..n {
        sum += (r as f32 + 1.0).powf(-alpha);
        cum.push(sum);
    }
    (cum, sum)
}

pub fn roll_direction_cdf(cdf: &[f32], sum: f32, rng: &mut impl Rng) -> u16 {
    if cdf.is_empty() {
        return 0;
    }
    let x = rng.gen::<f32>() * sum.max(0.0001);
    cdf.iter().position(|&c| x <= c).unwrap_or(cdf.len() - 1) as u16
}

/// Discrete Pareto ranks: weight ∝ (rank+1)^(-dir_pareto) [Д]/[У] 80/20.
#[cfg(test)]
pub fn roll_direction(params: &SimParams, rng: &mut impl Rng) -> u16 {
    let (cdf, sum) = build_dir_cdf(params);
    roll_direction_cdf(&cdf, sum, rng)
}

/// Effective no-read probability §2.4: base × class × damaged-label ×3.
/// `params.p_noread` scales the geometry table so Korobka tracks the config knob.
pub fn noread_probability(attrs: &ItemAttrs, params: &SimParams) -> f32 {
    let (_singul, _fall, noread_m) = attrs.shape.class_mult();
    let table_scale =
        params.p_noread.max(0.0) / ShapeKind::Korobka.base_noread().max(1e-6);
    let mut p = attrs.shape.base_noread() * noread_m * table_scale;
    if attrs.bad_barcode {
        p *= 3.0;
    }
    p.clamp(0.0, 0.95)
}

pub fn fall_probability(attrs: &ItemAttrs, params: &SimParams) -> f32 {
    let (_s, fall_m, _n) = attrs.shape.class_mult();
    (params.p_fall * fall_m).clamp(0.0, 0.5)
}

/// Singulator re-feed probability §2.3: base × shape singul multiplier.
pub fn singul_probability(attrs: &ItemAttrs, params: &SimParams) -> f32 {
    let (singul_m, _, _) = attrs.shape.class_mult();
    (params.p_singul_retry * singul_m).clamp(0.0, 0.95)
}

pub fn generate_item_attrs_cdf(
    params: &SimParams,
    dir_cdf: &[f32],
    dir_sum: f32,
    rng: &mut impl Rng,
) -> ItemAttrs {
    let shape = roll_shape(&params.shape_mix, rng);
    let direction = roll_direction_cdf(dir_cdf, dir_sum, rng);

    let max_side_mm = match shape {
        ShapeKind::Korobka => rng.gen_range(80.0..280.0),
        // Keep P(size>320) small (~2% of mix) so instant nonsort stays near 4%.
        ShapeKind::SoftPack => rng.gen_range(100.0..330.0),
        ShapeKind::Konvert => rng.gen_range(100.0..300.0),
        ShapeKind::Cylinder => rng.gen_range(60.0..250.0),
        ShapeKind::IrregularFilm => rng.gen_range(150.0..335.0),
        ShapeKind::Rod => rng.gen_range(40.0..200.0),
        ShapeKind::Round => rng.gen_range(80.0..280.0),
    };

    let bad_barcode = rng.gen::<f32>() < params.bc_quality;

    let is_nonsort = false; // §2.5: decided at Scanner junction, not at spawn.

    ItemAttrs {
        shape,
        direction,
        max_side_mm,
        is_nonsort,
        bad_barcode,
        retry_count: 0,
    }
}
/// Instant nonsort at scan gate (§2.5).
/// Aggregate base `p_nonsort` ≈ 4% includes size>320. Hard size gate is required
/// by [У]; residual among in-gauge items is calibrated assuming ~2% oversize share.
pub fn scan_nonsort_probability(attrs: &ItemAttrs, params: &SimParams) -> f32 {
    if attrs.max_side_mm > 320.0 {
        return 1.0;
    }
    let oversize_share = 0.02_f32;
    let p = params.p_nonsort.clamp(0.0, 1.0);
    ((p - oversize_share) / (1.0 - oversize_share).max(1e-3)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod item_gen_tests {
    use super::*;
    use crate::sim::params::SimParams;
    use rand::rngs::SmallRng;
    use rand::SeedableRng;

    #[test]
    fn attrs_and_pareto_smoke() {
        let params = SimParams::interactive();
        let mut rng = SmallRng::seed_from_u64(7);
        let (cdf, sum) = build_dir_cdf(&params);
        let a = generate_item_attrs_cdf(&params, &cdf, sum, &mut rng);
        assert!(a.direction < params.num_directions);
        let d = roll_direction(&params, &mut rng);
        assert!(d < params.num_directions);
    }
}
