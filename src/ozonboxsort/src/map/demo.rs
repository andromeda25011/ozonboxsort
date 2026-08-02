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


/// Top row of the mezzanine chute blocks. All ten start here, side by side.
pub const MEZZ_Y0: i32 = 3;

/// West edge of the mezzanine chute blocks.
///

/// Row spacing of islands on the ground floor.
///
/// With the chutes upstairs an island is just its scan line — scanner, sorter,
/// exit, lift — plus the recirculation loop one row above it. Three rows apart
/// is enough, against the forty-two the chute stack used to force.
pub const LINE_PITCH: i32 = 3;
const LINE_Y0: i32 = 3;

/// Parallel trunk lanes (5 northbound + 5 southbound pairs).
const TRUNK_LANES: i32 = 10;
const TRUNK_X: i32 = 9;
/// Exposed for the analytical area scheme, which counts the nonsort route.
pub const TRUNK_X_PUB: i32 = TRUNK_X;

pub const SCAN_X: i32 = TRUNK_X + TRUNK_LANES + 4;
const SORT_X: i32 = SCAN_X + 2;
const EXIT_X: i32 = SCAN_X + 4;
const FEED_X: i32 = SCAN_X + 5;
pub const SPINE_X: i32 = SCAN_X + 11;
pub const PALLET_X: i32 = SCAN_X + 12;
pub const SHIP_X: i32 = SCAN_X + 15;
/// Divert column feeding the outbound gates; gate approach belts sit at `+1` (L).
pub const GATE_FEED_X: i32 = SHIP_X + 2;
/// Gate approach is an L belt (§4.1), and L spans two columns (`feed_x+1`,
/// `feed_x+2`), so the gate column sits one further east than the M-era layout.
const GATE_X: i32 = SCAN_X + 20;

pub fn demo_map() -> Map {
    // The mezzanine sets the envelope now. Its chute blocks run the full
    // `CHUTE_ROWS` down from the first island row and span all ten islands
    // across, so the building has to cover them even though the ground floor
    // beneath is mostly aisle.
    // Below the islands, below the mezzanine blocks, and below the landing rows
    // those blocks discharge onto — one per island, so they run `DEMO_SORTERS`
    // rows past the bottom of the chute stack.
    // Below the islands and below every mezzanine landing row.
    let last = mezz_slot(DEMO_SORTERS - 1);
    let islands_bottom = line_y(DEMO_SORTERS - 1).max(last.land_y) + 1;
    let ship_y = islands_bottom + 4;
    let gate_hi = ship_y + (DEMO_GATES as i32) * 2;
    let manual_y = gate_hi + 3;
    let h = manual_y + 6;
    let mezz_east = last.block_x0 + MEZZ_BLOCK_PITCH;
    let w = (GATE_X + 6).max(mezz_east + 2);
    let mut map = Map::from_document(MapDocument::empty(w, h));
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
        // The lift and the run out to it are laid by `build_chutes_on_mezzanine`,
        // which knows where this island's block is.

        build_recirc_loop(map, y);

        build_chutes_on_mezzanine(map, i, y);
        // Fill pickup column between chutes with southbound straights where empty.
        for r in 1..CHUTE_ROWS {
            let cy = y + r;
            // divert already at cy; cells between divert rows: if CHUTE_ROWS contiguous
            // every row has a divert — no interstitial. Keep as divert-only column.
            let _ = cy;
        }
        // Sealing and palletizing happen on the mezzanine landing row instead —
        // see `build_chutes_on_mezzanine`. The island row on the ground floor is
        // now only the scan line: singulator, scanner, sorter, lift.
    }
}
/// Mezzanine geometry for one island, as an explicit table.
///
/// Ten islands sharing a grid need every column and row spelled out, because
/// each shared one is a path between islands that should not exist. Deriving
/// them ad hoc is what produced a run of collisions: a distribution row shared
/// by all ten let island 0 reach island 1's chutes; a drop column laid in the
/// lift column cut the feed of every island below it; a distribution run along
/// the island row erased 45 chutes it crossed.
#[derive(Clone, Copy)]
struct MezzSlot {
    /// Column of the lift up from the sorter, shared — the lifts sit on their
    /// own island rows, so sharing a column costs nothing.
    lift_x: i32,
    /// West edge of the chute block: feed lane, chute, L takeaway, pickup.
    block_x0: i32,
    /// Ground-floor row the sealed boxes land on, seal and palletize along.
    land_y: i32,
}

/// Columns spanned by one chute block, plus the gap that keeps blocks apart.
pub const MEZZ_BLOCK_PITCH: i32 = 6;

