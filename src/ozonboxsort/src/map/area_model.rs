//! Analytical area scheme (`doc/AREA_MODEL.md`): closed-form m² prediction of the
//! demo layout from its parameters, without building the map.
//!
//! This is the second, independent path to the facility-area number. The first path
//! (`area.rs`, `AreaReport`) measures the placed map; this module predicts the same
//! zone breakdown by formula. The `analytical_scheme_matches_map` test keeps the two
//! in exact agreement, so the facility-area claim is cross-checked analytics ↔ simulation.

#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use crate::map::area::{Zone, CELL_M2};
use crate::map::demo::{DEMO_DIRS_PER_SORTER, DEMO_GATES, DEMO_SORTERS};

/// Layout parameters the scheme is written in terms of (`doc/AREA_MODEL.md` §1).
#[derive(Debug, Clone, Copy)]
pub struct AreaScheme {
    /// Sorter islands (`N_s`).
    pub n_sorters: i32,
    /// Direction chutes per island (`C`).
    pub chutes_per_sorter: i32,
    /// Outbound gates (`G`).
    pub n_gates: i32,
    /// Inbound docks (`D`).
    pub n_docks: i32,
    /// Parallel trunk-band lanes (`K`, ROAD_TO_100K §4).
    pub trunk_lanes: i32,
    /// Top margin before the first line (`Y0`).
    pub line_y0: i32,
    /// Building width in cells (`W`, fixed layout columns).
    pub width: i32,
}

/// Analytical prediction: envelope, per-zone m², derived aggregates.
#[derive(Debug, Clone)]
pub struct AnalyticalArea {
    pub width_cells: i32,
    pub height_cells: i32,
    pub envelope_m2: f32,
    pub process_m2: f32,
    pub free_m2: f32,
    /// m² per zone, in `Zone::ORDER` (zero-area zones omitted).
    pub per_zone: Vec<(Zone, f32)>,
}

impl AreaScheme {
    /// Parameters of the built-in demo layout (`demo.rs` constants).
    pub fn demo() -> Self {
        Self {
            n_sorters: DEMO_SORTERS,
            chutes_per_sorter: DEMO_DIRS_PER_SORTER as i32,
            n_gates: DEMO_GATES as i32,
            n_docks: 8,
            trunk_lanes: 10,
            line_y0: 3,
            // GATE_X + 6 with TRUNK_LANES=10 → SCAN_X=23 → GATE_X=43 → width 49.
            // GATE_X gained three columns when the KTYa takeaway, palletizer outfeed
            // and gate approach became L belts (§4.1); each L spans two columns.
            width: 49,
        }
    }

    /// Evaluate the scheme (`doc/AREA_MODEL.md` §2–§5).
    pub fn compute(&self) -> AnalyticalArea {
        let (ns, c, g, d) = (
            self.n_sorters,
            self.chutes_per_sorter,
            self.n_gates,
            self.n_docks,
        );
        let k = self.trunk_lanes.max(1);
        let pitch = c + 2;

        // §2 building envelope.
        let y_last = self.line_y0 + (ns - 1) * pitch;
        let ship_y = y_last + c + 4;
        let gate_hi = ship_y + 2 * g;
        let manual_y = gate_hi + 3;
        let h = manual_y + 6;
        let w = self.width;

        // §4 transport decomposition (ROAD_TO_100K §4.5.3) + dual one-way trunk:
        // U-turn rows sit on turn_lo/turn_hi (±1 outside island span) → +2 rows × K lanes,
        // minus one cell absorbed into the pair-0 nonsort divert at turn_hi.
        let trunk = (manual_y - self.line_y0 + 1)
            + (k - 1) * (y_last - self.line_y0 + 1)
            + (k * 2 - 1);
        let transport = 4 * d // dock feed belts
            + 3 * ns // line approaches to singulator/scanner
            + trunk
            + 3 * ns // §2.6 recirculation loops
            + 2 * ns // island exit (scan tee + post-sorter belt)
            + ns * c // chute feed column
            // KTYa takeaway belts (§4.1): one L tile per pair of chute rows, 4 m² each.
            + ns * (c / 2) * 4
            + ns * c // pickup merge column
            + ns * 4 // palletizer outfeed: L cells (§4.1), 4 m² each
            + (manual_y - self.line_y0) // spine column (buffer row excluded)
            // spine → ship link (§4.1): the 3-column gap takes one L belt (4 m²,
            // two columns) plus one M cell closing the odd leftover column.
            + 4 + 1
            + (2 * (g - 1) + 1) // gate feed column
            + g * 4 // gate approach belts: L cells (§4.1), 4 m² each
            // nonsort row: east across band remainder + island corridor + after ManualSort.
            // Gained a column with the L-driven eastward shift of SPINE_X (§4.1).
            + (14 + (k - 1));

        // §3 equipment per zone.
        let zones = [
            (Zone::Intake, 5 * d),
            (Zone::Induction, d + 2 * ns),
            (Zone::Sorting, 4 * ns),
            (Zone::Chutes, ns * c),
            (Zone::Packing, ns + 1),
            (Zone::Palletizing, ns),
            (Zone::ShipBuffer, 4),
            (Zone::Dispatch, 4 * g),
            (Zone::Nonsort, 1),
            (Zone::Transport, transport),
            (Zone::Structure, 2 * (w + h) - 4),
        ];

        let per_zone: Vec<(Zone, f32)> = zones
            .iter()
            .map(|&(z, cells)| (z, cells as f32 * CELL_M2))
            .filter(|(_, m2)| *m2 > 0.0)
            .collect();
        let placed_m2: f32 = per_zone.iter().map(|(_, m2)| *m2).sum();
        let process_m2: f32 = per_zone
            .iter()
            .filter(|(z, _)| *z != Zone::Structure)
            .map(|(_, m2)| *m2)
            .sum();
        let envelope_m2 = w as f32 * h as f32 * CELL_M2;

        AnalyticalArea {
            width_cells: w,
            height_cells: h,
            envelope_m2,
            process_m2,
            free_m2: (envelope_m2 - placed_m2).max(0.0),
            per_zone,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::area::AreaReport;
    use crate::map::demo_map;

    /// The analytical scheme must agree with the measured map exactly, per zone.
    #[test]
    fn analytical_scheme_matches_map() {
        let predicted = AreaScheme::demo().compute();
        let actual = AreaReport::compute(&demo_map());

        assert_eq!(predicted.width_cells, actual.width_cells, "width");
        assert_eq!(predicted.height_cells, actual.height_cells, "height");
        assert_eq!(predicted.envelope_m2, actual.envelope_m2, "envelope");

        for (zone, want) in &predicted.per_zone {
            let got = actual
                .per_zone
                .iter()
                .find(|(z, _)| z == zone)
                .map(|(_, m2)| *m2)
                .unwrap_or(0.0);
            assert_eq!(*want, got, "zone {:?}: analytical {} vs map {}", zone, want, got);
        }
        // No zone present on the map but missing from the scheme.
        for (zone, m2) in &actual.per_zone {
            assert!(
                predicted.per_zone.iter().any(|(z, _)| z == zone),
                "zone {:?} ({} m²) on map but absent from scheme",
                zone,
                m2
            );
        }

        assert_eq!(predicted.process_m2, actual.process_m2, "process");
        assert_eq!(predicted.free_m2, actual.free_m2, "free");
    }
}
