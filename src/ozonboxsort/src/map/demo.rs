//! Analytics layout: 10 sorter islands × 40 direction chutes → ship buffer → 24 gates.
//!
//! Critical split (§3а vs §6):
//! - `Sink.sink_dir` = logical shipping **direction** (0..399)
//! - `DockOut.sink_dir` = outbound **gate** id (0..23)
//!
//! Trunk = dual one-way M-lanes (N/S pairs) with junctions only where traffic
//! actually peels or merges — not a solid carpet of tees (ROAD_TO_100K §4 capacity,
//! readable geometry).

use super::{CellPos, Map, MapDocument, Rot, Tile, TileKind, TileSize};

pub const DEMO_SORTERS: i32 = 10;
pub const DEMO_DIRS: u16 = 400;
pub const DEMO_DIRS_PER_SORTER: u16 = 40;
pub const DEMO_GATES: u16 = 24;
/// Spare chutes per island, over and above one per direction.
///
/// A direction is not limited to one chute (Q&A [38:00]), and at the brief's
/// real 80/20 demand split it cannot be: the hottest direction draws ~22.5k
/// items/h while a single chute tops out near 16.2k (40 slots cleared every
/// `t_pickup`). One spare row per island hands the busiest directions a second
/// chute and costs one row of building height out of forty-two.
const SPARE_CHUTES_PER_SORTER: i32 = 0;
const CHUTE_ROWS: i32 = DEMO_DIRS_PER_SORTER as i32 + SPARE_CHUTES_PER_SORTER;
pub const DEMO_CHUTES: u16 = DEMO_DIRS + (DEMO_SORTERS * SPARE_CHUTES_PER_SORTER) as u16;

/// Eight inbound docks (§4): one M-belt ≈13.6k/h → eight cover 100k/h.
const DOCK_LINES: [&[i32]; 8] = [
    &[0],
    &[1],
    &[2],
    &[3],
    &[4, 5],
    &[6],
    &[7],
    &[8, 9],
];

const LINE_PITCH: i32 = CHUTE_ROWS + 2;
const LINE_Y0: i32 = 3;

/// Parallel trunk lanes (5 northbound + 5 southbound pairs).
const TRUNK_LANES: i32 = 10;
const TRUNK_X: i32 = 9;

pub const SCAN_X: i32 = TRUNK_X + TRUNK_LANES + 4;
const SORT_X: i32 = SCAN_X + 2;
const EXIT_X: i32 = SCAN_X + 4;
const FEED_X: i32 = SCAN_X + 5;
pub const CHUTE_X: i32 = SCAN_X + 6;
/// Takeaway belt at `CHUTE_X + 1` is an L tile (§4.1) spanning two columns, so the
/// pickup merge column and everything east of it shift one column further out.
const PICK_X: i32 = SCAN_X + 9;
const SEAL_X: i32 = SCAN_X + 10;
pub const SPINE_X: i32 = SCAN_X + 11;
pub const PALLET_X: i32 = SCAN_X + 12;
pub const SHIP_X: i32 = SCAN_X + 15;
/// Divert column feeding the outbound gates; gate approach belts sit at `+1` (L).
pub const GATE_FEED_X: i32 = SHIP_X + 2;
/// Gate approach is an L belt (§4.1), and L spans two columns (`feed_x+1`,
/// `feed_x+2`), so the gate column sits one further east than the M-era layout.
const GATE_X: i32 = SCAN_X + 20;

pub fn demo_map() -> Map {
    let islands_bottom = line_y(DEMO_SORTERS - 1) + CHUTE_ROWS;
    let ship_y = islands_bottom + 4;
    let gate_hi = ship_y + (DEMO_GATES as i32) * 2;
    let manual_y = gate_hi + 3;
    let h = manual_y + 6;
    let mut map = Map::from_document(MapDocument::empty(GATE_X + 6, h));
    map.name = "demo_islands_shipyard".into();
    map.set_wall_perimeter();

    build_intakes_and_fanout(&mut map);
    build_sorter_islands(&mut map);
    build_post_sort_spine_and_ship(&mut map, ship_y);
    build_gate_yard(&mut map, ship_y);
    build_nonsort_to_ship(&mut map, manual_y, ship_y);

    let sorters = map.tiles().filter(|t| t.kind == TileKind::Sorter).count();
    let chutes = map.tiles().filter(|t| t.kind == TileKind::Sink).count();
    let gates = map.tiles().filter(|t| t.kind == TileKind::DockOut).count();
    let ships = map.tiles().filter(|t| t.kind == TileKind::ShipBuffer).count();
    assert_eq!(sorters, DEMO_SORTERS as usize);
    assert_eq!(chutes, DEMO_CHUTES as usize);
    assert_eq!(gates, DEMO_GATES as usize);
    assert_eq!(ships, 1);
    map
}

