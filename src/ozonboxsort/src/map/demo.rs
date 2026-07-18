//! Analytics layout: 10 sorter islands × 40 direction chutes → ship buffer → 24 gates.
//!
//! Critical split (§3а vs §6):
//! - `Sink.sink_dir` = logical shipping **direction** (0..399)
//! - `DockOut.sink_dir` = outbound **gate** id (0..23)
//!
//! Induction / noread / nonsort package flow uses **conveyors** (+ tees), not storage buffers.
//! `Buffer` / `ShipBuffer` only where analytics means a real accumulator (KTYa / ship).

use super::{CellPos, Map, MapDocument, Rot, Tile, TileKind, TileSize};

pub const DEMO_SORTERS: i32 = 10;
pub const DEMO_DIRS: u16 = 400;
pub const DEMO_DIRS_PER_SORTER: u16 = 40;
/// Outbound truck bays (§6.1) — not sort chutes.
pub const DEMO_GATES: u16 = 24;
/// Physical direction chutes (= DEMO_DIRS).
pub const DEMO_CHUTES: u16 = DEMO_DIRS;

const DOCK_LINES: [&[i32]; 4] = [&[0, 1, 2], &[3, 4], &[5, 6, 7], &[8, 9]];

const CHUTE_ROWS: i32 = DEMO_DIRS_PER_SORTER as i32; // 40
const LINE_PITCH: i32 = CHUTE_ROWS + 2;
const LINE_Y0: i32 = 3;

const TRUNK_X: i32 = 9;
const SCAN_X: i32 = 14;
const SORT_X: i32 = 16;
const EXIT_X: i32 = 18;
const FEED_X: i32 = 19;
const CHUTE_X: i32 = 20;
const PICK_X: i32 = 22;
const SEAL_X: i32 = 23;
const SPINE_X: i32 = 24;
const PALLET_X: i32 = 25;
const SHIP_X: i32 = 27;
const GATE_X: i32 = 31;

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

#[cfg(test)]
pub fn sorter_for_dir(dir: u16) -> i32 {
    (dir / DEMO_DIRS_PER_SORTER).min(DEMO_SORTERS as u16 - 1) as i32
}

fn build_intakes_and_fanout(map: &mut Map) {
    for (dock, &lines) in DOCK_LINES.iter().enumerate() {
        let y = dock_y(dock);
        place(map, 1, y, TileKind::DockIn, Rot(0), TileSize::L, 0);
        place(map, 3, y, TileKind::Depalletizer, Rot(0), TileSize::M, 0);
        place(map, 4, y, TileKind::ConveyorStraight, Rot(0), TileSize::M, 0);
        place(map, 5, y, TileKind::Source, Rot(0), TileSize::M, 0);
        for x in 6..TRUNK_X {
            place(map, x, y, TileKind::ConveyorStraight, Rot(0), TileSize::M, 0);
        }
        force_tee(map, TRUNK_X, y);

        for &li in lines {
            let ly = line_y(li);
            v_fill_belt(map, TRUNK_X, y, ly);
            force_tee(map, TRUNK_X, ly); // peel east to island
            for x in (TRUNK_X + 1)..(SCAN_X - 2) {
                ensure_conv(map, x, ly, Rot(0));
            }
            place(map, SCAN_X - 2, ly, TileKind::Singulator, Rot(0), TileSize::M, 0);
            ensure_conv(map, SCAN_X - 1, ly, Rot(0));
        }
    }

    // Continuous multi-way trunk so any dock can reach any island (directed straights can't).
    // Tees carry map captions ("Тройник"/"Tee"); straight belts stay sprite-only.
    let y_lo = line_y(0);
    let y_hi = line_y(DEMO_SORTERS - 1);
    for y in y_lo..=y_hi {
        force_tee(map, TRUNK_X, y);
    }
}

