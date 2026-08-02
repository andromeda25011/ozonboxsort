//! Grid map: bounds, tiles, ports, save/load (RON).

pub mod ports;
mod validate;
pub mod demo;
pub mod area;
// Report-only modules: the analytical cross-check, the cost model and the glTF
// export all exist for the `bench` CLI, which is not built for wasm32 — the
// browser target is the GUI alone. Excluding them outright keeps the browser
// build free of code it cannot reach, and means no module has to carry a
// blanket `allow(dead_code)` to stay quiet there.
#[cfg(not(target_arch = "wasm32"))]
pub mod area_model;
#[cfg(not(target_arch = "wasm32"))]
pub mod economics;
#[cfg(not(target_arch = "wasm32"))]
pub mod gltf;

pub use ports::{Dir, build_adjacency};
pub use validate::validate_map;
pub use demo::demo_map;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
// Saving and loading are native-only, and so is the path type they need.
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

/// Pixel size of one M-tile on screen.
pub const TILE_PX: f32 = 64.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TileSize {
    S,
    M,
    L,
}

impl TileSize {
    pub fn footprint(self) -> (i32, i32) {
        match self {
            TileSize::S => (1, 1),
            TileSize::M => (1, 1),
            TileSize::L => (2, 2),
        }
    }

    pub fn travel_seconds(self, speed_m_per_s: f32) -> f32 {
        let meters = match self {
            TileSize::S => 0.45,
            TileSize::M => 0.95,
            TileSize::L => 1.95,
        };
        (meters / speed_m_per_s.max(0.01)).max(0.05)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TileKind {
    #[default]
    Floor,
    Wall,
    ConveyorStraight,
    ConveyorTurn,
    /// Mirror of [`TileKind::ConveyorTurn`]: inbound west, outbound *south*.
    ///
    /// `ConveyorTurn` is fixed-chirality (CCW), so a clockwise corner could not
    /// be expressed at all. Layouts worked around it with `ConveyorTee`, whose
    /// third port then dangles into empty floor — visible on the map as tees
    /// wired to nothing at the ends of the trunk band.
    ConveyorTurnCw,
    /// Vertical conveyor joining a cell to the one directly above or below it.
    ///
    /// The only way between storeys. Everything the mezzanine holds has to pass
    /// through one of these in both directions, which is the price of the
    /// vertical layout: floor area is bought with a throughput constraint, not
    /// conjured. A lift is rated like the sorter it serves (~0.36 s/parcel),
    /// so one per island carries that island's stream.
    Lift,
    /// Through-divert junction: continue N/S and peel/merge E/W (no dedicated art yet).
    ConveyorTee,
    /// T-merge: N+S in → W out at Rot(0). Art: `conveyor-s-2-0-*`.
    ConveyorTeeMerge,
    /// T-split: W in → N+S out at Rot(0). Art: `conveyor-s-2-1-*`.
    ConveyorTeeSplit,
    /// Inbound truck bay (приемка).
    DockIn,
    /// Depalletizer / unwrap station.
    Depalletizer,
    /// Singulator before scan (§2.3).
    Singulator,
    Source,
    Sink,
    Scanner,
    Sorter,
    Buffer,
    /// Outbound pallet / KTYa ship buffer before gates (§3а.9).
    ShipBuffer,
    /// Case sealer after chute pickup (§3а.6).
    Seal,
    /// Palletizer: KTYa → outbound pallets (§3а.8).
    Palletizer,
    /// Manual nonsort station.
    ManualSort,
    /// Outbound shipping gate.
    DockOut,
}

/// All placeable brushes shown in the palette (order = UI order).
pub const PALETTE: &[(TileKind, TileSize, &str)] = &[
    (TileKind::ConveyorStraight, TileSize::M, "Conv M"),
    (TileKind::ConveyorTurn, TileSize::M, "Turn"),
    (TileKind::ConveyorTurnCw, TileSize::M, "Turn CW"),
    (TileKind::ConveyorTeeSplit, TileSize::S, "T-split"),
    (TileKind::ConveyorTeeMerge, TileSize::S, "T-merge"),
    (TileKind::ConveyorTee, TileSize::M, "Tee"),
    // All three gauges are placeable (§4.1): S = singulated parcel, M = mainline,
    // L = KTYa/pallet runs.
    (TileKind::ConveyorStraight, TileSize::S, "Conv S"),
    (TileKind::ConveyorStraight, TileSize::L, "Conv L"),
    (TileKind::DockIn, TileSize::L, "Dock IN"),
    (TileKind::Depalletizer, TileSize::M, "Depal"),
    (TileKind::Singulator, TileSize::M, "Singul"),
    (TileKind::Source, TileSize::M, "Source"),
    (TileKind::Scanner, TileSize::M, "Scanner"),
    (TileKind::Sorter, TileSize::L, "Sorter"),
    (TileKind::Buffer, TileSize::M, "Buffer"),
    (TileKind::Seal, TileSize::M, "Seal"),
    (TileKind::Palletizer, TileSize::M, "Pallet"),
    (TileKind::ShipBuffer, TileSize::L, "ShipBuf"),
    (TileKind::ManualSort, TileSize::M, "Manual"),
    (TileKind::Sink, TileSize::M, "Sink"),
    (TileKind::DockOut, TileSize::L, "Dock OUT"),
    (TileKind::Wall, TileSize::M, "Wall"),
];

impl TileKind {
    pub fn label(self) -> &'static str {
        match self {
            TileKind::Floor => "Floor",
            TileKind::Wall => "Wall",
            TileKind::ConveyorStraight => "Conv",
            TileKind::ConveyorTurn => "Turn",
            TileKind::ConveyorTurnCw => "TurnCW",
            TileKind::Lift => "Lift",
            TileKind::ConveyorTee => "Tee",
            TileKind::ConveyorTeeMerge => "T-merge",
            TileKind::ConveyorTeeSplit => "T-split",
            TileKind::DockIn => "DockIN",
            TileKind::Depalletizer => "Depal",
            TileKind::Singulator => "Singul",
            TileKind::Source => "Source",
            TileKind::Sink => "Sink",
            TileKind::Scanner => "Scanner",
            TileKind::Sorter => "Sorter",
            TileKind::Buffer => "Buffer",
            TileKind::ShipBuffer => "ShipBuf",
            TileKind::Seal => "Seal",
            TileKind::Palletizer => "Pallet",
            TileKind::ManualSort => "Manual",
            TileKind::DockOut => "DockOUT",
        }
    }

    pub fn is_machine(self) -> bool {
        matches!(
            self,
            TileKind::Source
                | TileKind::Sink
                | TileKind::Scanner
                | TileKind::Sorter
                | TileKind::Buffer
                | TileKind::ShipBuffer
                | TileKind::Seal
                | TileKind::Palletizer
                | TileKind::Singulator
                | TileKind::DockIn
                | TileKind::DockOut
                | TileKind::Depalletizer
                | TileKind::ManualSort
                | TileKind::Lift
        )
    }

    /// Internal process nodes that must have both in and out edges.
    pub fn needs_throughput(self) -> bool {
        matches!(
            self,
            TileKind::Scanner
                | TileKind::Sorter
                | TileKind::Buffer
                | TileKind::ShipBuffer
                | TileKind::Seal
                | TileKind::Palletizer
                | TileKind::Singulator
                | TileKind::Depalletizer
                | TileKind::ManualSort
                | TileKind::Lift
        )
    }

    pub fn is_conveyor(self) -> bool {
        matches!(
            self,
            TileKind::ConveyorStraight
                | TileKind::ConveyorTurn
                | TileKind::ConveyorTurnCw
                | TileKind::ConveyorTee
                | TileKind::ConveyorTeeMerge
                | TileKind::ConveyorTeeSplit
        )
    }

    pub fn is_dock(self) -> bool {
        matches!(self, TileKind::DockIn | TileKind::DockOut)
    }

    pub fn is_traversable(self) -> bool {
        !matches!(self, TileKind::Floor | TileKind::Wall)
    }

    pub fn default_size(self) -> TileSize {
        match self {
            TileKind::Sorter | TileKind::DockIn | TileKind::DockOut | TileKind::ShipBuffer => {
                TileSize::L
            }
            TileKind::ConveyorTeeMerge | TileKind::ConveyorTeeSplit => TileSize::S,
            _ => TileSize::M,
        }
    }

    /// Capacity of items that can sit on this node before jam.
    pub fn default_capacity(self) -> u32 {
        match self {
            TileKind::Source => 24,
            TileKind::Sink => 40,
            TileKind::Scanner => 4,
            TileKind::Sorter => 8,
            TileKind::Buffer => 6,
            // Carriers in transit at once: 6 m of rise at 0.4 m pitch. Four was
            // a guess, and it made the lift narrower than the feed column it
            // replaced.
            TileKind::Lift => 15,
            TileKind::ShipBuffer => 300, // pallets (§3а.9)
            TileKind::Seal => 4,
            // Open KTYa waiting to form a pallet. Must hold a whole pallet:
            // §3а.8 stacks `ktya_per_pallet` = 20 boxes, so a cap of 12 meant a
            // full pallet could never be assembled — only partial flushes on a
            // direction change. On a long hall that stayed hidden because boxes
            // trickled in; shorten the runs and the queue hits the cap, the cell
            // starts refusing arrivals, and the jam walks back up the line.
            TileKind::Palletizer => 24,
            TileKind::Singulator => 4,
            TileKind::Depalletizer => 4,
            TileKind::ManualSort => 4,
            TileKind::DockIn => 2,
            TileKind::DockOut => 80,
            TileKind::ConveyorStraight
            | TileKind::ConveyorTurn
            | TileKind::ConveyorTurnCw
            | TileKind::ConveyorTee
            | TileKind::ConveyorTeeMerge
            | TileKind::ConveyorTeeSplit => 3,
            _ => 0,
        }
    }

    pub fn service_seconds(self) -> f32 {
        match self {
            TileKind::Source | TileKind::DockIn => 0.0,
            TileKind::Sink => 0.12,
            TileKind::Scanner => 0.18,
            TileKind::Sorter => 0.36,
            TileKind::Buffer => 0.08,
            // Discharge tact of a continuous vertical conveyor: carrier pitch
            // over belt speed, 0.4 m / 1.5 m/s. That is the machine's own
            // physics — 13.5k parcels/h, comfortably over an island's 10k. The
            // previous 0.36 s was copied from the sorter's rate, which is not
            // what a lift does, and at the more obvious 0.5 m / 1.2 m/s it
            // would have run at 8.6k and throttled the island it serves.
            TileKind::Lift => 0.27,
            TileKind::ShipBuffer => 0.05,
            TileKind::Seal => 3.6,
            TileKind::Palletizer => 8.0,
            TileKind::Singulator => 0.36,
            TileKind::Depalletizer => 5.0,
            TileKind::ManualSort => 14.4,
            TileKind::DockOut => 0.1,
            TileKind::ConveyorStraight
            | TileKind::ConveyorTurn
            | TileKind::ConveyorTurnCw
            | TileKind::ConveyorTee
            | TileKind::ConveyorTeeMerge
            | TileKind::ConveyorTeeSplit => 0.0,
            _ => 0.0,
        }
    }
}

/// Rotation in 90° steps (0 = east-facing flow for straight belts).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct Rot(pub u8);

impl Rot {
    pub fn turn_cw(self) -> Self {
        Self((self.0 + 1) & 3)
    }