fn mezz_slot(island: i32) -> MezzSlot {
    MezzSlot {
        // All lifts share one column, immediately after the sorters and west of
        // every dispatch column. They stand on their own island rows, so the
        // column costs nothing, and rising here means the eastward run to the
        // block happens upstairs, clear of the spine and pallet columns.
        lift_x: FEED_X,
        // East of the lift column with room to spare: a block starting inside
        // that span would swallow the lifts beneath it.
        block_x0: FEED_X + 2 * DEMO_SORTERS + island * MEZZ_BLOCK_PITCH,
        land_y: MEZZ_Y0 + CHUTE_ROWS + island,
    }
}

/// One island's chutes, on the mezzanine.
///
/// On the ground floor an island's forty chutes stacked into forty rows and ten
/// islands stacked into a 482-row corridor — the chutes, not the machines, are
/// what made the building long. Upstairs they lie across the width instead.
///
/// Each island has its own lift, drop column and landing row, so the ten streams
/// are parallel by construction. That is the difference from the chute banks
/// tried on the ground floor, which hung several banks off one scan line and
/// made every parcel traverse the banks before its own: 29572 -> 15349 -> 11023
/// sorted/h for one, two and four banks.
fn build_chutes_on_mezzanine(map: &mut Map, island: i32, y: i32) {
    let s = mezz_slot(island);

    // Rise immediately after the sorter, then travel east *on the mezzanine* to
    // this island's block. The ground floor cannot carry that run: the spine
    // column crosses it, and a tee on that crossing joins the island's stream to
    // the dispatch yard — from there it reaches another island's block, and
    // sorter 0 can deliver to direction 1's chutes.
    //
    // The upper floor has no such columns, so each island's run stays its own.
    // Ground floor: east along the island's own row to its lift column. The
    // other islands' lifts sit in their own columns *on their own rows*, so this
    // run passes through empty floor and joins nothing.
    for x in (EXIT_X + 1)..s.lift_x {
        ensure_conv(map, x, y, Rot(0));
    }
    force_place(map, s.lift_x, y, TileKind::Lift, Rot(0), TileSize::M, 0);
    force_place_at(map, s.lift_x, y, 1, TileKind::Lift, Rot(0), TileSize::M, 0);
    // Level 2 is a distribution gallery over the chutes. The run east has to
    // cross the blocks of every island to the west, and on their own storey
    // those cells are their feed lanes and chutes: writing over them destroys
    // the block, and skipping them leaves a hole. No crossover tile exists —
    // every junction here joins what meets at it — so the way past is over the
    // top, which is how a real hall does it too.
    force_place_at(map, s.lift_x, y, 2, TileKind::Lift, Rot(0), TileSize::M, 0);
    for x in (s.lift_x + 1)..s.block_x0 {
        force_place_at(map, x, y, 2, TileKind::ConveyorStraight, Rot(0), TileSize::M, 0);
    }
    force_place_at(map, s.block_x0, y, 2, TileKind::Lift, Rot(0), TileSize::M, 0);
    force_place_at(map, s.block_x0, y, 1, TileKind::Lift, Rot(0), TileSize::M, 0);
    // Feed lane spanning the chute rows only. It used to run on down to a
    // corridor row below the blocks, and that tail crossed every other island's
    // pickup column on the way — the junction each crossing created is how
    // island 0 ended up delivering into island 1's chutes.
    for yy in MEZZ_Y0..(MEZZ_Y0 + CHUTE_ROWS) {
        force_place_at(map, s.block_x0, yy, 1, TileKind::ConveyorTee, Rot(0), TileSize::M, 0);
    }
    // The lane runs over the island's own row, so the lift down from the gallery
    // is laid last or the lane would bury it.
    force_place_at(map, s.block_x0, y, 1, TileKind::Lift, Rot(0), TileSize::M, 0);

    for r in 0..CHUTE_ROWS {
        let cy = MEZZ_Y0 + r;
        let dir = (island as u16) + (r as u16) * DEMO_SORTERS as u16;
        force_place_at(map, s.block_x0 + 1, cy, 1, TileKind::Sink, Rot(0), TileSize::M, dir);
        // §4.1: the takeaway carries a sealed KTYa (600×400) — L gauge, whose
        // 2×2 footprint spans two chute rows, so it anchors on even rows only.
        if r % 2 == 0 && r + 1 < CHUTE_ROWS {
            force_place_at(
                map,
                s.block_x0 + 2,
                cy,
                1,
                TileKind::ConveyorStraight,
                Rot(0),
                TileSize::L,
                0,
            );
        }
        force_place_at(map, s.block_x0 + 4, cy, 1, TileKind::ConveyorTee, Rot(0), TileSize::M, 0);
    }

    // Pickup column south to the down lift.
    for yy in (MEZZ_Y0 + CHUTE_ROWS)..=s.land_y {
        force_place_at(map, s.block_x0 + 4, yy, 1, TileKind::ConveyorTee, Rot(0), TileSize::M, 0);
    }
    force_place_at(map, s.block_x0 + 4, s.land_y, 1, TileKind::Lift, Rot(0), TileSize::M, 0);
    force_place(map, s.block_x0 + 4, s.land_y, TileKind::Lift, Rot(0), TileSize::M, 0);

    // Seal and palletize where the boxes land, under the block that filled them.
    // Keeping the sealers in their old column would send every island's boxes
    // back west across the whole dispatch yard — sixty cells for the far island,
    // through the spine, pallet and gate columns. Going up and straight back
    // down is the point; a long horizontal return gives the floor area back.
    force_place(map, s.block_x0 + 3, s.land_y, TileKind::ConveyorStraight, Rot(2), TileSize::M, 0);
    force_place(map, s.block_x0 + 2, s.land_y, TileKind::Seal, Rot(2), TileSize::M, 0);
    force_place(map, s.block_x0 + 1, s.land_y, TileKind::Palletizer, Rot(2), TileSize::M, 0);
    // Pallets, not parcels: this run carries the palletizer's output west to the
    // spine, so it takes the L gauge that an 800×1200 pallet needs (§4.1). It
    // also crosses the pallet column, and an M laid here left that column stuck
    // at M for the whole band of landing rows.
    for x in (SPINE_X + 1)..(s.block_x0 + 1) {
        ensure_conv_l_or_m(map, x, s.land_y, Rot(2));
    }
    force_divert(map, SPINE_X, s.land_y);
}