fn build_sorter_islands(map: &mut Map) {
    for i in 0..DEMO_SORTERS {
        let y = line_y(i);
        // Approach belt into scanner.
        ensure_conv(map, SCAN_X - 1, y, Rot(0));
        place(map, SCAN_X, y, TileKind::Scanner, Rot(0), TileSize::M, 0);
        // Exit tee: east → sorter, north → §2.6 recirculation loop.
        force_tee(map, SCAN_X + 1, y);
        place(map, SORT_X, y, TileKind::Sorter, Rot(0), TileSize::L, 0);
        place(map, EXIT_X, y, TileKind::ConveyorStraight, Rot(0), TileSize::M, 0);
        // Chute bank feed is still package belt (tees), not buffers.
        force_tee(map, FEED_X, y);

        build_recirc_loop(map, y);

        let dir0 = (i as u16) * DEMO_DIRS_PER_SORTER;
        for r in 0..CHUTE_ROWS {
            let cy = y + r;
            if r > 0 {
                force_tee(map, FEED_X, cy);
                v_fill_belt(map, FEED_X, y, cy);
            }
            let dir = dir0 + r as u16;
            place(map, CHUTE_X, cy, TileKind::Sink, Rot(0), TileSize::M, dir);
            // Pickup belt east of chute → KTYa path (conveyor, not storage).
            place(map, CHUTE_X + 1, cy, TileKind::ConveyorStraight, Rot(0), TileSize::M, 0);
            force_tee(map, PICK_X, cy);
        }
        // Island pickup merge down, then east: Seal → spine → Palletizer → ship.
        v_fill_belt(map, PICK_X, y, y + CHUTE_ROWS - 1);
        force_tee(map, PICK_X, y);
        ensure_conv(map, SEAL_X - 0, y, Rot(0)); // PICK+1 if adjacent
        // PICK_X=22, SEAL_X=23 adjacent.
        place(map, SEAL_X, y, TileKind::Seal, Rot(0), TileSize::M, 0);
        force_tee(map, SPINE_X, y);
        place(map, PALLET_X, y, TileKind::Palletizer, Rot(0), TileSize::M, 0);
        ensure_conv(map, PALLET_X + 1, y, Rot(0));
    }
}

/// §2.6 recirculation U-loop south of the scan line (y−1).
/// Corners are Tees (not ConveyorTurn): our turn art only does CCW corners, and a
/// south→west→north return needs a CW corner — turns looked like a broken sprite pile.
fn build_recirc_loop(map: &mut Map, y: i32) {
    let ly = y - 1;
    force_place(map, SCAN_X + 1, ly, TileKind::ConveyorTee, Rot(0), TileSize::M, 0);
    force_place(
        map,
        SCAN_X,
        ly,
        TileKind::ConveyorStraight,
        Rot(2), // westbound
        TileSize::M,
        0,
    );
    force_place(map, SCAN_X - 1, ly, TileKind::ConveyorTee, Rot(0), TileSize::M, 0);
    force_tee(map, SCAN_X - 1, y); // approach merge
    force_tee(map, SCAN_X + 1, y); // exit peel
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
    if let Some(id) = map.node_at(pos) {
        map.remove(id);
    }
    let _ = map.place(Tile {
        pos,
        kind,
        rot,
        size,
        sink_dir,
    });
}

fn build_post_sort_spine_and_ship(map: &mut Map, ship_y: i32) {
    let y_lo = line_y(0);
    for y in y_lo..=ship_y {
        force_tee(map, SPINE_X, y);
    }
    place(map, SHIP_X, ship_y, TileKind::ShipBuffer, Rot(0), TileSize::L, 0);
    for x in (SPINE_X + 1)..SHIP_X {
        ensure_conv(map, x, ship_y, Rot(0));
    }
    for i in 0..DEMO_SORTERS {
        let y = line_y(i);
        if PALLET_X + 1 < SPINE_X {
            for x in (PALLET_X + 1)..SPINE_X {
                ensure_conv(map, x, y, Rot(0));
            }
        }
    }
}

