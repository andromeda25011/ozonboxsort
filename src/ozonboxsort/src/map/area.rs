//! Facility-area analytics: functional-zone m² breakdown from placed tiles.
//!
//! The rubric (Раздел 4.2) scores the computed centre area against a 20 000–24 000 m²
//! reference, awarding more for a compact-but-realistic layout. This module derives that
//! number from the map itself so it is never hand-waved.
//!
//! Scale assumption: one M-cell = 1×1 m (see `doc/sprite.md`: «тайл = 1×1 м», M ≈ 950 мм).
//! An L tile is 2×2 cells = 4 m²; S and M are 1 m².
//!
//! Only the native bench report prints these numbers, so under WASM the module
//! compiles unused. It is kept in the build rather than `#[cfg]`-ed out so the
//! analytical cross-check (`area_model.rs`) has its counterpart on every target.

#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use crate::map::{Map, TileKind};

/// Metres per grid cell side (M-tile). Assumption tied to `doc/sprite.md`.
pub const CELL_METERS: f32 = 1.0;
/// Area of one grid cell in m².
pub const CELL_M2: f32 = CELL_METERS * CELL_METERS;

/// Reference facility-area band from the task statement (m²).
pub const AREA_TARGET_LO: f32 = 20_000.0;
pub const AREA_TARGET_HI: f32 = 24_000.0;

/// Functional zone a tile kind belongs to (for the area breakdown).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Zone {
    Intake,
    Induction,
    Sorting,
    Chutes,
    Packing,
    Palletizing,
    ShipBuffer,
    Dispatch,
    Nonsort,
    Transport,
    Structure,
}

impl Zone {
    /// Report order (intake → dispatch, then transport/structure).
    pub const ORDER: [Zone; 11] = [
        Zone::Intake,
        Zone::Induction,
        Zone::Sorting,
        Zone::Chutes,
        Zone::Packing,
        Zone::Palletizing,
        Zone::ShipBuffer,
        Zone::Dispatch,
        Zone::Nonsort,
        Zone::Transport,
        Zone::Structure,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Zone::Intake => "intake (dock-in, depal)",
            Zone::Induction => "induction (source, singulator, scanner)",
            Zone::Sorting => "sorting (sorters)",
            Zone::Chutes => "chutes (400 direction sinks)",
            Zone::Packing => "packing (seal, buffer)",
            Zone::Palletizing => "palletizing",
            Zone::ShipBuffer => "ship buffer",
            Zone::Dispatch => "dispatch (24 gates)",
            Zone::Nonsort => "nonsort (manual)",
            Zone::Transport => "transport (conveyors)",
            Zone::Structure => "structure (walls)",
        }
    }
}

/// Map a tile kind to its functional zone.
pub fn zone_of(kind: TileKind) -> Zone {
    match kind {
        TileKind::DockIn | TileKind::Depalletizer => Zone::Intake,
        TileKind::Source | TileKind::Singulator | TileKind::Scanner => Zone::Induction,
        TileKind::Sorter => Zone::Sorting,
        // A lift is transport that happens to run vertically.
        TileKind::Lift => Zone::Transport,
        TileKind::Sink => Zone::Chutes,
        TileKind::Seal | TileKind::Buffer => Zone::Packing,
        TileKind::Palletizer => Zone::Palletizing,
        TileKind::ShipBuffer => Zone::ShipBuffer,
        TileKind::DockOut => Zone::Dispatch,
        TileKind::ManualSort => Zone::Nonsort,
        TileKind::ConveyorStraight | TileKind::ConveyorTurn | TileKind::ConveyorTurnCw
        | TileKind::ConveyorTee
        | TileKind::ConveyorTeeMerge | TileKind::ConveyorTeeSplit => {
            Zone::Transport
        }
        TileKind::Wall | TileKind::Floor => Zone::Structure,
    }
}