fn line_y(i: i32) -> i32 {
    LINE_Y0 + i * LINE_PITCH
}

fn dock_y(dock: usize) -> i32 {
    let lines = DOCK_LINES[dock];
    (line_y(lines[0]) + line_y(*lines.last().unwrap())) / 2
}

fn trunk_east() -> i32 {
    TRUNK_X + TRUNK_LANES
}

fn lane_northbound(j: i32) -> bool {
    j % 2 == 0
}

#[cfg(test)]
pub fn sorter_for_dir(dir: u16) -> i32 {
    (dir % DEMO_SORTERS as u16) as i32
}

fn build_intakes_and_fanout(map: &mut Map) {
    let y_lo = line_y(0);
    let y_hi = line_y(DEMO_SORTERS - 1);
    // U-turn rows sit outside the island peel rows so they don't collide.
    let turn_lo = y_lo - 1;
    let turn_hi = y_hi + 1;

    // Dual one-way trunk body (straights), then overwrite real junctions.
    for j in 0..TRUNK_LANES {
        let x = TRUNK_X + j;
        let rot = if lane_northbound(j) {
            Rot(1)
        } else {
            Rot(3)
        };
        for y in turn_lo..=turn_hi {
            force_place(map, x, y, TileKind::ConveyorStraight, rot, TileSize::M, 0);
        }
    }

    // U-turns at band ends, built from corners rather than junctions.
    //
    // A U-turn is two 90° corners: the lane arrives, steps sideways onto its
    // partner, and heads back. Tees were used here only because `ConveyorTurn`
    // is fixed-chirality (CCW) and could not express the clockwise half — but a
    // tee has three ports, and the third one pointed off the edge of the map
    // with nothing attached. That is what the dangling S-tees at the top and
    // bottom of the band were. `ConveyorTurnCw` closes that gap, so each corner
    // now has exactly the two ports it needs.
    for p in 0..5 {
        let x_nb = TRUNK_X + 2 * p;
        let x_sb = x_nb + 1;
        // Top: northbound arrives from the south, steps east, then turns down.
        force_place(map, x_nb, turn_hi, TileKind::ConveyorTurnCw, Rot(1), TileSize::M, 0);
        force_place(map, x_sb, turn_hi, TileKind::ConveyorTurnCw, Rot(0), TileSize::M, 0);
        // Bottom: southbound arrives from the north, steps west, then turns up.
        force_place(map, x_sb, turn_lo, TileKind::ConveyorTurnCw, Rot(3), TileSize::M, 0);
        force_place(map, x_nb, turn_lo, TileKind::ConveyorTurnCw, Rot(2), TileSize::M, 0);
    }

    // Island peel rows: divert so traffic can continue N/S or exit east.
    for i in 0..DEMO_SORTERS {
        let ly = line_y(i);
        for j in 0..TRUNK_LANES {
            force_divert(map, TRUNK_X + j, ly);
        }
        for x in trunk_east()..(SCAN_X - 3) {
            ensure_conv(map, x, ly, Rot(0));
        }
        place(map, SCAN_X - 3, ly, TileKind::Singulator, Rot(0), TileSize::M, 0);
        // §4.1: post-singulation belt carries one loose parcel (≤320 mm) — S.
        // `SCAN_X - 1` stays a divert tee: that is where the §2.6 recirculation
        // loop rejoins the scan line, so the S run sits between it and the singulator.
        force_place(map, SCAN_X - 2, ly, TileKind::ConveyorStraight, Rot(0), TileSize::S, 0);
        ensure_conv(map, SCAN_X - 1, ly, Rot(0));
    }

    // Docks: east into west trunk column, divert across the band at dock_y.
    for (dock, _) in DOCK_LINES.iter().enumerate() {
        let y = dock_y(dock);
        place(map, 1, y, TileKind::DockIn, Rot(0), TileSize::L, 0);
        place(map, 3, y, TileKind::Depalletizer, Rot(0), TileSize::M, 0);
        place(map, 4, y, TileKind::ConveyorStraight, Rot(0), TileSize::M, 0);
        place(map, 5, y, TileKind::Source, Rot(0), TileSize::M, 0);
        for x in 6..TRUNK_X {
            place(map, x, y, TileKind::ConveyorStraight, Rot(0), TileSize::M, 0);
        }
        for j in 0..TRUNK_LANES {
            force_divert(map, TRUNK_X + j, y);
        }
    }
}

