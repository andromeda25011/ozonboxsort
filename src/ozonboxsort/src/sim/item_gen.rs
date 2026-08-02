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

    /// Bounding-box volume in m³ for a parcel whose longest side is `max_side_mm`.
    ///
    /// The other two sides are expressed as fractions of the longest one, per
    /// shape: a rod is long and thin, an envelope is wide and flat, a box is
    /// roughly cubic. These are the same proportions libobj draws.
    pub fn bounding_volume_m3(self, max_side_mm: f32) -> f32 {
        let l = (max_side_mm / 1000.0).max(1e-4);
        let (w_frac, h_frac) = match self {
            ShapeKind::Korobka => (0.72, 0.55),
            ShapeKind::SoftPack => (0.68, 0.30),
            // Flat by definition — thickness is a few per cent of the length.
            ShapeKind::Konvert => (0.70, 0.06),
            ShapeKind::Cylinder => (0.38, 0.38),
            ShapeKind::IrregularFilm => (0.65, 0.40),
            ShapeKind::Rod => (0.14, 0.14),
            ShapeKind::Round => (1.0, 1.0),
        };
        l * (l * w_frac) * (l * h_frac)
    }

    /// How much of its own bounding box the parcel really occupies.
    ///
    /// A sphere fills about half of the cube around it, a rod rather less once
    /// it is lying among others; a box fills nearly all of it. Multiplying the
    /// bounding volume by this is what stops soft and round goods from being
    /// counted as if they packed like cartons.
    pub fn packing_factor(self) -> f32 {
        match self {
            ShapeKind::Korobka => 0.95,
            // Compressible: a soft pack settles into gaps other goods leave.
            ShapeKind::SoftPack => 0.80,
            ShapeKind::Konvert => 0.90,
            ShapeKind::Cylinder => 0.72,
            ShapeKind::IrregularFilm => 0.70,
            ShapeKind::Rod => 0.55,
            ShapeKind::Round => 0.52,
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
    /// Mass, kg. Capped at 10 kg per parcel by the brief; the mean is taken at
    /// half the cap for want of a distribution (Q&A [48:58], "средняя масса —
    /// давайте условно возьмём просто в два раза меньше"). Drives KTYa closing
    /// alongside volume, since a box fills by whichever limit it reaches first.
    pub mass_kg: f32,
    /// Volume, m³ — what actually decides how many parcels fit in a KTYa.
    pub volume_m3: f32,
    /// High-value goods (phones and the like) that are kept off the autosorter
    /// and hand-sorted at a dedicated station: "никто его не кинет в коробку"
    /// (Q&A [61:33]). This is the concrete content of the brief's "тип
    /// содержимого" nonsort reason.
    pub high_value: bool,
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

    // Volume from the actual shape rather than a drawn number: the longest side
    // is known, and each shape has a characteristic way of filling the box
    // around it. A envelope of 300 mm is nothing like a cylinder of 300 mm, and
    // it is that difference which makes a KTYa hold a variable parcel count at a
    // near-constant volume (Q&A [37:09], [42:09]).
    let volume_m3 = shape.bounding_volume_m3(max_side_mm) * shape.packing_factor();
    // Mass follows volume at an assumed mean density, then takes the brief's cap.
    let mass_kg = (volume_m3 * params.parcel_density_kg_m3).min(params.max_parcel_mass_kg);
    let high_value = rng.gen::<f32>() < params.p_high_value;

    ItemAttrs {
        shape,
        direction,
        max_side_mm,
        is_nonsort,
        bad_barcode,
        retry_count: 0,
        mass_kg,
        volume_m3,
        high_value,
    }
}
/// Instant nonsort at scan gate (§2.5).
///
/// The 100k/h figure is the flow *inside the KTYa* arriving at this block: the
/// organisers place nonsort separation upstream, in the adjacent block where
/// KTYa and rollcages are split apart, so parcels that were never sortable do
/// not enter here at all (Q&A [15:26], "100 тысяч это без учёта нонсорт
/// товаров"). What remains is what this facility itself fails to sort: over
/// gauge, and — separately — the high-value goods that are deliberately kept
/// off the autosorter.
///
/// `p_nonsort` is therefore the residual among in-gauge parcels, not a share of
/// the inbound stream. Subtracting an "oversize share" from it, as the previous
/// calibration did, would double-count a population that is no longer present.
pub fn scan_nonsort_probability(attrs: &ItemAttrs, params: &SimParams) -> f32 {
    if attrs.max_side_mm > 320.0 {
        return 1.0;
    }
    // High-value goods are pulled off the line by policy, not by chance: a phone
    // is hand-sorted "бережно, с любовью" and never dropped into a chute
    // (Q&A [61:33]).
    if attrs.high_value {
        return 1.0;
    }
    params.p_nonsort.clamp(0.0, 1.0)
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

#[cfg(test)]
mod volume_calibration {
    use super::*;
    use crate::sim::params::SimParams;
    use rand::rngs::SmallRng;
    use rand::SeedableRng;

    /// A KTYa filled by geometry must land near the brief's ≈27 parcels.
    ///
    /// The count is now an outcome of shape volumes rather than a drawn number
    /// (Q&A [37:09]), so nothing keeps it near the briefed figure except the
    /// geometry itself. If a shape's proportions or the packing efficiency
    /// drift, this is where it shows — and the headline "≈27 per KTYa" quietly
    /// becoming 55 is exactly the kind of error that survives review otherwise.
    #[test]
    fn ktya_holds_about_27_parcels() {
        let params = SimParams::analytics();
        let mut rng = SmallRng::seed_from_u64(11);
        let (cdf, sum) = build_dir_cdf(&params);

        let mut boxes = 0u32;
        let mut parcels = 0u32;
        let mut heaviest = 0.0f32;
        for _ in 0..400 {
            let (mut v, mut m, mut n) = (0.0f32, 0.0f32, 0u32);
            loop {
                let a = generate_item_attrs_cdf(&params, &cdf, sum, &mut rng);
                // Fill the way the chute does: add the parcel, then ask whether
                // the box is now full. Asking "would it fit" beforehand is a
                // different rule, and having two of them is how they drift.
                v += a.volume_m3;
                m += a.mass_kg;
                n += 1;
                if params.ktya_is_full(v, m) {
                    break;
                }
            }
            heaviest = heaviest.max(m);
            parcels += n;
            boxes += 1;
        }
        let mean = parcels as f32 / boxes as f32;
        assert!(
            (18.0..38.0).contains(&mean),
            "mean KTYa fill {mean:.1} parcels, expected ≈27 (§3а.3)"
        );
        // The box must stay liftable: 30 kg is a hard limit on the equipment.
        assert!(
            heaviest <= params.max_ktya_mass_kg,
            "a KTYa reached {heaviest:.1} kg over the {} kg cap",
            params.max_ktya_mass_kg
        );
    }
}