/// Workstations in the manual-sort hall, and rows they are laid out in.
///
/// §3б.1 puts one worker at 250 parcels/h, and four hundred directions do not
/// fit one pass — the brief's two-stage 20x20 scheme applies, so the residual
/// nonsort stream of ~2.5k/h needs about twenty people. `n_manual_workers` is
/// 22, and each of them takes a table, the roll cages either side of it and
/// room to walk: six to eight m² apiece [Д].
pub const MANUAL_COLS: i32 = 6;
pub const MANUAL_ROWS: i32 = 4;

/// The manual-sort hall: a block of workstations, not a single tile.
///
/// It was one cell — 1 m² for twenty-two people, which is not a rounding error
/// but three orders of magnitude, and it made the hardest-to-automate part of
/// the facility invisible on the plan. At ~7 m² a head the block is 24 cells,
/// which is what the floor actually costs and why keeping this stream small
/// matters.
fn build_manual_sort_hall(map: &mut Map, y: i32) {
    // Stations take goods from the north or south and pass them east, so a row
    // chains along itself and the rows chain into each other.
    for c in 0..MANUAL_COLS {
        for r in 0..MANUAL_ROWS {
            force_place(
                map,
                SCAN_X + c,
                y - r,
                TileKind::ManualSort,
                Rot(0),
                TileSize::M,
                0,
            );
        }
    }
    // Feed column on the west face, carrying the nonsort stream up past every
    // row, and a collector on the east face taking finished goods back down.
    // Only the front row touches the belt that arrives, so without these the
    // rows behind it have neither an inlet nor an outlet — validation says so,
    // and it would be right.
    for r in 0..MANUAL_ROWS {
        force_divert(map, SCAN_X - 1, y - r);
        force_divert(map, SCAN_X + MANUAL_COLS, y - r);
    }
}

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
    build_manual_sort_hall(map, manual_y);
    for x in (SCAN_X + MANUAL_COLS)..SPINE_X {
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
    force_place_at(map, x, y, 0, kind, rot, size, sink_dir);
}