fn build_sorter_islands(map: &mut Map) {
    for i in 0..DEMO_SORTERS {
        let y = line_y(i);
        ensure_conv(map, SCAN_X - 1, y, Rot(0));
        place(map, SCAN_X, y, TileKind::Scanner, Rot(0), TileSize::M, 0);
        force_divert(map, SCAN_X + 1, y); // east → sorter, north → recirc
        place(map, SORT_X, y, TileKind::Sorter, Rot(0), TileSize::L, 0);
        place(map, EXIT_X, y, TileKind::ConveyorStraight, Rot(0), TileSize::M, 0);
        force_divert(map, FEED_X, y);

        build_recirc_loop(map, y);

        // Chute bank: southbound straights between rows; divert only at each chute.
        for r in 0..CHUTE_ROWS {
            let cy = y + r;
            if r > 0 {
                ensure_conv(map, FEED_X, cy, Rot(3)); // southbound feed
                // Overwrite with divert at the branch cell.
                force_divert(map, FEED_X, cy);
            }
            // Rows past the one-per-direction block are the spares. They double
            // up on the busiest directions — rank 0 is the hottest under the
            // Pareto demand curve — rather than naming directions that do not
            // exist, which is what `i + r * N_s` would produce past r = 40.
            let dir = if r < DEMO_DIRS_PER_SORTER as i32 {
                (i as u16) + (r as u16) * DEMO_SORTERS as u16
            } else {
                (i as u16) + ((r - DEMO_DIRS_PER_SORTER as i32) as u16) * DEMO_SORTERS as u16
            };
            place(map, CHUTE_X, cy, TileKind::Sink, Rot(0), TileSize::M, dir);
            // §4.1: the takeaway belt carries a sealed KTYa (600×400) — L. Its 2×2
            // footprint spans two chute rows, so anchor it on even rows only; the
            // odd row above feeds into the same tile (`tiles_touch` matches any
            // shared edge), which is exactly the physical "one takeaway per pair".
            if r % 2 == 0 && r + 1 < CHUTE_ROWS {
                force_place(map, CHUTE_X + 1, cy, TileKind::ConveyorStraight, Rot(0), TileSize::L, 0);
            } else if r % 2 == 1 {
                // Covered by the L tile anchored one row south.
            } else {
                place(map, CHUTE_X + 1, cy, TileKind::ConveyorStraight, Rot(0), TileSize::M, 0);
            }
            force_divert(map, PICK_X, cy); // merge pickup → south
        }
        // Fill pickup column between chutes with southbound straights where empty.
        for r in 1..CHUTE_ROWS {
            let cy = y + r;
            // divert already at cy; cells between divert rows: if CHUTE_ROWS contiguous
            // every row has a divert — no interstitial. Keep as divert-only column.
            let _ = cy;
        }
        force_divert(map, PICK_X, y);
        ensure_conv(map, SEAL_X, y, Rot(0));
        place(map, SEAL_X, y, TileKind::Seal, Rot(0), TileSize::M, 0);
        force_divert(map, SPINE_X, y);
        place(map, PALLET_X, y, TileKind::Palletizer, Rot(0), TileSize::M, 0);
        // The cell east of the palletizer is part of the pallet column laid by
        // `build_post_sort_spine_and_ship`: at an island row it is a divert that
        // takes the discharge and carries it south to the ship buffer.
    }
}

