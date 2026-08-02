//! Cardinal directions and conveyor port connectivity.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
pub enum Dir {
    E = 0,
    N = 1,
    W = 2,
    S = 3,
}

impl Dir {
    pub const ALL: [Dir; 4] = [Dir::E, Dir::N, Dir::W, Dir::S];

    pub fn opposite(self) -> Dir {
        match self {
            Dir::E => Dir::W,
            Dir::N => Dir::S,
            Dir::W => Dir::E,
            Dir::S => Dir::N,
        }
    }

    pub fn rotate(self, steps: u8) -> Dir {
        let i = ((self as u8) + (steps & 3)) & 3;
        match i {
            0 => Dir::E,
            1 => Dir::N,
            2 => Dir::W,
            _ => Dir::S,
        }
    }

    pub fn delta(self) -> (i32, i32) {
        match self {
            Dir::E => (1, 0),
            Dir::N => (0, 1),
            Dir::W => (-1, 0),
            Dir::S => (0, -1),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortSide {
    In,
    Out,
}

use super::{Tile, TileKind};

/// Input/output ports for a tile given its kind and rotation.
///
/// For multi-tile (L) machines the footprint stays axis-aligned `(2,2)`.
/// Rotation still rotates which **sides** of that box are in/out, so a
/// neighbor must touch the matching footprint edge.
pub fn ports_for(tile: &Tile) -> Vec<(Dir, PortSide)> {
    match tile.kind {
        TileKind::Floor | TileKind::Wall => vec![],
        TileKind::ConveyorStraight => {
            let out = tile.rot.apply_dir(Dir::E);
            vec![(out.opposite(), PortSide::In), (out, PortSide::Out)]
        }
        TileKind::ConveyorTurn => {
            let inn = tile.rot.apply_dir(Dir::W);
            let out = tile.rot.apply_dir(Dir::N);
            vec![(inn, PortSide::In), (out, PortSide::Out)]
        }
        // A lift takes goods from any side and gives them out to any side; the
        // storey change itself is handled in `connects`.
        TileKind::Lift => Dir::ALL
            .iter()
            .flat_map(|d| [(*d, PortSide::In), (*d, PortSide::Out)])
            .collect(),
        // Mirror image: same inbound side, outbound turned the other way. Two
        // ports exactly like `ConveyorTurn` — no third port to leave dangling.
        TileKind::ConveyorTurnCw => {
            let inn = tile.rot.apply_dir(Dir::W);
            let out = tile.rot.apply_dir(Dir::S);
            vec![(inn, PortSide::In), (out, PortSide::Out)]
        }
        TileKind::ConveyorTee => {
            // Through-divert: continue on N/S and exchange on E/W. Used sparingly
            // where traffic must pass a junction and also peel/merge.
            let inn = [
                tile.rot.apply_dir(Dir::W),
                tile.rot.apply_dir(Dir::N),
                tile.rot.apply_dir(Dir::S),
            ];
            let out = [
                tile.rot.apply_dir(Dir::E),
                tile.rot.apply_dir(Dir::N),
                tile.rot.apply_dir(Dir::S),
            ];
            let mut v = Vec::with_capacity(6);
            for d in inn {
                v.push((d, PortSide::In));
            }
            for d in out {
                v.push((d, PortSide::Out));
            }
            v
        }
        TileKind::ConveyorTeeMerge => {
            // Art `conveyor-*-2-0`: N+S in, W out at Rot(0).
            let inn = [tile.rot.apply_dir(Dir::N), tile.rot.apply_dir(Dir::S)];
            let out = tile.rot.apply_dir(Dir::W);
            vec![
                (inn[0], PortSide::In),
                (inn[1], PortSide::In),
                (out, PortSide::Out),
            ]
        }
        TileKind::ConveyorTeeSplit => {
            // Art `conveyor-*-2-1`: W in, N+S out at Rot(0).
            let inn = tile.rot.apply_dir(Dir::W);
            let out = [tile.rot.apply_dir(Dir::N), tile.rot.apply_dir(Dir::S)];
            vec![
                (inn, PortSide::In),
                (out[0], PortSide::Out),
                (out[1], PortSide::Out),
            ]
        }
        TileKind::DockIn => {
            let out = tile.rot.apply_dir(Dir::E);
            vec![(out, PortSide::Out)]
        }
        TileKind::Source => {
            // Accept feed from intake, inject onto belt.
            let out = tile.rot.apply_dir(Dir::E);
            vec![(out.opposite(), PortSide::In), (out, PortSide::Out)]
        }
        TileKind::Sink => {
            // Pass-through: accept from west, forward east toward DockOut.
            let inn = tile.rot.apply_dir(Dir::W);
            let out = tile.rot.apply_dir(Dir::E);
            vec![(inn, PortSide::In), (out, PortSide::Out)]
        }
        TileKind::DockOut => {
            let inn = tile.rot.apply_dir(Dir::W);
            vec![(inn, PortSide::In)]
        }
        TileKind::Scanner | TileKind::Sorter | TileKind::Depalletizer | TileKind::Singulator
        | TileKind::Seal | TileKind::Palletizer => {
            let out = tile.rot.apply_dir(Dir::E);
            vec![(out.opposite(), PortSide::In), (out, PortSide::Out)]
        }
        TileKind::ManualSort => {
            // Station accepts from any side except east; ships east.
            let out = tile.rot.apply_dir(Dir::E);
            vec![
                (out.opposite(), PortSide::In),
                (tile.rot.apply_dir(Dir::N), PortSide::In),
                (tile.rot.apply_dir(Dir::S), PortSide::In),
                (out, PortSide::Out),
            ]
        }
        TileKind::Buffer | TileKind::ShipBuffer => {
            // Real accumulator: same connectivity as a tee, but holds cargo.
            let inn = [
                tile.rot.apply_dir(Dir::W),
                tile.rot.apply_dir(Dir::N),
                tile.rot.apply_dir(Dir::S),
            ];
            let out = [
                tile.rot.apply_dir(Dir::E),
                tile.rot.apply_dir(Dir::N),
                tile.rot.apply_dir(Dir::S),
            ];
            let mut v = Vec::with_capacity(6);
            for d in inn {
                v.push((d, PortSide::In));
            }
            for d in out {
                v.push((d, PortSide::Out));
            }
            v
        }
    }
}

pub fn has_out(tile: &Tile, dir: Dir) -> bool {
    ports_for(tile)
        .into_iter()
        .any(|(d, s)| d == dir && s == PortSide::Out)
}

pub fn has_in(tile: &Tile, dir: Dir) -> bool {
    ports_for(tile)
        .into_iter()
        .any(|(d, s)| d == dir && s == PortSide::In)
}

/// Can flow leave `from` toward `to` across a shared footprint edge?
pub fn connects(from: &Tile, to: &Tile) -> Option<Dir> {
    // Lifts are the sole vertical link. Two of them sharing a footprint on
    // adjacent storeys are connected; nothing else crosses a floor slab, because
    // `CellPos` compares `level` and cells on different storeys are therefore
    // never neighbours however close their x/y.
    if from.kind == TileKind::Lift && to.kind == TileKind::Lift {
        let same_column = from.pos.x == to.pos.x && from.pos.y == to.pos.y;
        if same_column && (from.pos.level - to.pos.level).abs() == 1 {
            // Direction is meaningless between storeys; report east so callers
            // that key on a `Dir` keep working.
            return Some(Dir::E);
        }
    }
    for dir in Dir::ALL {
        if !has_out(from, dir) || !has_in(to, dir.opposite()) {
            continue;
        }
        if tiles_touch(from, to, dir) {
            return Some(dir);
        }
    }
    None
}

fn tiles_touch(from: &Tile, to: &Tile, dir: Dir) -> bool {
    let (fw, fh) = from.size.footprint();
    let (tw, th) = to.size.footprint();
    for dy in 0..fh {
        for dx in 0..fw {
            let nb = from.pos.offset(dx, dy).neighbor(dir);
            for tdy in 0..th {
                for tdx in 0..tw {
                    if to.pos.offset(tdx, tdy) == nb {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Build adjacency list: node -> sorted list of (dir, neighbor node).
pub fn build_adjacency(
    map: &super::Map,
) -> std::collections::HashMap<super::NodeId, Vec<(Dir, super::NodeId)>> {
    use std::collections::HashMap;
    let mut tiles: Vec<_> = map.tiles().cloned().collect();
    tiles.sort_by_key(|t| (t.pos.y, t.pos.x));
    let mut adj: HashMap<super::NodeId, Vec<(Dir, super::NodeId)>> = HashMap::new();
    for a in &tiles {
        if !a.kind.is_traversable() {
            continue;
        }
        for b in &tiles {
            if a.node_id() == b.node_id() || !b.kind.is_traversable() {
                continue;
            }
            if let Some(dir) = connects(a, b) {
                adj.entry(a.node_id()).or_default().push((dir, b.node_id()));
            }
        }
    }
    for list in adj.values_mut() {
        list.sort_by_key(|(d, n)| (*d as u8, n.0, n.1));
        list.dedup();
    }
    adj
}

#[cfg(test)]
mod level_tests {
    use super::*;
    use crate::map::{CellPos, Rot, Tile, TileSize};

    fn belt(pos: CellPos) -> Tile {
        Tile { pos, kind: TileKind::ConveyorStraight, rot: Rot(0), size: TileSize::M, sink_dir: 0 }
    }
    fn lift(pos: CellPos) -> Tile {
        Tile { pos, kind: TileKind::Lift, rot: Rot(0), size: TileSize::M, sink_dir: 0 }
    }

    /// A floor slab is not a conveyor: belts stacked on two storeys must not
    /// connect. Without this the mezzanine would be free extra room rather than
    /// a layout that has to be served by lifts.
    #[test]
    fn storeys_are_isolated() {
        let ground = belt(CellPos::new(5, 5));
        let above = belt(CellPos::at_level(5, 5, 1));
        assert_eq!(connects(&ground, &above), None);
        assert_eq!(connects(&above, &ground), None);

        // Nor do neighbours across a storey: (5,5) up there is not east of (4,5).
        let west = belt(CellPos::new(4, 5));
        assert_eq!(connects(&west, &above), None);
    }

    /// Lifts stacked in the same column are the one vertical link.
    #[test]
    fn lifts_join_storeys() {
        let low = lift(CellPos::new(5, 5));
        let high = lift(CellPos::at_level(5, 5, 1));
        assert!(connects(&low, &high).is_some());
        assert!(connects(&high, &low).is_some());

        // Only adjacent storeys, and only the same column.
        let far = lift(CellPos::at_level(5, 5, 2));
        assert_eq!(connects(&low, &far), None);
        let offset = lift(CellPos::at_level(6, 5, 1));
        assert_eq!(connects(&low, &offset), None);
    }
}