/// As [`force_place`], on an explicit storey.
#[allow(clippy::too_many_arguments)]
fn force_place_at(
    map: &mut Map,
    x: i32,
    y: i32,
    level: i8,
    kind: TileKind,
    rot: Rot,
    size: TileSize,
    sink_dir: u16,
) {
    let pos = CellPos::at_level(x, y, level);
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

#[cfg(test)]
mod mezz_layout {
    use super::*;

    /// Every island's mezzanine path must be its own.
    ///
    /// Ten islands share one grid, and each cell two of them both use is a route
    /// between islands that should not exist — a parcel sorted for direction 0
    /// ending up in direction 1's chute. Checking the table directly catches
    /// that at the source; the alternative is finding each collision through a
    /// failing reachability test and fixing them one at a time, which is how
    /// four separate leaks (the spine column, a shared distribution row, a
    /// shared lift column, a through-tee at the corridor junction) were found
    /// the slow way.
    #[test]
    fn island_paths_do_not_share_cells() {
        let slots: Vec<MezzSlot> = (0..DEMO_SORTERS).map(mezz_slot).collect();

        for (i, a) in slots.iter().enumerate() {
            for (j, b) in slots.iter().enumerate().skip(i + 1) {
                // Lifts deliberately share a column: they stand on their own
                // island rows, so the column costs nothing and rising there
                // keeps the eastward run clear of the dispatch columns.
                assert_ne!(a.land_y, b.land_y, "islands {i}/{j} share a landing row");

                // Chute blocks span `block_x0 ..= block_x0 + 4`, and must not
                // touch: a pickup column beside the next block's feed lane joins
                // the two islands' streams.
                let (lo, hi) = (a.block_x0.min(b.block_x0), a.block_x0.max(b.block_x0));
                assert!(
                    hi - lo > 5,
                    "islands {i}/{j} blocks at {lo}/{hi} overlap or touch"
                );
            }
        }

        for (i, s) in slots.iter().enumerate() {
            // The lift column must clear every block: parcels rise there before
            // travelling east, and a lift inside someone's chutes would join the
            // two islands at that cell.
            for (j, other) in slots.iter().enumerate() {
                assert!(
                    s.lift_x < other.block_x0 || s.lift_x > other.block_x0 + 4,
                    "island {i} rises inside island {j}'s block"
                );
            }
        }
    }
}

#[cfg(test)]
mod island_isolation {
    use super::*;
    use std::collections::{HashMap, HashSet, VecDeque};

    /// No island's sorter may reach another island's chutes.
    ///
    /// Checked over all pairs rather than just 0/1, and reporting the cell where
    /// the two streams meet. Five separate leaks were found one at a time by a
    /// single-pair test — the spine column, a shared distribution row, a shared
    /// lift column, a through-tee at a corridor junction, a descent column
    /// adjacent to a neighbour's lift — each fix revealing the next. A pairwise
    /// check with the junction named turns that into one reading.
    #[test]
    fn islands_do_not_reach_each_others_chutes() {
        let m = demo_map();
        let adj = crate::map::ports::build_adjacency(&m);

        // Which island each chute belongs to, by the direction it serves.
        let owner: HashMap<crate::map::NodeId, i32> = m
            .tiles()
            .filter(|t| t.kind == TileKind::Sink)
            .map(|t| (t.node_id(), (t.sink_dir % DEMO_SORTERS as u16) as i32))
            .collect();

        let mut failures: Vec<String> = Vec::new();
        for i in 0..DEMO_SORTERS {
            let y = line_y(i);
            let Some(start) = m.node_at(CellPos::new(SORT_X, y)) else {
                continue;
            };
            // BFS keeping the predecessor, so a foreign chute can be traced back.
            let mut prev: HashMap<crate::map::NodeId, Option<crate::map::NodeId>> = HashMap::new();
            let mut q = VecDeque::new();
            prev.insert(start, None);
            q.push_back(start);
            let mut seen_foreign: HashSet<i32> = HashSet::new();
            while let Some(n) = q.pop_front() {
                if let Some(&who) = owner.get(&n) {
                    if who != i && seen_foreign.insert(who) {
                        // Walk back to the last cell on island i's own path.
                        let mut cur = n;
                        let mut hops = 0;
                        while let Some(Some(p)) = prev.get(&cur).cloned() {
                            cur = p;
                            hops += 1;
                            if hops > 4 {
                                break;
                            }
                        }
                        failures.push(format!(
                            "island {i} reaches island {who}'s chute at ({},{})L{} via ({},{})L{}",
                            n.0, n.1, n.2, cur.0, cur.1, cur.2
                        ));
                    }
                }
                if let Some(v) = adj.get(&n) {
                    for (_, mm) in v {
                        if !prev.contains_key(mm) {
                            prev.insert(*mm, Some(n));
                            q.push_back(*mm);
                        }
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}

#[cfg(test)]
mod tile_overlap {
    use super::*;
    use std::collections::HashMap;

    /// No two tiles may occupy the same cell on the same storey.
    ///
    /// Cells shared *between* storeys are normal and expected — that is what a
    /// mezzanine is. What must never happen is two tiles claiming one cell on
    /// one floor: on screen it draws as conveyors passing through each other,
    /// and in the simulation one of them silently loses its ports.
    #[test]
    fn no_two_tiles_share_a_cell_on_one_storey() {
        let m = demo_map();
        let mut occupied: HashMap<(i32, i32, i8), &'static str> = HashMap::new();
        let mut clashes: Vec<String> = Vec::new();
        for t in m.tiles() {
            let (w, h) = t.size.footprint();
            for dy in 0..h {
                for dx in 0..w {
                    let key = (t.pos.x + dx, t.pos.y + dy, t.pos.level);
                    if let Some(prev) = occupied.insert(key, t.kind.label()) {
                        clashes.push(format!(
                            "({},{}) L{}: {} over {}",
                            key.0, key.1, key.2, t.kind.label(), prev
                        ));
                    }
                }
            }
        }
        assert!(
            clashes.is_empty(),
            "{} cells claimed twice on one storey:\n{}",
            clashes.len(),
            clashes.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
        );
    }
}