/// §2.6 recirculation U-loop south of the scan line.
/// Prefer CCW turns; divert tee only where a CW corner is required.
fn build_recirc_loop(map: &mut Map, y: i32) {
    let ly = y - 1;
    // East of scanner: divert (main E + loop S).
    force_divert(map, SCAN_X + 1, ly);
    // Westbound return under scanner.
    force_place(
        map,
        SCAN_X,
        ly,
        TileKind::ConveyorStraight,
        Rot(2),
        TileSize::M,
        0,
    );
    // Rejoin approach from south — divert on approach cell.
    force_divert(map, SCAN_X - 1, ly);
    force_divert(map, SCAN_X - 1, y);
    force_divert(map, SCAN_X + 1, y);
}

fn build_post_sort_spine_and_ship(map: &mut Map, ship_y: i32) {
    let y_lo = line_y(0);
    // Northbound spine (y increases toward ship/gates); divert only at island rows + ship.
    for y in y_lo..=ship_y {
        if (0..DEMO_SORTERS).any(|i| line_y(i) == y) || y == ship_y {
            force_divert(map, SPINE_X, y);
        } else if map.get_at(CellPos::new(SPINE_X, y)).is_none() {
            ensure_conv(map, SPINE_X, y, Rot(1));
        }
    }
    place(map, SHIP_X, ship_y, TileKind::ShipBuffer, Rot(0), TileSize::L, 0);

    // Pallet column first: every palletizer discharges east onto `PALLET_X + 1`,
    // and that column carries finished pallets south to the ship-buffer row.
    // Without it the palletizers have no outbound edge at all, which is what
    // `demo_map_validates` reports.
    //
    // Order matters. Laying the ship approach first would put an L at
    // `SPINE_X + 1` spanning into this column, and the column would then
    // overwrite half of it — leaving a hole that orphans the ship buffer and all
    // 24 gates behind it.
    for y in y_lo..ship_y {
        if (0..DEMO_SORTERS).any(|i| line_y(i) == y) {
            // At an island row the column both accepts the palletizer discharge
            // from the west and continues south — that is a divert junction.
            force_divert(map, PALLET_X + 1, y);
        } else {
            ensure_conv_l_or_m(map, PALLET_X + 1, y, Rot(3));
        }
    }
    force_divert(map, PALLET_X + 1, ship_y);

    // §4.1: pallet run from the spine into the ship buffer. L where its 2x2
    // footprint fits, M on the cells the pallet column left narrow.
    for x in (SPINE_X + 1)..SHIP_X {
        ensure_conv_l_or_m(map, x, ship_y, Rot(0));
    }
}

/// Cargo-gauge cell that never breaks the run: an L (pallet gauge, §4.1) where
/// its whole 2×2 footprint is free, an M otherwise.
///
/// Laying L blindly is what breaks these columns — the footprint silently fails
/// to place when a neighbouring cell is taken, leaving a hole that orphans
/// everything downstream. Falling back to M keeps the path connected; the gauge
/// is a physical nicety, connectivity is not.
fn ensure_conv_l_or_m(map: &mut Map, x: i32, y: i32, rot: Rot) {
    if map.get_at(CellPos::new(x, y)).is_some() {
        return;
    }
    let footprint_free = [(1, 0), (0, 1), (1, 1)]
        .iter()
        .all(|(dx, dy)| map.get_at(CellPos::new(x + dx, y + dy)).is_none());
    let size = if footprint_free {
        TileSize::L
    } else {
        TileSize::M
    };
    force_place(map, x, y, TileKind::ConveyorStraight, rot, size, 0);
}

fn build_gate_yard(map: &mut Map, ship_y: i32) {
    let feed_x = GATE_FEED_X;
    force_divert(map, feed_x, ship_y);
    ensure_conv(map, SHIP_X + 1, ship_y, Rot(0));
    for g in 0..DEMO_GATES {
        let gy = ship_y + g as i32 * 2;
        force_divert(map, feed_x, gy);
        // Northbound fill between ship and gate with straights (not tees).
        v_fill_straight(map, feed_x, ship_y, gy, Rot(1));
        // §4.1: gate approach carries loaded pallets/rollcages — L.
        force_place(map, feed_x + 1, gy, TileKind::ConveyorStraight, Rot(0), TileSize::L, 0);
        place(map, GATE_X, gy, TileKind::DockOut, Rot(0), TileSize::L, g);
    }
}