/// Computed facility-area report.
#[derive(Debug, Clone)]
pub struct AreaReport {
    pub width_cells: i32,
    pub height_cells: i32,
    /// Building envelope = bounding box × cell area (m²).
    pub envelope_m2: f32,
    /// Cells covered by any placed tile (equipment + conveyors + walls).
    pub placed_cells: i64,
    /// Free / aisle space = envelope − placed (m²).
    pub free_m2: f32,
    /// Process area = everything except walls/floor (equipment + conveyors) (m²).
    pub process_m2: f32,
    /// m² per zone, in `Zone::ORDER`.
    pub per_zone: Vec<(Zone, f32)>,
}

impl AreaReport {
    pub fn compute(map: &Map) -> Self {
        let mut per_zone: std::collections::HashMap<Zone, f32> = std::collections::HashMap::new();
        let mut placed_cells: i64 = 0;
        for tile in map.tiles() {
            let (fw, fh) = tile.size.footprint();
            let cells = (fw * fh) as i64;
            placed_cells += cells;
            let m2 = cells as f32 * CELL_M2;
            *per_zone.entry(zone_of(tile.kind)).or_insert(0.0) += m2;
        }
        // Building footprint, not floor area summed over storeys. A mezzanine
        // buys land by stacking: the plot is what the widest storey covers, and
        // a second level over the same plot costs nothing further in ground.
        // (It is not free overall — everything up there has to travel through a
        // lift, and the structure is dearer per m², which is where the economics
        // pick it up.)
        let envelope_m2 = map.bounds.width as f32 * map.bounds.height as f32 * CELL_M2;
        let free_m2 = (envelope_m2 - placed_cells as f32 * CELL_M2).max(0.0);
        let ordered: Vec<(Zone, f32)> = Zone::ORDER
            .iter()
            .map(|z| (*z, *per_zone.get(z).unwrap_or(&0.0)))
            .filter(|(_, m2)| *m2 > 0.0)
            .collect();
        let process_m2: f32 = ordered
            .iter()
            .filter(|(z, _)| *z != Zone::Structure)
            .map(|(_, m2)| *m2)
            .sum();
        Self {
            width_cells: map.bounds.width,
            height_cells: map.bounds.height,
            envelope_m2,
            placed_cells,
            free_m2,
            process_m2,
            per_zone: ordered,
        }
    }

    /// Fraction of the envelope occupied by placed tiles [0..1].
    pub fn utilization(&self) -> f32 {
        if self.envelope_m2 <= 0.0 {
            0.0
        } else {
            (self.placed_cells as f32 * CELL_M2) / self.envelope_m2
        }
    }

    /// One-line verdict vs the 20 000–24 000 m² reference band.
    pub fn target_verdict(&self) -> &'static str {
        if self.envelope_m2 < AREA_TARGET_LO {
            "below reference band — more compact (scores higher)"
        } else if self.envelope_m2 <= AREA_TARGET_HI {
            "within reference band"
        } else {
            "above reference band"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::demo_map;

    #[test]
    fn demo_area_is_reported_and_sane() {
        let r = AreaReport::compute(&demo_map());
        // Envelope must be positive and match the demo bounds.
        assert!(r.envelope_m2 > 0.0);
        assert_eq!(r.width_cells * r.height_cells, (r.envelope_m2 / CELL_M2) as i32);
        // Placed area cannot exceed the envelope.
        assert!(r.placed_cells as f32 * CELL_M2 <= r.envelope_m2 + 1.0);
        // Utilization is a fraction.
        let u = r.utilization();
        assert!((0.0..=1.0).contains(&u));
        // The demo must have a sorting zone and dispatch gates.
        assert!(r.per_zone.iter().any(|(z, m)| *z == Zone::Sorting && *m > 0.0));
        assert!(r.per_zone.iter().any(|(z, m)| *z == Zone::Dispatch && *m > 0.0));
        // Zone areas sum to placed area.
        let zsum: f32 = r.per_zone.iter().map(|(_, m)| *m).sum();
        assert!((zsum - r.placed_cells as f32 * CELL_M2).abs() < 1.0);
    }
}
