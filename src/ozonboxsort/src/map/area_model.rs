//! Analytical area scheme (`doc/AREA_MODEL.md`): closed-form m² prediction of the
//! demo layout from its parameters, without building the map.
//!
//! This is the second, independent path to the facility-area number. The first path
//! (`area.rs`, `AreaReport`) measures the placed map; this module predicts the same
//! zone breakdown by formula. The `analytical_scheme_matches_map` test keeps the two
//! in exact agreement, so the facility-area claim is cross-checked analytics ↔ simulation.


// Reporting code: consumed by the `bench` CLI, which does not exist under
// wasm32 — the browser build is the GUI alone. The module still compiles for
// every target so its tests run everywhere, so on wasm it is genuinely unused
// and says so here rather than being conditionally excluded, which would take
// its tests out of the browser build with it.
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
    /// Column the island lifts rise in.
    pub mezz_lift_x: i32,
    /// Column of the outbound spine.
    pub spine_x: i32,
}

/// West edge of island `i`'s chute block on the mezzanine.
fn mezz_block_x0(island: i32) -> i32 {
    crate::map::demo::SCAN_X + 5 + 2 * DEMO_SORTERS
        + island * crate::map::demo::MEZZ_BLOCK_PITCH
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

/// L belts in the pallet column, mirroring how `demo.rs` lays it out.
///
/// The column runs top-down: island rows take an M divert, and every other row
/// takes an L that also covers the row below it. Counting this in closed form is
/// fiddlier than replaying it, and replaying keeps the two definitions honest —
/// the moment the layout changes, `analytical_scheme_matches_map` fails loudly
/// instead of the schema quietly drifting.
fn pallet_column_l_belts(line_y0: i32, ship_y: i32, n_sorters: i32, pitch: i32) -> i32 {
    let is_island = |y: i32| (0..n_sorters).any(|i| line_y0 + i * pitch == y);
    let mut l = 0;
    let mut y = line_y0;
    while y < ship_y {
        if is_island(y) {
            y += 1; // M divert
        } else if !is_island(y + 1) && y + 1 < ship_y {
            l += 1;
            y += 2; // L covers this row and the next
        } else {
            y += 1; // M filler where an L would not fit
        }
    }
    l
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
            // The mezzanine sets the width now: ten chute blocks side by side,
            // east of the dispatch columns. `GATE_X + 6` no longer binds.
            width: 110,
            mezz_lift_x: crate::map::demo::SCAN_X + 5,
            spine_x: crate::map::demo::SPINE_X,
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
        // With the chutes on the mezzanine an island is just its scan line plus
        // the recirculation row above it, so islands sit three rows apart
        // instead of `C + 2`. The chute stack no longer sets the building's
        // height either — it sets the mezzanine's, and the ground floor below is
        // sized by the landing rows the blocks discharge onto, one per island.
        let pitch = crate::map::demo::LINE_PITCH;
        let mezz_bottom = crate::map::demo::MEZZ_Y0 + c + ns;

        // §2 building envelope.
        let y_last = self.line_y0 + (ns - 1) * pitch;
        let ship_y = y_last.max(mezz_bottom) + 4;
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
            // Mezzanine, per island: the gallery run on level 2 from the lift to
            // its block, five lift cells (three at the rise, two at the drop),
            // the feed lane down the block, the pickup column on to the landing
            // row, and the pallet run west from the palletizer to the spine.
            + (0..ns)
                .map(|i| {
                    let block_x0 = mezz_block_x0(i);
                    let gallery = block_x0 - (self.mezz_lift_x + 1);
                    let pickup = i + 1;
                    let pallet_run = (block_x0 + 1) - (self.spine_x + 1);
                    // +1 spine divert on the landing row, +1 belt between the
                    // down lift and the sealer.
                    gallery + 5 + c + pickup + pallet_run + 2
                })
                .sum::<i32>()
            // KTYa takeaway belts (§4.1): one L tile per pair of chute rows, 4 m² each.
            + ns * (c / 2) * 4
            + ns * c // pickup merge column
            // Pallet column `PALLET_X + 1`, from the first island row down to the
            // ship row: `N_s + 1` M diverts (one per island, plus the ship row)
            // and L belts filling the gaps between them, each spanning two rows.
            // A gap of `P - 1` rows below an island takes `(P - 1) / 2` L belts.
            + pallet_column_l_belts(self.line_y0, ship_y, ns, pitch) * 4
            + (ns + 1)
            + (manual_y - self.line_y0) // spine column (buffer row excluded)
            // spine → ship link: of the three columns between spine and ship
            // buffer, the middle one already belongs to the pallet column above,
            // so only two M cells are added here.
            + 2
            + (2 * (g - 1) + 1) // gate feed column
            + g * 4 // gate approach belts: L cells (§4.1), 4 m² each
            // Nonsort route to the manual hall and out of it, spelled out rather
            // than carried as a fitted constant: the run east from the trunk to
            // the hall's feed column, the feed and collector columns serving its
            // rows, and the run from the collector on to the spine.
            + {
                let scan_x = crate::map::demo::SCAN_X;
                let cols = crate::map::demo::MANUAL_COLS;
                let rows = crate::map::demo::MANUAL_ROWS;
                // Stops one short of the hall: `SCAN_X - 1` is the feed column,
                // counted below with the other one rather than as belt.
                let approach = (scan_x - 1) - (crate::map::demo::TRUNK_X_PUB + 1);
                let columns = 2 * rows;
                let exit = self.spine_x - (scan_x + cols) - 1;
                approach + columns + exit
            };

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
            // Manual sorting is a hall of workstations (§3б.1): ~22 people at
            // 6-8 m² each, laid out as a grid rather than the single cell this
            // used to assume.
            (
                Zone::Nonsort,
                crate::map::demo::MANUAL_COLS * crate::map::demo::MANUAL_ROWS,
            ),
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