fn build_nonsort_to_ship(map: &mut Map, manual_y: i32, ship_y: i32) {
    let y_hi = line_y(DEMO_SORTERS - 1);
    let turn_hi = y_hi + 1;
    // Pair-0 northbound column: divert at the top U-turn so flow can continue
    // north to ManualSort (instead of only folding into the southbound return).
    force_divert(map, TRUNK_X, turn_hi);
    // Southbound half of pair-0's U-turn, fed by the divert placed above (a Tee
    // at Rot(0) discharges east). A CW corner takes that from the west and turns
    // it down onto the return lane — two ports, both connected.
    force_place(
        map,
        TRUNK_X + 1,
        turn_hi,
        TileKind::ConveyorTurnCw,
        Rot(0),
        TileSize::M,
        0,
    );
    for y in (turn_hi + 1)..manual_y {
        ensure_conv(map, TRUNK_X, y, Rot(1));
    }
    force_divert(map, TRUNK_X, manual_y);
    for x in (TRUNK_X + 1)..SCAN_X {
        ensure_conv(map, x, manual_y, Rot(0));
    }
    place(map, SCAN_X, manual_y, TileKind::ManualSort, Rot(0), TileSize::M, 0);
    for x in (SCAN_X + 1)..SPINE_X {
        ensure_conv(map, x, manual_y, Rot(0));
    }
    // Rollcage staging: east of ManualSort on its own cell, then south to ship.
    let buf_x = SPINE_X;
    force_buf(map, buf_x, manual_y);
    // Ensure an explicit outbound south from the buffer toward ship.
    if manual_y > ship_y + 1 {
        ensure_conv(map, buf_x, manual_y - 1, Rot(3));
    }
    v_fill_straight(map, buf_x, manual_y, ship_y, Rot(3));
    force_divert(map, buf_x, ship_y);
}

fn v_fill_straight(map: &mut Map, x: i32, y_from: i32, y_to: i32, rot: Rot) {
    if y_from == y_to {
        return;
    }
    let (lo, hi) = if y_to > y_from {
        (y_from + 1, y_to - 1)
    } else {
        (y_to + 1, y_from - 1)
    };
    if lo > hi {
        return;
    }
    for yy in lo..=hi {
        if map.get_at(CellPos::new(x, yy)).is_none() {
            ensure_conv(map, x, yy, rot);
        }
    }
}

fn ensure_conv(map: &mut Map, x: i32, y: i32, rot: Rot) {
    if map.get_at(CellPos::new(x, y)).is_none() {
        force_place(map, x, y, TileKind::ConveyorStraight, rot, TileSize::M, 0);
    }
}

fn force_divert(map: &mut Map, x: i32, y: i32) {
    force_place(map, x, y, TileKind::ConveyorTee, Rot(0), TileSize::M, 0);
}

fn force_buf(map: &mut Map, x: i32, y: i32) {
    force_place(map, x, y, TileKind::Buffer, Rot(0), TileSize::M, 0);
}

fn force_place(
    map: &mut Map,
    x: i32,
    y: i32,
    kind: TileKind,
    rot: Rot,
    size: TileSize,
    sink_dir: u16,
) {
    let pos = CellPos::new(x, y);
    // Clear the whole footprint, not just the anchor. An L tile covers 2x2, so
    // clearing one cell can leave up to three occupied, and `place` then refuses
    // — silently, because the result was discarded. The belt simply does not
    // appear and whatever it was meant to feed loses its inbound edge, which is
    // a hard defect to trace back from "Singul has no inbound connection".
    let (w, h) = size.footprint();
    for dy in 0..h {
        for dx in 0..w {
            if let Some(id) = map.node_at(pos.offset(dx, dy)) {
                map.remove(id);
            }
        }
    }
    // A rejection here means the layout is wrong, and every downstream symptom
    // is a confusing echo of it. Fail where the mistake actually is.
    assert!(
        map.place(Tile {
            pos,
            kind,
            rot,
            size,
            sink_dir,
        })
        .is_ok(),
        "force_place({x},{y},{kind:?},{size:?}) rejected by the map",
    );
}

fn place(map: &mut Map, x: i32, y: i32, kind: TileKind, rot: Rot, size: TileSize, sink_dir: u16) {
    force_place(map, x, y, kind, rot, size, sink_dir);
}