fn build_gate_yard(map: &mut Map, ship_y: i32) {
    let feed_x = SHIP_X + 2;
    force_tee(map, feed_x, ship_y);
    ensure_conv(map, SHIP_X + 1, ship_y, Rot(0)); // between L ship and feed if needed
    for g in 0..DEMO_GATES {
        let gy = ship_y + g as i32 * 2;
        force_tee(map, feed_x, gy);
        v_fill_belt(map, feed_x, ship_y, gy);
        place(map, feed_x + 1, gy, TileKind::ConveyorStraight, Rot(0), TileSize::M, 0);
        place(map, GATE_X, gy, TileKind::DockOut, Rot(0), TileSize::L, g);
    }
}

/// Nonsort → conveyor to ManualSort → rollcage staging buffer → ShipBuffer.
fn build_nonsort_to_ship(map: &mut Map, manual_y: i32, ship_y: i32) {
    let feed = dock_y(3);
    force_tee(map, TRUNK_X, manual_y);
    v_fill_belt(map, TRUNK_X, feed, manual_y);
    for x in (TRUNK_X + 1)..SCAN_X {
        ensure_conv(map, x, manual_y, Rot(0));
    }
    place(map, SCAN_X, manual_y, TileKind::ManualSort, Rot(0), TileSize::M, 0);
    for x in (SCAN_X + 1)..SPINE_X {
        ensure_conv(map, x, manual_y, Rot(0));
    }
    force_buf(map, SPINE_X, manual_y); // rollcage staging (§3б.2)
    v_fill_belt(map, SPINE_X, manual_y, ship_y);
}

fn v_fill_belt(map: &mut Map, x: i32, y_from: i32, y_to: i32) {
    if y_from == y_to {
        return;
    }
    let (lo, hi, rot) = if y_to > y_from {
        (y_from + 1, y_to - 1, Rot(1)) // northbound
    } else {
        (y_to + 1, y_from - 1, Rot(3)) // southbound
    };
    if lo > hi {
        return;
    }
    for yy in lo..=hi {
        if map.get_at(CellPos::new(x, yy)).is_none() {
            // Merge columns need multi-way ports (tee), labeled on the map as junctions.
            if x == TRUNK_X || x == FEED_X || x == PICK_X || x == SPINE_X || x == SHIP_X + 2 {
                force_tee(map, x, yy);
            } else {
                ensure_conv(map, x, yy, rot);
            }
        }
    }
}

fn ensure_conv(map: &mut Map, x: i32, y: i32, rot: Rot) {
    if map.get_at(CellPos::new(x, y)).is_none() {
        force_place(map, x, y, TileKind::ConveyorStraight, rot, TileSize::M, 0);
    }
}

fn force_tee(map: &mut Map, x: i32, y: i32) {
    force_kind(map, x, y, TileKind::ConveyorTee);
}

fn force_buf(map: &mut Map, x: i32, y: i32) {
    force_kind(map, x, y, TileKind::Buffer);
}

fn force_kind(map: &mut Map, x: i32, y: i32, kind: TileKind) {
    let pos = CellPos::new(x, y);
    if let Some(id) = map.node_at(pos) {
        let existing = map.get(id).map(|t| t.kind);
        if existing == Some(kind) {
            return;
        }
        if matches!(
            existing,
            Some(
                TileKind::Sorter
                    | TileKind::Sink
                    | TileKind::DockIn
                    | TileKind::DockOut
                    | TileKind::ShipBuffer
                    | TileKind::Scanner
                    | TileKind::ManualSort
                    | TileKind::Source
                    | TileKind::Depalletizer
                    | TileKind::Singulator
                    | TileKind::Seal
                    | TileKind::Palletizer
            )
        ) {
            return;
        }
    }
    force_place(map, x, y, kind, Rot(0), TileSize::M, 0);
}

fn place(map: &mut Map, x: i32, y: i32, kind: TileKind, rot: Rot, size: TileSize, sink_dir: u16) {
    force_place(map, x, y, kind, rot, size, sink_dir);
}