    pub fn as_radians(self) -> f32 {
        self.0 as f32 * std::f32::consts::FRAC_PI_2
    }

    pub fn apply_dir(self, dir: Dir) -> Dir {
        dir.rotate(self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CellPos {
    pub x: i32,
    pub y: i32,
    /// Storey. 0 is the ground floor, 1 the mezzanine.
    ///
    /// Cells on different levels are never neighbours, however close their x/y:
    /// a chute directly above a belt is separated by a floor slab, not a metre
    /// of air. Only a [`TileKind::Lift`] joins the two, which is what makes the
    /// vertical layout an engineering choice with a throughput cost rather than
    /// free extra room.
    #[serde(default)]
    pub level: i8,
}

impl CellPos {
    pub fn new(x: i32, y: i32) -> Self {
        Self { x, y, level: 0 }
    }

    /// Same footprint, but on `level`.
    pub fn at_level(x: i32, y: i32, level: i8) -> Self {
        Self { x, y, level }
    }

    pub fn offset(self, dx: i32, dy: i32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            level: self.level,
        }
    }

    pub fn neighbor(self, dir: Dir) -> Self {
        let (dx, dy) = dir.delta();
        self.offset(dx, dy)
    }

    /// World center of an M-cell (y up).
    pub fn world_center(self) -> (f32, f32) {
        (
            self.x as f32 * TILE_PX + TILE_PX * 0.5,
            self.y as f32 * TILE_PX + TILE_PX * 0.5,
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tile {
    pub pos: CellPos,
    pub kind: TileKind,
    pub rot: Rot,
    pub size: TileSize,
    /// For Sink: destination direction id (0..N).
    #[serde(default)]
    pub sink_dir: u16,
}

impl Tile {
    pub fn new(pos: CellPos, kind: TileKind) -> Self {
        Self {
            pos,
            kind,
            rot: Rot(0),
            size: kind.default_size(),
            sink_dir: 0,
        }
    }

    pub fn node_id(&self) -> NodeId {
        NodeId(self.pos.x, self.pos.y, self.pos.level)
    }

    /// Occupancy cap. L belts/buffers are takeaway/mainline (denser than singulated M).
    /// S is singulated parcel belt (§sprite / ROAD_TO_100K §4.1) — one slot, not M's 3.
    pub fn capacity(&self) -> u32 {
        match (self.kind, self.size) {
            (
                TileKind::ConveyorStraight
                | TileKind::ConveyorTurn
                | TileKind::ConveyorTurnCw
                | TileKind::ConveyorTee
                | TileKind::ConveyorTeeMerge
                | TileKind::ConveyorTeeSplit,
                TileSize::L,
            ) => 8,
            (
                TileKind::ConveyorStraight
                | TileKind::ConveyorTurn
                | TileKind::ConveyorTurnCw
                | TileKind::ConveyorTee
                | TileKind::ConveyorTeeMerge
                | TileKind::ConveyorTeeSplit,
                TileSize::S,
            ) => 1,
            (TileKind::Buffer, TileSize::L) => 20,
            (TileKind::ShipBuffer, _) => 300,
            (TileKind::Palletizer, TileSize::L) => 20,
            _ => self.kind.default_capacity(),
        }
    }
}

/// Stable id for a graph node (anchor cell of a tile).
/// `Ord` is derived so the sim can key nodes in a `BTreeMap` for deterministic,
/// seed-reproducible iteration (HashMap order is randomized per process).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
/// Identity of a placed tile: x, y and storey.
///
/// The storey is part of the identity, not decoration. Without it two tiles in
/// the same column on different levels share an id and silently overwrite each
/// other in every map keyed by `NodeId` — occupancy, adjacency, node state — so
/// a mezzanine could not be built at all.
pub struct NodeId(pub i32, pub i32, pub i8);

impl NodeId {
    pub fn pos(self) -> CellPos {
        CellPos::at_level(self.0, self.1, self.2)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapBounds {
    pub width: i32,
    pub height: i32,
}

impl MapBounds {
    pub fn contains(&self, pos: CellPos) -> bool {
        pos.x >= 0 && pos.y >= 0 && pos.x < self.width && pos.y < self.height
    }

    pub fn world_size(&self) -> (f32, f32) {
        (self.width as f32 * TILE_PX, self.height as f32 * TILE_PX)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapDocument {
    pub bounds: MapBounds,
    pub tiles: Vec<Tile>,
    #[serde(default)]
    pub name: String,
}

impl MapDocument {
    pub fn empty(width: i32, height: i32) -> Self {
        Self {
            bounds: MapBounds { width, height },
            tiles: Vec::new(),
            name: "untitled".into(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_ron(path: impl AsRef<Path>) -> Result<Self, String> {
        let text = std::fs::read_to_string(path.as_ref()).map_err(|e| e.to_string())?;
        ron::from_str(&text).map_err(|e| e.to_string())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn save_ron(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(|e| e.to_string())?;
        if let Some(parent) = path.as_ref().parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(path.as_ref(), text).map_err(|e| e.to_string())
    }
}

/// Runtime editable map with spatial index.
#[derive(Debug, Clone)]
pub struct Map {
    pub bounds: MapBounds,
    pub name: String,
    tiles: HashMap<NodeId, Tile>,
    /// Occupancy of every cell (including multi-tile footprints).
    occupancy: HashMap<CellPos, NodeId>,
}

impl Map {
    pub fn from_document(doc: MapDocument) -> Self {
        let mut map = Self {
            bounds: doc.bounds,
            name: doc.name,
            tiles: HashMap::new(),
            occupancy: HashMap::new(),
        };
        for tile in doc.tiles {
            let _ = map.place(tile);
        }
        map
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn to_document(&self) -> MapDocument {
        let mut tiles: Vec<_> = self.tiles.values().cloned().collect();
        tiles.sort_by_key(|t| (t.pos.y, t.pos.x));
        MapDocument {
            bounds: self.bounds.clone(),
            tiles,
            name: self.name.clone(),
        }
    }

    pub fn tiles(&self) -> impl Iterator<Item = &Tile> {
        self.tiles.values()
    }

    pub fn get(&self, id: NodeId) -> Option<&Tile> {
        self.tiles.get(&id)
    }

    pub fn get_at(&self, pos: CellPos) -> Option<&Tile> {
        self.occupancy.get(&pos).and_then(|id| self.tiles.get(id))
    }

    pub fn node_at(&self, pos: CellPos) -> Option<NodeId> {
        self.occupancy.get(&pos).copied()
    }

    pub fn clear_cell(&mut self, pos: CellPos) {
        if let Some(id) = self.node_at(pos) {
            self.remove(id);
        }
    }

    pub fn remove(&mut self, id: NodeId) -> Option<Tile> {
        let tile = self.tiles.remove(&id)?;
        let (fw, fh) = tile.size.footprint();
        for dy in 0..fh {
            for dx in 0..fw {
                let p = tile.pos.offset(dx, dy);
                if self.occupancy.get(&p) == Some(&id) {
                    self.occupancy.remove(&p);
                }
            }
        }
        Some(tile)
    }

    pub fn place(&mut self, tile: Tile) -> Result<NodeId, String> {
        if !self.bounds.contains(tile.pos) {
            return Err("outside bounds".into());
        }
        let (fw, fh) = tile.size.footprint();
        for dy in 0..fh {
            for dx in 0..fw {
                let p = tile.pos.offset(dx, dy);
                if !self.bounds.contains(p) {
                    return Err("footprint outside bounds".into());
                }
                if let Some(existing) = self.occupancy.get(&p) {
                    if *existing != tile.node_id() {
                        return Err(format!("cell ({},{}) occupied", p.x, p.y));
                    }
                }
            }
        }
        // Clear previous occupant of anchor if replacing same cell via editor.
        if let Some(old) = self.occupancy.get(&tile.pos).copied() {
            if old != tile.node_id() {
                self.remove(old);
            }
        }
        let id = tile.node_id();
        for dy in 0..fh {
            for dx in 0..fw {
                self.occupancy.insert(tile.pos.offset(dx, dy), id);
            }
        }
        self.tiles.insert(id, tile);
        Ok(id)
    }

    pub fn set_wall_perimeter(&mut self) {
        for x in 0..self.bounds.width {
            let _ = self.place(Tile::new(CellPos::new(x, 0), TileKind::Wall));
            let _ = self.place(Tile::new(
                CellPos::new(x, self.bounds.height - 1),
                TileKind::Wall,
            ));
        }
        for y in 1..self.bounds.height - 1 {
            let _ = self.place(Tile::new(CellPos::new(0, y), TileKind::Wall));
            let _ = self.place(Tile::new(
                CellPos::new(self.bounds.width - 1, y),
                TileKind::Wall,
            ));
        }
    }
}
