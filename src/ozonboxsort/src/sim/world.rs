//! Discrete-event world: event queue, nodes, items, trucks, metrics.
//!
//! Some of the reporting surface here (`OpAgg`, `op_stats`, `ops_diag`,
//! `step_until`) is driven only by the native headless bench. The engine itself
//! is identical on every target, so under WASM those entry points simply have no
//! caller.


// Reporting code: consumed by the `bench` CLI, which does not exist under
// wasm32 — the browser build is the GUI alone. The module still compiles for
// every target so its tests run everywhere, so on wasm it is genuinely unused
// and says so here rather than being conditionally excluded, which would take
// its tests out of the browser build with it.
use super::item_gen::{
    generate_item_attrs_cdf, build_dir_cdf, roll_direction_cdf, singul_probability,
    scan_nonsort_probability, noread_probability, fall_probability, ItemAttrs, ShapeKind,
};
use super::params::SimParams;
use super::snapshot::{
    HistorySample, ItemView, NodeView, SimSnapshot, TruckKind, TruckPhase, TruckView,
};
use crate::map::{build_adjacency, Map, NodeId, TileKind, TILE_PX};
use rand::rngs::SmallRng;
use rand::{Rng, SeedableRng};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet, VecDeque};

const APPROACH_SECS: f32 = 1.5;
const DEPART_SECS: f32 = 1.0;
const HISTORY_INTERVAL: f32 = 0.5;
const MAX_HISTORY: usize = 120;
const TRUCK_APPROACH_TILES: f32 = 3.0;
/// Soft event budget per real frame — leftover sim time becomes debt.
const EVENTS_PER_FRAME: u32 = 25_000;
const MAX_TIME_DEBT: f32 = 90.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speed {
    Paused,
    X1,
    X10,
    X100,
    Max,
}

impl Speed {
    pub const ALL: [Speed; 5] = [
        Speed::Paused,
        Speed::X1,
        Speed::X10,
        Speed::X100,
        Speed::Max,
    ];

    pub fn scale(self) -> f32 {
        match self {
            Speed::Paused => 0.0,
            Speed::X1 => 1.0,
            Speed::X10 => 10.0,
            Speed::X100 => 100.0,
            Speed::Max => 500.0,
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Speed::Paused => Speed::X1,
            Speed::X1 => Speed::X10,
            Speed::X10 => Speed::X100,
            Speed::X100 => Speed::Max,
            Speed::Max => Speed::Paused,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Speed::Paused => "PAUSE",
            Speed::X1 => "1x",
            Speed::X10 => "10x",
            Speed::X100 => "100x",
            Speed::Max => "MAX",
        }
    }

    /// Compact Sims-style control labels for the toolbar cluster.
    pub fn button_label(self) -> &'static str {
        match self {
            Speed::Paused => "||",
            Speed::X1 => ">",
            Speed::X10 => ">>",
            Speed::X100 => ">>>",
            Speed::Max => ">>>>",
        }
    }

    pub fn toggle_pause(self) -> Self {
        if self == Speed::Paused {
            Speed::X1
        } else {
            Speed::Paused
        }
    }
}

/// A parcel sent round the §2.6 loop to be turned onto a fresh face.
///
/// Emitted for the 3D preview: the scanner failed to read the barcode, so the
/// recirculation loop rotates the parcel to present another face. Carries the
/// shape and the turn count, which is all the preview needs to rebuild the body
/// in the pose the sim is holding it.
#[derive(Debug, Clone, Copy)]
pub struct FaceTurn {
    pub item: u64,
    pub shape: ShapeKind,
    /// Recirculation passes this parcel has had, including the one just started.
    pub retry_count: u8,
}

#[derive(Debug, Clone)]
pub enum SimCommand {
    Start { map: Map, params: SimParams },
    Stop,
    SetSpeed(Speed),
    SetParams(SimParams),
}

#[derive(Debug, Clone, Default)]
pub struct SimMetrics {
    pub spawned: u64,
    /// Items loaded onto outbound trucks at the dock (§6).
    pub delivered: u64,
    /// Parcels accepted into direction chutes (§3а.1) — mid-flow progress.
    pub sorted: u64,
    pub dropped: u64,
    /// Parcels that failed their *first* scan (§2.4 read rate). One per parcel:
    /// counting every rescan attempt inflated it ~1.75x at `p_retry_success`=0.5
    /// and made the §2.5 branch share impossible to reproduce.
    pub noread: u64,
    /// Failed rescan attempts inside the §2.6 loop, separately from `noread`.
    pub rescan_fail: u64,
    pub misload: u64,
    pub fall: u64,
    pub nonsort: u64,
    pub late_nonsort: u64,
    pub scrap: u64,
    /// Packaging film/tape waste units (§1.6), one per unwrapped inbound pallet.
    pub waste_units: u64,
    pub seal_fail: u64,
    pub tare_empty: u64,
    pub addr_err: u64,
    pub dmg_open: u64,
    pub dmg_unwrap: u64,
    pub erector_made: u64,
    pub trucks_in_done: u64,
    pub trucks_out_done: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Payload {
    Parcel,
    Ktya { items: u32, sealed: bool },
    /// Outbound pallet; `items` = sum of parcel counts in its KTYa.
    Pallet { ktya: u32, items: u32 },
    Rollcage { items: u32 },
}

#[derive(Debug, Clone)]
struct Item {
    id: u64,
    payload: Payload,
    attrs: ItemAttrs,
    node: NodeId,
    progress: f32,
    hop_start: f32,
    hop_duration: f32,
    from: Option<NodeId>,
    to: Option<NodeId>,
    state: ItemState,
    served_at: Option<NodeId>,
    /// §2.6: no-read — ride the conveyor recirculation loop back to this scanner.
    pending_rescan: bool,
    /// Scanner node to return to while `pending_rescan`.
    rescan_at: Option<NodeId>,
    /// Nonsort items must visit ManualSort before ship.
    passed_manual: bool,
    /// Misload flag — never deliver into chute.
    is_misload: bool,
    /// Intake buffer slot already released at first scanner pass (§2.1).
    released_kty_stage: bool,
    /// Holding on sorter after a blocked-chute second lap (§3а.1).
    lap_hold: bool,
    log: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemState {
    Queued,
    Moving,
    Serving,
    Done,
    Dropped,
}

#[derive(Debug, Clone)]
struct NodeState {
    id: NodeId,
    kind: TileKind,
    capacity: u32,
    queue: VecDeque<u64>,
    serving: Option<u64>,
    travel_s: f32,
    service_s: f32,
    jammed: bool,
    down: bool,
    down_until: f32,
    next_fail_at: f32,
    throughput: u64,
    blocked_time: f32,
    sink_dir: u16,
    cargo: u32,
    /// Chute: target fill for the open KTYa (§3а.3).
    fill_target: u32,
    /// Volume and mass of the open KTYa on this chute, m³ / kg.
    ///
    /// A box closes on whichever of the two runs out first (§3а.3, Q&A [37:09]),
    /// so the parcel count it ends up holding is an outcome rather than a
    /// target. `fill_target` stays as the nominal figure the reports quote.
    kty_volume_m3: f32,
    kty_mass_kg: f32,
    /// Earliest sim-time a partial (under-fill) KTYa may ship (§3а.4 soft close).
    soft_flush_at: f32,
    /// How many soft-flush deadlines already deferred (escalate to ship-any).
    soft_flush_gen: u8,
    /// Chute: the open KTYa got damaged while being filled (§3а.3
    /// `p_kty_dmg_sort`). Rolled once per box at open time — the spec scopes the
    /// probability to the box, not to each parcel dropped into it.
    kty_dmg_pending: bool,
    /// Chute is currently waiting on an empty tare pool (§3а.2).
    ///
    /// Latched so the metric counts *events* — one per time the chute enters the
    /// starved state — instead of once per 0.2 s retry poll, which turned a
    /// single 60 s shortage into ~300 "events".
    tare_starved: bool,
    /// ShipBuffer: rollcage count (pallets in `cargo`).
    rollcages: u32,
    /// ShipBuffer fallback when map has no Palletizer tile.
    ktya_acc: u32,
    wx: f32,
    wy: f32,
}

#[derive(Debug, Clone)]
struct Truck {
    id: u64,
    kind: TruckKind,
    dock: NodeId,
    phase: TruckPhase,
    progress: f32,
    hop_start: f32,
    hop_duration: f32,
    /// Total units loaded (pallets + rollcages) for UI.
    cargo: u32,
    pallets: u32,
    rollcages: u32,
    capacity_pallets: u32,
    capacity_rollcages: u32,
    /// Inbound: empty KTYa still due on the current physical pallet.
    ktya_left_in_pallet: u32,
    /// Inbound: items since last KTYa open (t_open gate).
    items_since_open: u32,
    /// Inbound: do not release before this time (t_open / t_depal / t_unwrap).
    next_open_at: f32,
    /// Next completed inbound KTYa was damaged at unwrap (§1.3) → scrap after open.
    unwrap_dmg_kty: bool,
    /// Per-parcel §1.5 open damage for the KTYa currently being emptied, drawn
    /// once when the box is opened and consumed one entry per released parcel.
    /// A single flag could only ever mark one parcel per box, which is what made
    /// the realised rate ~27x lower than `p_dmg_open` describes.
    open_dmg_items: Vec<bool>,
    /// Target fill for the currently opened inbound KTYa.
    current_kty_target: u32,
    /// Outbound: preferred shipping direction (§6.2).
    target_dir: u16,
    wx: f32,
    wy: f32,
}

#[derive(Debug, Clone)]
enum EventKind {
    Spawn { source: NodeId },
    TryDepart { node: NodeId },
    Arrive { item: u64, node: NodeId },
    ServiceDone { item: u64, node: NodeId },
    RepairDone { node: NodeId },
    TruckInArrive { dock: NodeId },
    TruckInWork { truck: u64 },
    /// Gradual intake: release a batch from the unloading truck onto Source.
    TruckInRelease { truck: u64 },
    TruckInDepart { truck: u64 },
    TruckOutArrive { gate: NodeId },
    TruckOutWork { truck: u64 },
    /// Gradual outbound: pull cargo batches during t_load.
    TruckOutLoad { truck: u64 },
    TruckOutDepart { truck: u64 },
    SampleHistory,
    /// Case erector forms one empty KTYa into the tare pool (§4.4).
    ErectorTick,
    /// Purchased empty pallet into the pallet pool (§5).
    PalletBuyTick,
    /// Retry spawning a filled KTYa from a chute after soft-cap deferral.
    FlushChute { sink: NodeId },
    /// Single coalesced sweep servicing all hard-blocked chutes at once, so a yard
    /// full of stuck chutes costs O(1) events per tick instead of O(#stuck).
    FlushSweep,
    /// Soft / retry flush of an under-filled palletizer stack.
    FlushPalletizer { node: NodeId },
    /// Retry forming a rollcage when soft-cap blocked spawn.
    FlushRollcage { cluster: u16 },
    /// Shared conveyor circuit back online (§1.4 / §3а.5).
    ConvRepairDone,
    /// Shared conveyor circuit jam onset.
    ConvFail,
    /// Sorter / sealer MTBF trip.
    MachineFail { node: NodeId },
    /// AMR mission completed — drop sealed KTYa at palletizers (§3а.7).
    AmrMissionDone { items: Vec<u64> },
    /// One nonsort parcel finished packing into its cluster cage (§3б.2).
    PackRollcage { cluster: u16 },
}

#[derive(Debug, Clone)]
struct Event {
    time: f32,
    seq: u64,
    kind: EventKind,
}

impl PartialEq for Event {
    fn eq(&self, other: &Self) -> bool {
        self.time == other.time && self.seq == other.seq
    }
}
impl Eq for Event {}
impl PartialOrd for Event {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Event {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .time
            .partial_cmp(&self.time)
            .unwrap_or(Ordering::Equal)
            .then_with(|| other.seq.cmp(&self.seq))
    }
}

/// Operational diagnostics for the bench report.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Default)]
pub struct OpsDiag {
    pub tare_pool: u32,
    pub pallet_pool: u32,
    pub pallet_buffer: u32,
    pub kty_stage: u32,
    pub kty_stage_cap: u32,
    /// Damaged boxes waiting on the baler, and what the area holds.
    pub scrap_store: u32,
    pub scrap_store_cap: u32,
    /// What the empty-tare yard holds.
    pub tare_store_cap: u32,
    pub inbound_trucks: u32,
    pub inbound_cargo: u32,
    pub outbound_trucks: u32,
    pub ship_cargo: u32,
    pub ship_pending: u32,
    pub chute_cargo: u32,
    pub live_ktya: u32,
    pub live_pallets: u32,
    pub conv_down: bool,
    pub events_queued: u32,
}

/// Aggregated live state for one operation type (all nodes of a `TileKind`).
/// `throughput` and `blocked_time` are cumulative counters; `cargo`/`queue` are
/// instantaneous snapshots. Used by the analytics CSV export (per-operation metrics).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, Default)]
pub struct OpAgg {
    pub nodes: u32,
    pub throughput: u64,
    pub blocked_time: f32,
    pub cargo: u32,
    pub queue: u32,
    pub jammed: u32,
    pub down: u32,
    pub capacity: u32,
}

/// Flow-order rank for an operation kind (intake → dispatch), for stable report order.
#[cfg(not(target_arch = "wasm32"))]
pub fn op_flow_order(kind: TileKind) -> u8 {
    match kind {
        TileKind::DockIn => 0,
        TileKind::Depalletizer => 1,
        TileKind::Source => 2,
        TileKind::Singulator => 3,
        // Sits between induction and sorting: goods ride it up to the mezzanine.
        TileKind::Lift => 4,
        TileKind::Scanner => 4,
        TileKind::Sorter => 5,
        TileKind::Sink => 6,
        TileKind::Buffer => 7,
        TileKind::Seal => 8,
        TileKind::Palletizer => 9,
        TileKind::ShipBuffer => 10,
        TileKind::DockOut => 11,
        TileKind::ManualSort => 12,
        TileKind::ConveyorStraight
            | TileKind::ConveyorTurn
            | TileKind::ConveyorTurnCw
            | TileKind::ConveyorTee
            | TileKind::ConveyorTeeMerge
            | TileKind::ConveyorTeeSplit => 13,
        TileKind::Wall | TileKind::Floor => 14,
    }
}

pub struct SimWorld {
    pub time: f32,
    pub speed: Speed,
    pub params: SimParams,
    pub metrics: SimMetrics,
    pub running: bool,
    // BTreeMap (not HashMap) so iteration order is deterministic across processes;
    // several run-time loops draw RNG / schedule events in iteration order, so this
    // is required for `--seed` to reproduce a run bit-for-bit.
    /// §2.6 face turns that happened since the UI last drained this queue.
    ///
    /// The DES itself does not care about them — this exists so the 3D preview
    /// can show a parcel being turned over for a rescan. Filled only while
    /// [`Self::show_face_turns`] is on, so a headless run costs nothing.
    pub face_turns: Vec<FaceTurn>,
    /// When true, record §2.6 face turns into [`Self::face_turns`].
    pub show_face_turns: bool,
    nodes: BTreeMap<NodeId, NodeState>,
    items: BTreeMap<u64, Item>,
    trucks: BTreeMap<u64, Truck>,
    adj: HashMap<NodeId, Vec<(crate::map::Dir, NodeId)>>,
    events: BinaryHeap<Event>,
    next_item_id: u64,
    next_truck_id: u64,
    next_seq: u64,
    rng: SmallRng,
    sinks_by_dir: HashMap<u16, NodeId>,
    /// Logical direction 0..num_directions → physical Sink (chute).
    /// Logical direction → the chutes serving it.
    ///
    /// A direction is not "one chute": the organisers describe one *box* per
    /// direction, with many boxes to a direction, a pallet as an averaged
    /// direction and a gate as a macro-direction (Q&A [38:00], [65:49]). So a
    /// heavy direction can be given a group of chutes, which is what lets the
    /// demand distribution keep its real 80/20 shape — previously `dir_pareto`
    /// had to be flattened to 0.65 because the hottest direction would have
    /// drawn 22.5k items/h onto one indivisible chute.
    dir_to_sinks: HashMap<u16, Vec<NodeId>>,
    /// Outbound trucks that arrived while their gate was busy (§6.1).
    ///
    /// The gate metric the spec cares about is the *queue* of trucks, and it was
    /// unobservable: a truck arriving at a busy gate was simply not created, its
    /// arrival was pushed back, and `truck_queue` therefore read ~0 no matter how
    /// overloaded dispatch was.
    gate_waiting: HashMap<NodeId, u32>,
    /// Chute → the sorter that feeds it (§3а.1 second lap).
    ///
    /// Built once from the graph, because the sorter is *upstream* of the chute
    /// and cannot be found by coordinate: chutes sit at `line_y(i) + r` while the
    /// island's sorter sits at `line_y(i)`, so matching on row only ever worked
    /// for `r == 0` — 10 of 400 directions.
    sink_to_sorter: HashMap<NodeId, NodeId>,
    /// Physical chute ids (Sink.sink_dir) in sorted order.
    chute_sinks: Vec<NodeId>,
    /// Outbound ship buffers (§3а.9).
    ship_buffers: Vec<NodeId>,
    /// Cached BFS next-hop: (from, goal) → first step.
    route_next: HashMap<(NodeId, NodeId), Option<NodeId>>,
    selected_item: Option<u64>,
    sources_fed_by_dock: HashSet<NodeId>,
    dock_ins: Vec<NodeId>,
    dock_outs: Vec<NodeId>,
    history: VecDeque<HistorySample>,
    last_sample_time: f32,
    last_sample_delivered: u64,
    /// Unprocessed sim-time when the per-frame event budget is hit.
    time_debt: f32,
    /// Precomputed direction Pareto CDF (built once at start).
    dir_cdf: Vec<f32>,
    dir_cdf_sum: f32,
    /// Empty KTYa tare available for chute opens (§3а.2).
    tare_pool: u32,
    /// Damaged KTYa waiting to be baled (§4.3, Q&A [67:25]).
    scrap_store: u32,
    /// Empty pallets for palletizer (§3а.8).
    pallet_pool: u32,
    /// Inbound pallets waiting depalletization.
    pallet_buffer: u32,
    /// Live parcels still in the opened-KTYa stage (§2.1), released at singulator/scan.
    kty_stage: u32,
    /// Nonsort parcels staged by direction cluster before rollcage spawn (§3б).
    rollcage_staging: HashMap<u16, u32>,
    /// Cached machine nodes for aggregate routing.
    seal_nodes: Vec<NodeId>,
    palletizer_nodes: Vec<NodeId>,
    singulator_nodes: Vec<NodeId>,
    /// Directions currently accumulating on each palletizer (§3а.8).
    palletizer_dirs: BTreeMap<NodeId, Vec<u16>>,
    /// Parcel item counts stacked on each palletizer before flush.
    palletizer_items: BTreeMap<NodeId, u32>,
    /// Erector unavailable until this sim time (§4.4).
    erector_down_until: f32,
    erector_next_fail_at: f32,
    /// Shared conveyor-circuit jam (§1.4 / §3а.5).
    conv_next_fail_at: f32,
    conv_down_until: f32,
    /// Free AMR robots (§3а.7).
    amr_free: u32,
    /// Sealed KTYa waiting for an AMR trip.
    amr_queue: VecDeque<u64>,
    /// Ship buffer pallet stock: (direction, item_count) FIFO.
    ship_pallets: VecDeque<(u16, u32)>,
    /// Ship buffer rollcage stock: (cluster, item_count) FIFO.
    ship_rollcages: VecDeque<(u16, u32)>,
    /// Sealed KTYa waiting for in-buffer palletization (no palletizer tile).
    ship_ktya_pending: VecDeque<(u16, u32)>,
    /// Reserved arrival slots: items currently Moving toward a node (§conveyor race).
    inbound_reserved: HashMap<NodeId, u32>,
    /// Coalesce TryDepart: node → soonest scheduled wake time.
    pending_depart: HashMap<NodeId, f32>,
    /// Coalesce FlushChute: sink → soonest scheduled flush time.
    pending_flush: HashMap<NodeId, f32>,
    /// Chutes hard-blocked on a shared resource (tare / live-cap / pick-belt slot),
    /// drained by one periodic FlushSweep instead of N self-perpetuating polls.
    flush_pending: BTreeSet<NodeId>,
    flush_sweep_armed: bool,
}

impl Default for SimWorld {
    fn default() -> Self {
        Self {
            time: 0.0,
            speed: Speed::Paused,
            params: SimParams::default(),
            metrics: SimMetrics::default(),
            running: false,
            face_turns: Vec::new(),
            show_face_turns: false,
            nodes: BTreeMap::new(),
            items: BTreeMap::new(),
            trucks: BTreeMap::new(),
            adj: HashMap::new(),
            events: BinaryHeap::new(),
            next_item_id: 1,
            next_truck_id: 1,
            next_seq: 1,
            rng: SmallRng::seed_from_u64(42),
            sinks_by_dir: HashMap::new(),
            dir_to_sinks: HashMap::new(),
            gate_waiting: HashMap::new(),
            sink_to_sorter: HashMap::new(),
            chute_sinks: Vec::new(),
            ship_buffers: Vec::new(),
            route_next: HashMap::new(),
            selected_item: None,
            sources_fed_by_dock: HashSet::new(),
            dock_ins: Vec::new(),
            dock_outs: Vec::new(),
            history: VecDeque::new(),
            last_sample_time: 0.0,
            last_sample_delivered: 0,
            time_debt: 0.0,
            dir_cdf: Vec::new(),
            dir_cdf_sum: 0.0,
            tare_pool: 0,
            scrap_store: 0,
            pallet_pool: 0,
            pallet_buffer: 0,
            kty_stage: 0,
            rollcage_staging: HashMap::new(),
            seal_nodes: Vec::new(),
            palletizer_nodes: Vec::new(),
            singulator_nodes: Vec::new(),
            palletizer_dirs: BTreeMap::new(),
            palletizer_items: BTreeMap::new(),
            erector_down_until: 0.0,
            erector_next_fail_at: 0.0,
            conv_next_fail_at: 0.0,
            conv_down_until: 0.0,
            amr_free: 0,
            amr_queue: VecDeque::new(),
            ship_pallets: VecDeque::new(),
            ship_rollcages: VecDeque::new(),
            ship_ktya_pending: VecDeque::new(),
            inbound_reserved: HashMap::new(),
            pending_depart: HashMap::new(),
            pending_flush: HashMap::new(),
            flush_pending: BTreeSet::new(),
            flush_sweep_armed: false,
        }
    }
}

impl SimWorld {
    pub fn apply(&mut self, cmd: SimCommand) {
        match cmd {
            SimCommand::Start { map, params } => self.start(map, params),
            SimCommand::Stop => {
                let params = self.params.clone();
                let seed = params.rng_seed;
                // The preview mode is a UI preference, not run state: keep it
                // across a stop so the toggle does not silently turn itself off.
                let show_face_turns = self.show_face_turns;
                *self = Self::default();
                self.params = params;
                self.rng = SmallRng::seed_from_u64(seed);
                self.running = false;
                self.speed = Speed::Paused;
                self.show_face_turns = show_face_turns;
            }
            SimCommand::SetSpeed(s) => {
                self.speed = s;
                if s != Speed::Paused {
                    self.running = true;
                }
            }
            SimCommand::SetParams(p) => {
                self.params = p;
                self.rng = SmallRng::seed_from_u64(self.params.rng_seed);
                let (cdf, sum) = build_dir_cdf(&self.params);
                self.dir_cdf = cdf;
                self.dir_cdf_sum = sum;
            }
        }
    }

    fn start(&mut self, map: Map, mut params: SimParams) {
        // Same as Stop: the preview toggle survives a restart.
        let show_face_turns = self.show_face_turns;
        *self = Self::default();
        self.show_face_turns = show_face_turns;

        // Analytics: keep full logical direction space (default 400).
        // Physical sinks are chutes; dirs are mapped onto them — never clamp to chute count.
        if params.num_directions == 0 {
            params.num_directions = 1;
        }

        self.params = params;
        self.rng = SmallRng::seed_from_u64(self.params.rng_seed);
        let (cdf, sum) = build_dir_cdf(&self.params);
        self.dir_cdf = cdf;
        self.dir_cdf_sum = sum;
        self.time_debt = 0.0;
        self.adj = build_adjacency(&map);
        self.running = true;
        self.speed = Speed::X1;

        // Deterministic tile order: HashMap iteration is randomized per process, and
        // per-tile RNG draws below (next_fail_at, and truck/gate scheduling further
        // down) must be assigned identically every run for `--seed` to reproduce.
        let mut ordered_tiles: Vec<&crate::map::Tile> = map.tiles().collect();
        ordered_tiles.sort_by_key(|t| (t.pos.y, t.pos.x));


        for tile in ordered_tiles.iter().copied() {
            if !tile.kind.is_traversable() {
                continue;
            }
            let (wx, wy) = tile.pos.world_center();
            let (fw, fh) = tile.size.footprint();
            let wx = wx + (fw as f32 - 1.0) * TILE_PX * 0.5;
            let wy = wy + (fh as f32 - 1.0) * TILE_PX * 0.5;
            let travel = if tile.kind.is_conveyor() {
                tile.size.travel_seconds(self.params.belt_speed_m_s)
            } else {
                0.05
            };
            let capacity = if tile.kind == TileKind::Sink {
                self.params.cap_chute.max(1)
            } else if tile.kind == TileKind::ShipBuffer {
                self.params.cap_ship_buffer.max(1)
            } else if tile.kind == TileKind::ManualSort {
                // §3б.1: parallel workers need matching holding capacity.
                self.params.n_manual_workers.max(1)
            } else {
                tile.capacity()
            };
            let mtbf = match tile.kind {
                TileKind::Sorter => self.params.mtbf_sort,
                TileKind::Seal => self.params.mtbf_sealer,
                // Conveyor tiles share one circuit clock — never arm per-tile MTBF.
                k if k.is_conveyor() => f32::INFINITY,
                _ => f32::INFINITY,
            };
            let service_s = match tile.kind {
                // §3а.4: t_pickup gates KTYa removal, not per-parcel dwell.
                TileKind::Sink => 0.05,
                TileKind::Singulator => self.params.t_singul.max(0.05),
                // Depal cycle is gated in TruckInRelease; tile is a handoff node.
                TileKind::Depalletizer => 0.05,
                TileKind::ManualSort => {
                    let n = self.params.n_manual_workers.max(1) as f32;
                    (14.4 / n).max(0.05)
                }
                TileKind::Seal => self.params.t_seal.max(0.5),
                TileKind::Palletizer => self.params.t_palletize.max(0.5),
                _ => tile.kind.service_seconds(),
            };
            let ns = NodeState {
                id: tile.node_id(),
                kind: tile.kind,
                capacity,
                queue: VecDeque::new(),
                serving: None,
                travel_s: travel,
                service_s,
                jammed: false,
                down: false,
                down_until: 0.0,
                next_fail_at: self.time + SimParams::sample_exp(mtbf, &mut self.rng),
                throughput: 0,
                blocked_time: 0.0,
                sink_dir: tile.sink_dir,
                cargo: 0,
                fill_target: 0,
                kty_volume_m3: 0.0,
                kty_mass_kg: 0.0,
                soft_flush_at: 0.0,
                soft_flush_gen: 0,
                kty_dmg_pending: false,
                tare_starved: false,
                rollcages: 0,
                ktya_acc: 0,
                wx,
                wy,
            };
            if tile.kind == TileKind::Sink {
                self.sinks_by_dir
                    .entry(tile.sink_dir)
                    .or_insert(tile.node_id());
                self.chute_sinks.push(tile.node_id());
            }
            if tile.kind == TileKind::ShipBuffer {
                self.ship_buffers.push(tile.node_id());
            }
            if tile.kind == TileKind::Seal {
                self.seal_nodes.push(tile.node_id());
            }
            if tile.kind == TileKind::Palletizer {
                self.palletizer_nodes.push(tile.node_id());
            }
            if tile.kind == TileKind::Singulator {
                self.singulator_nodes.push(tile.node_id());
            }
            if tile.kind.is_dock() && tile.kind == TileKind::DockIn {
                self.dock_ins.push(tile.node_id());
            }
            if tile.kind.is_dock() && tile.kind == TileKind::DockOut {
                self.dock_outs.push(tile.node_id());
            }
            self.nodes.insert(tile.node_id(), ns);
        }

        self.chute_sinks.sort_by_key(|id| {
            self.nodes
                .get(id)
                .map(|n| (n.sink_dir, id.0, id.1))
                .unwrap_or((0, 0, 0))
        });
        self.ship_buffers.sort_by_key(|id| (id.0, id.1));
        // Deterministic order for every cached node list that later drives RNG draws
        // (truck arrivals per dock, gate jitter) or first-match routing.
        self.dock_ins.sort_by_key(|id| (id.0, id.1));
        self.dock_outs.sort_by_key(|id| (id.0, id.1));
        self.seal_nodes.sort_by_key(|id| (id.0, id.1));
        self.palletizer_nodes.sort_by_key(|id| (id.0, id.1));
        self.singulator_nodes.sort_by_key(|id| (id.0, id.1));
        self.build_dir_to_sink_map();
        self.build_sink_to_sorter_map();
        self.tare_pool = self.params.init_tare_pool;
        self.pallet_pool = self.params.init_pallet_pool;
        self.pending_depart.clear();
        self.pending_flush.clear();
        self.flush_pending.clear();
        self.flush_sweep_armed = false;
        self.erector_down_until = 0.0;
        self.erector_next_fail_at = self.time
            + self.params.mtbf_erector * self.rng.gen_range(0.5..1.5);
        self.conv_down_until = 0.0;
        self.conv_next_fail_at =
            self.time + SimParams::sample_exp(self.params.mtbf_seconds, &mut self.rng);
        self.amr_free = self.params.n_amr.max(1);
        self.amr_queue.clear();
        self.ship_pallets.clear();
        self.ship_rollcages.clear();
        self.ship_ktya_pending.clear();
        self.rollcage_staging.clear();
        self.palletizer_items.clear();
        self.schedule(self.conv_next_fail_at, EventKind::ConvFail);
        let machine_fails: Vec<(NodeId, f32)> = self
            .nodes
            .values()
            .filter(|n| n.kind == TileKind::Sorter || n.kind == TileKind::Seal)
            .map(|n| (n.id, n.next_fail_at))
            .collect();
        for (id, when) in machine_fails {
            self.schedule(when, EventKind::MachineFail { node: id });
        }
        let erector_dt = (3600.0 / self.params.erector_ktya_per_h.max(1.0)).max(0.1);
        self.schedule(self.time + erector_dt, EventKind::ErectorTick);
        let buy_dt = (3600.0 / self.params.pallet_buy_per_h.max(0.1)).max(0.1);
        self.schedule(self.time + buy_dt, EventKind::PalletBuyTick);

        for &dock in &self.dock_ins.clone() {
            for source in self.sources_reachable_from(dock) {
                self.sources_fed_by_dock.insert(source);
            }
        }

        if !self.dock_ins.is_empty() {
            for &dock in &self.dock_ins.clone() {
                let wait = SimParams::sample_exp(self.params.arr_truck_in, &mut self.rng);
                self.schedule(
                    self.time + wait,
                    EventKind::TruckInArrive { dock },
                );
            }
        }

        for tile in ordered_tiles
            .iter()
            .copied()
            .filter(|t| t.kind == TileKind::Source)
        {
            let source = tile.node_id();
            if self.sources_fed_by_dock.contains(&source) {
                continue;
            }
            self.schedule(
                self.time + 0.01,
                EventKind::Spawn { source },
            );
        }

        if !self.dock_outs.is_empty() {
            for &gate in &self.dock_outs.clone() {
                // First wave arrives quickly so short CLI benches see outbound flow;
                // subsequent gaps use full `arr_truck_out` in on_truck_out_depart.
                let jitter = self.rng.gen_range(0.8..1.2);
                let first = (self.params.arr_truck_out * 0.15 * jitter).clamp(20.0, 600.0);
                self.schedule(
                    self.time + first,
                    EventKind::TruckOutArrive { gate },
                );
            }
        }

        self.last_sample_time = self.time;
        self.last_sample_delivered = 0;
        self.schedule(self.time + HISTORY_INTERVAL, EventKind::SampleHistory);
    }

    /// Assign chutes to directions, giving busy directions more than one.
    ///
    /// Each chute names a direction in `sink_dir`, so the base assignment is one
    /// to one. Spare chutes — and any chute whose direction is duplicated on the
    /// map — accumulate into groups, and a parcel then picks whichever member of
    /// its group can currently take it. That is what makes a real 80/20 demand
    /// split workable: the top direction needs roughly ten times the chute
    /// capacity of the median one, and no single chute can absorb that.
    fn build_dir_to_sink_map(&mut self) {
        self.dir_to_sinks.clear();
        for &id in &self.chute_sinks {
            if let Some(n) = self.nodes.get(&id) {
                self.dir_to_sinks.entry(n.sink_dir).or_default().push(id);
            }
        }

        let n_dirs = self.params.num_directions.max(1) as usize;
        let n_chutes = self.chute_count();
        if n_chutes == 0 {
            return;
        }

        // Directions the map never named. Spread them over the chutes in order,
        // so every direction has somewhere to go even on a hand-drawn map.
        for d in 0..n_dirs {
            let d = d as u16;
            if self.dir_to_sinks.contains_key(&d) {
                continue;
            }
            let idx = ((d as usize) * n_chutes) / n_dirs.max(1);
            let sink = self.chute_sinks[idx.min(n_chutes - 1)];
            self.dir_to_sinks.entry(d).or_default().push(sink);
        }

        // Share out whatever is left over by demand. A direction's weight is its
        // Pareto rank weight, so the head of the distribution collects the spare
        // chutes and the tail keeps its single one.
        let assigned: usize = self.dir_to_sinks.values().map(|v| v.len()).sum();
        if assigned >= n_chutes {
            return;
        }
        let alpha = self.params.dir_pareto.max(0.01);
        let mut spare: Vec<NodeId> = self
            .chute_sinks
            .iter()
            .filter(|id| {
                !self
                    .dir_to_sinks
                    .values()
                    .any(|v| v.contains(id))
            })
            .copied()
            .collect();
        // Hottest direction first; ties broken by index so runs stay reproducible.
        let mut order: Vec<u16> = (0..n_dirs as u16).collect();
        order.sort_by(|a, b| {
            let wa = (*a as f32 + 1.0).powf(-alpha);
            let wb = (*b as f32 + 1.0).powf(-alpha);
            wb.partial_cmp(&wa).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(b))
        });
        let mut i = 0;
        while let Some(sink) = spare.pop() {
            let dir = order[i % order.len()];
            self.dir_to_sinks.entry(dir).or_default().push(sink);
            i += 1;
        }
    }

    /// Walks the graph backwards from every chute to the sorter that feeds it.
    ///
    /// §3а.1: when a chute is blocked the parcel takes another lap through *its*
    /// sorter, so the sim has to know which sorter that is. Deriving it from row
    /// coordinates only worked when the chute happened to sit on the sorter's own
    /// row (`r == 0`), i.e. for 10 of 400 directions; the rest silently fell back
    /// to parking the parcel in the chute's own queue, where it then occupied the
    /// very slot it was waiting for.
    fn build_sink_to_sorter_map(&mut self) {
        self.sink_to_sorter.clear();
        // Reverse adjacency, built once for all chutes.
        let mut incoming: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
        for (from, neighbours) in &self.adj {
            for (_, to) in neighbours {
                incoming.entry(*to).or_default().push(*from);
            }
        }
        for &sink in &self.chute_sinks {
            let mut seen: HashSet<NodeId> = HashSet::new();
            let mut queue: VecDeque<NodeId> = VecDeque::new();
            seen.insert(sink);
            queue.push_back(sink);
            while let Some(node) = queue.pop_front() {
                let Some(prevs) = incoming.get(&node) else {
                    continue;
                };
                // Sorted so the walk is deterministic across processes.
                let mut prevs = prevs.clone();
                prevs.sort_by_key(|n| (n.0, n.1));
                for prev in prevs {
                    if self.nodes.get(&prev).map(|n| n.kind) == Some(TileKind::Sorter) {
                        self.sink_to_sorter.insert(sink, prev);
                        queue.clear();
                        break;
                    }
                    if seen.insert(prev) {
                        queue.push_back(prev);
                    }
                }
                if self.sink_to_sorter.contains_key(&sink) {
                    break;
                }
            }
        }
    }

    /// A chute for `dir` — one that can take a parcel now, if the group has one.
    ///
    /// With several chutes to a direction the choice matters: picking a full one
    /// while a sibling stands empty would send the parcel round the sorter for
    /// no reason. Falls back to the first member so callers that only need
    /// *some* chute for the direction (routing, reporting) still get an answer.
    pub fn sink_for_dir(&self, dir: u16) -> Option<NodeId> {
        if let Some(group) = self.dir_to_sinks.get(&dir) {
            if let Some(open) = group
                .iter()
                .copied()
                .find(|s| self.can_accept_parcel_at_chute(*s))
            {
                return Some(open);
            }
            if let Some(first) = group.first().copied() {
                return Some(first);
            }
        }
        None.or_else(|| {
            if self.chute_sinks.is_empty() {
                None
            } else {
                Some(self.chute_sinks[dir as usize % self.chute_sinks.len()])
            }
        })
    }

    pub fn chute_count(&self) -> usize {
        self.chute_sinks.len()
    }

    fn schedule(&mut self, time: f32, kind: EventKind) {
        let t = time.max(self.time);
        match &kind {
            EventKind::TryDepart { node } => {
                if let Some(&prev) = self.pending_depart.get(node) {
                    // Already waking at the same or an earlier time — skip duplicate.
                    if prev <= t + 1e-3 {
                        return;
                    }
                }
                self.pending_depart.insert(*node, t);
            }
            EventKind::FlushChute { sink } => {
                if let Some(&prev) = self.pending_flush.get(sink) {
                    if prev <= t + 1e-3 {
                        return;
                    }
                }
                self.pending_flush.insert(*sink, t);
            }
            _ => {}
        }
        let seq = self.next_seq;
        self.next_seq += 1;
        self.events.push(Event {
            time: t,
            seq,
            kind,
        });
    }

    pub fn tick(&mut self, dt_real: f32) {
        if !self.running || self.speed == Speed::Paused {
            return;
        }
        let target = self.time + dt_real * self.speed.scale() + self.time_debt;
        self.time_debt = 0.0;
        let complete = self.step_until_budget(target, EVENTS_PER_FRAME);
        if !complete {
            self.time_debt = (target - self.time).clamp(0.0, MAX_TIME_DEBT);
        }
        self.update_item_progress();
        self.update_truck_progress();
    }

    /// Advance until `target_time` with no soft event cap (tests / headless CLI).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn step_until(&mut self, target_time: f32) {
        // Keep draining until the clock reaches the target. A single budget slice
        // can be exhausted by retry storms; looping avoids a stalled sim clock.
        let mut slices = 0u32;
        while self.time + 1e-6 < target_time {
            let complete = self.step_until_budget(target_time, EVENTS_PER_FRAME.max(50_000));
            if complete {
                break;
            }
            slices += 1;
            if slices > 1_000_000 {
                eprintln!(
                    "step_until: abort after {slices} slices at t={:.3} (target {target_time:.3})",
                    self.time
                );
                break;
            }
        }
        self.update_item_progress();
        self.update_truck_progress();
    }

    /// Per-operation-kind aggregate of live node state, sorted in flow order.
    /// Feeds the analytics CSV (per-operation throughput / blocked-time / occupancy).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn op_stats(&self) -> Vec<(TileKind, OpAgg)> {
        let mut by_kind: HashMap<TileKind, OpAgg> = HashMap::new();
        for n in self.nodes.values() {
            let a = by_kind.entry(n.kind).or_default();
            a.nodes += 1;
            a.throughput += n.throughput;
            a.blocked_time += n.blocked_time;
            a.cargo += n.cargo;
            a.queue += n.queue.len() as u32;
            a.jammed += u32::from(n.jammed);
            a.down += u32::from(n.down);
            a.capacity += n.capacity;
        }
        let mut v: Vec<(TileKind, OpAgg)> = by_kind.into_iter().collect();
        // Flow order is the primary key, but several kinds share one rank (all
        // three conveyor kinds are 13). `HashMap` iteration order is randomized
        // per process, so without a tie-breaker those rows would come out in a
        // different order every run and the CSV export would stop being
        // byte-reproducible for a fixed seed. Break ties by label.
        v.sort_by(|(a, _), (b, _)| {
            op_flow_order(*a)
                .cmp(&op_flow_order(*b))
                .then_with(|| a.label().cmp(b.label()))
        });
        v
    }

    /// Lightweight ops counters for CLI / HUD diagnostics.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn ops_diag(&self) -> OpsDiag {
        let inbound_cargo: u32 = self
            .trucks
            .values()
            .filter(|t| t.kind == TruckKind::Inbound)
            .map(|t| t.cargo)
            .sum();
        let inbound_trucks = self
            .trucks
            .values()
            .filter(|t| t.kind == TruckKind::Inbound)
            .count() as u32;
        let outbound_trucks = self
            .trucks
            .values()
            .filter(|t| t.kind == TruckKind::Outbound)
            .count() as u32;
        let ship_cargo: u32 = self
            .ship_buffers
            .iter()
            .filter_map(|id| self.nodes.get(id))
            .map(|n| n.cargo)
            .sum();
        let chute_cargo: u32 = self
            .chute_sinks
            .iter()
            .filter_map(|id| self.nodes.get(id))
            .map(|n| n.cargo)
            .sum();
        let mut live_ktya = 0u32;
        let mut live_pallets = 0u32;
        for it in self.items.values() {
            match it.payload {
                Payload::Ktya { .. } => live_ktya += 1,
                Payload::Pallet { .. } => live_pallets += 1,
                _ => {}
            }
        }
        OpsDiag {
            tare_pool: self.tare_pool,
            pallet_pool: self.pallet_pool,
            pallet_buffer: self.pallet_buffer,
            kty_stage: self.kty_stage,
            kty_stage_cap: self.kty_stage_parcel_cap(),
            scrap_store: self.scrap_store,
            scrap_store_cap: self.params.cap_scrap_store,
            tare_store_cap: self.params.cap_tare_store,
            inbound_trucks,
            inbound_cargo,
            outbound_trucks,
            ship_cargo,
            ship_pending: self.ship_pallets.len() as u32 + self.ship_rollcages.len() as u32,
            chute_cargo,
            live_ktya,
            live_pallets,
            conv_down: self.time < self.conv_down_until,
            events_queued: self.events.len() as u32,
        }
    }

    /// Returns `true` if the target was reached within the event budget.
    fn step_until_budget(&mut self, target_time: f32, budget: u32) -> bool {
        let mut guard = 0u32;
        while let Some(ev) = self.events.peek() {
            if ev.time > target_time {
                break;
            }
            if guard >= budget {
                return false;
            }
            let ev = self.events.pop().unwrap();
            self.time = ev.time;
            self.handle(ev.kind);
            guard += 1;
        }
        self.time = target_time;
        true
    }

    fn on_conv_fail(&mut self) {
        if self.time < self.conv_down_until {
            return;
        }
        let repair =
            SimParams::sample_lognormal(self.params.repair_seconds, 0.4, &mut self.rng);
        self.conv_down_until = self.time + repair;
        self.set_conveyors_down(true);
        self.schedule(self.conv_down_until, EventKind::ConvRepairDone);
    }

    fn on_conv_repair_done(&mut self) {
        self.set_conveyors_down(false);
        let gap = SimParams::sample_exp(self.params.mtbf_seconds, &mut self.rng);
        self.conv_next_fail_at = self.time + gap;
        self.schedule(self.conv_next_fail_at, EventKind::ConvFail);
    }

    fn on_machine_fail(&mut self, node: NodeId) {
        let kind = self.nodes.get(&node).map(|n| n.kind);
        let Some(kind) = kind else {
            return;
        };
        if !matches!(kind, TileKind::Sorter | TileKind::Seal) {
            return;
        }
        if self.nodes.get(&node).map(|n| n.down).unwrap_or(true) {
            return;
        }
        let repair_mean = if kind == TileKind::Sorter {
            self.params.mttr_sort
        } else {
            self.params.mttr_sealer
        };
        let repair = SimParams::sample_lognormal(repair_mean, 0.4, &mut self.rng);
        if let Some(n) = self.nodes.get_mut(&node) {
            n.down = true;
            n.jammed = true;
            n.down_until = self.time + repair;
        }
        self.schedule(self.time + repair, EventKind::RepairDone { node });
    }

    fn on_machine_repair_done(&mut self, node: NodeId) {
        let kind = self.nodes.get(&node).map(|n| n.kind);
        if let Some(n) = self.nodes.get_mut(&node) {
            n.down = false;
            n.jammed = n.queue.len() as u32 >= n.capacity;
        }
        self.schedule(self.time + 0.01, EventKind::TryDepart { node });
        let mtbf = match kind {
            Some(TileKind::Sorter) => self.params.mtbf_sort,
            Some(TileKind::Seal) => self.params.mtbf_sealer,
            _ => return,
        };
        let gap = SimParams::sample_exp(mtbf, &mut self.rng);
        if let Some(n) = self.nodes.get_mut(&node) {
            n.next_fail_at = self.time + gap;
        }
        self.schedule(self.time + gap, EventKind::MachineFail { node });
    }

    fn set_conveyors_down(&mut self, down: bool) {
        let mut wake = Vec::new();
        for n in self.nodes.values_mut() {
            if !n.kind.is_conveyor() {
                continue;
            }
            n.down = down;
            if down {
                n.jammed = true;
            } else {
                let occ = n.queue.len() as u32 + u32::from(n.serving.is_some());
                n.jammed = occ >= n.capacity;
                if !n.queue.is_empty() {
                    wake.push(n.id);
                }
            }
        }
        for id in wake {
            self.schedule(self.time + 0.01, EventKind::TryDepart { node: id });
        }
    }

    fn handle(&mut self, kind: EventKind) {
        match kind {
            EventKind::Spawn { source } => self.on_spawn(source),
            EventKind::TryDepart { node } => {
                self.pending_depart.remove(&node);
                self.on_try_depart(node);
            }
            EventKind::Arrive { item, node } => self.on_arrive(item, node),
            EventKind::ServiceDone { item, node } => self.on_service_done(item, node),
            EventKind::RepairDone { node } => self.on_machine_repair_done(node),
            EventKind::TruckInArrive { dock } => self.on_truck_in_arrive(dock),
            EventKind::TruckInWork { truck } => self.on_truck_in_work(truck),
            EventKind::TruckInRelease { truck } => self.on_truck_in_release(truck),
            EventKind::TruckInDepart { truck } => self.on_truck_in_depart(truck),
            EventKind::TruckOutArrive { gate } => self.on_truck_out_arrive(gate),
            EventKind::TruckOutWork { truck } => self.on_truck_out_work(truck),
            EventKind::TruckOutLoad { truck } => self.on_truck_out_load(truck),
            EventKind::TruckOutDepart { truck } => self.on_truck_out_depart(truck),
            EventKind::SampleHistory => self.on_sample_history(),
            EventKind::ErectorTick => self.on_erector_tick(),
            EventKind::PalletBuyTick => self.on_pallet_buy_tick(),
            EventKind::FlushChute { sink } => {
                self.pending_flush.remove(&sink);
                self.try_flush_chute(sink);
            }
            EventKind::FlushSweep => self.on_flush_sweep(),
            EventKind::FlushPalletizer { node } => self.on_flush_palletizer(node),
            EventKind::FlushRollcage { cluster } => self.try_spawn_rollcage(cluster),
            EventKind::ConvFail => self.on_conv_fail(),
            EventKind::ConvRepairDone => self.on_conv_repair_done(),
            EventKind::MachineFail { node } => self.on_machine_fail(node),
            EventKind::AmrMissionDone { items } => self.on_amr_mission_done(items),
            EventKind::PackRollcage { cluster } => self.on_pack_rollcage(cluster),
        }
    }

    fn on_erector_tick(&mut self) {
        let dt = (3600.0 / self.params.erector_ktya_per_h.max(1.0)).max(0.1);
        if self.time >= self.erector_next_fail_at && self.time >= self.erector_down_until {
            self.erector_down_until =
                self.time + SimParams::sample_lognormal(self.params.mttr_erector, 0.4, &mut self.rng);
            self.erector_next_fail_at =
                self.erector_down_until + SimParams::sample_exp(self.params.mtbf_erector, &mut self.rng);
        }
        // Empty tare occupies floor, so the erectors stop when the store is
        // full rather than making boxes into thin air (Q&A [67:25]). The cap is
        // the yard's own capacity now, not a multiple of the starting pool.
        if self.time >= self.erector_down_until && self.tare_pool < self.params.cap_tare_store {
            self.tare_pool = self.tare_pool.saturating_add(1);
            self.metrics.erector_made += 1;
        }
        // The baler works the damaged pile down at its own rate. Without it the
        // pile is a number that only grows; with it the floor it needs is
        // bounded and visible.
        let baled = (self.params.scrap_bale_per_h * dt / 3600.0).round() as u32;
        self.scrap_store = self.scrap_store.saturating_sub(baled.max(1));
        self.schedule(self.time + dt, EventKind::ErectorTick);
    }

    fn on_pallet_buy_tick(&mut self) {
        let dt = (3600.0 / self.params.pallet_buy_per_h.max(0.1)).max(0.1);
        self.pallet_pool = self.pallet_pool.saturating_add(1);
        self.schedule(self.time + dt, EventKind::PalletBuyTick);
        // Wake ship/palletizer waiting on empty pallets.
        for &p in &self.palletizer_nodes.clone() {
            if self.nodes.get(&p).map(|n| n.jammed).unwrap_or(false) {
                let _ = self.try_flush_palletizer(p);
                self.schedule(self.time + 0.001, EventKind::TryDepart { node: p });
            }
        }
        for &ship in &self.ship_buffers.clone() {
            self.try_flush_ship_ktya_acc(ship);
        }
    }

    fn push_log(&mut self, item_id: u64, msg: String) {
        if self.selected_item != Some(item_id) {
            return;
        }
        if let Some(it) = self.items.get_mut(&item_id) {
            it.log.push(msg);
            if it.log.len() > 64 {
                let n = it.log.len() - 64;
                it.log.drain(0..n);
            }
        }
    }

    fn on_spawn(&mut self, source: NodeId) {
        let interval = 1.0 / self.params.spawn_rate.max(0.01);
        let jitter = self.rng.gen_range(0.8..1.2);
        self.schedule(
            self.time + interval * jitter,
            EventKind::Spawn { source },
        );

        let Some(node) = self.nodes.get(&source) else {
            return;
        };
        if node.down || node.queue.len() as u32 >= node.capacity {
            return;
        }

        self.spawn_item_at(source);
        self.schedule(self.time + 0.001, EventKind::TryDepart { node: source });
    }

    fn spawn_item_at(&mut self, source: NodeId) -> Option<u64> {
        if self.items.len() >= self.params.live_items_soft_cap() {
            return None;
        }
        let attrs = generate_item_attrs_cdf(
            &self.params,
            &self.dir_cdf,
            self.dir_cdf_sum,
            &mut self.rng,
        );
        let id = self.next_item_id;
        self.next_item_id += 1;
        let item = Item {
            id,
            payload: Payload::Parcel,
            attrs,
            node: source,
            progress: 0.0,
            hop_start: self.time,
            hop_duration: 0.0,
            from: None,
            to: None,
            state: ItemState::Queued,
            served_at: None,
            pending_rescan: false,
            rescan_at: None,
            passed_manual: false,
            is_misload: false,
            released_kty_stage: false,
            lap_hold: false,
            log: Vec::new(),
        };
        if item.attrs.is_nonsort {
            self.metrics.nonsort += 1;
        }
        self.metrics.spawned += 1;
        self.items.insert(id, item);
        if let Some(n) = self.nodes.get_mut(&source) {
            n.queue.push_back(id);
            n.jammed = n.queue.len() as u32 >= n.capacity;
        }
        Some(id)
    }

    fn on_truck_in_arrive(&mut self, dock: NodeId) {
        if !self.nodes.contains_key(&dock) {
            return;
        }
        if self.truck_at_dock(dock).is_some() {
            let wait = SimParams::sample_exp(self.params.arr_truck_in, &mut self.rng) * 0.25;
            self.schedule(
                self.time + wait,
                EventKind::TruckInArrive { dock },
            );
            return;
        }

        let id = self.next_truck_id;
        self.next_truck_id += 1;
        let truck = Truck {
            id,
            kind: TruckKind::Inbound,
            dock,
            phase: TruckPhase::Approaching,
            progress: 0.0,
            hop_start: self.time,
            hop_duration: APPROACH_SECS,
            cargo: self.params.items_per_truck_in,
            pallets: 0,
            rollcages: 0,
            capacity_pallets: 0,
            capacity_rollcages: 0,
            ktya_left_in_pallet: 0,
            items_since_open: 0,
            next_open_at: 0.0,
            unwrap_dmg_kty: false,
            open_dmg_items: Vec::new(),
            current_kty_target: 0,
            target_dir: 0,
            wx: 0.0,
            wy: 0.0,
        };
        self.trucks.insert(id, truck);
        self.schedule(self.time + APPROACH_SECS, EventKind::TruckInWork { truck: id });
    }

    fn on_truck_in_work(&mut self, truck_id: u64) {
        let Some(truck) = self.trucks.get_mut(&truck_id) else {
            return;
        };
        truck.phase = TruckPhase::Working;
        truck.progress = 0.0;
        truck.hop_start = self.time;
        let unload = self.params.sample_t_unload(&mut self.rng);
        truck.hop_duration = unload;
        // Spec §1.1: unload stretches ~40 min; feed Source gradually, not as one dump.
        self.schedule(
            self.time + 0.001,
            EventKind::TruckInRelease { truck: truck_id },
        );
        self.schedule(
            self.time + unload,
            EventKind::TruckInDepart { truck: truck_id },
        );
    }

    fn on_truck_in_release(&mut self, truck_id: u64) {
        let Some(truck) = self.trucks.get(&truck_id) else {
            return;
        };
        if truck.phase != TruckPhase::Working || truck.cargo == 0 {
            return;
        };
        if self.kty_stage >= self.kty_stage_parcel_cap() {
            self.schedule(
                self.time + 0.3,
                EventKind::TruckInRelease { truck: truck_id },
            );
            return;
        }
        // Keep slack on belts so merge tees do not gridlock (no empty slot → no flow).
        if self.conveyor_live_count() >= self.belt_soft_cap() {
            self.schedule(
                self.time + 0.4,
                EventKind::TruckInRelease { truck: truck_id },
            );
            return;
        }
        if self.time < truck.next_open_at {
            self.schedule(
                self.time + 0.1,
                EventKind::TruckInRelease { truck: truck_id },
            );
            return;
        }

        let dock = truck.dock;

        let Some(intake) = self.best_intake_from(dock) else {
            self.schedule(
                self.time + 0.5,
                EventKind::TruckInRelease { truck: truck_id },
            );
            return;
        };

        let free = self
            .nodes
            .get(&intake)
            .map(|n| n.capacity.saturating_sub(n.queue.len() as u32))
            .unwrap_or(0);
        if free == 0 || self.items.len() >= self.params.live_items_soft_cap() {
            self.schedule(
                self.time + 0.2,
                EventKind::TruckInRelease { truck: truck_id },
            );
            return;
        }

        // Reserve a pallet buffer slot when starting a new physical pallet of KTYa.
        let needs_new_batch = self
            .trucks
            .get(&truck_id)
            .map(|t| {
                t.ktya_left_in_pallet == 0 && t.current_kty_target == 0 && t.items_since_open == 0
            })
            .unwrap_or(false);
        if needs_new_batch && self.pallet_buffer >= self.params.cap_pallet_buffer {
            self.schedule(
                self.time + 0.3,
                EventKind::TruckInRelease { truck: truck_id },
            );
            return;
        }

        if let Some(t) = self.trucks.get_mut(&truck_id) {
            if t.ktya_left_in_pallet == 0 && t.current_kty_target == 0 && t.items_since_open == 0 {
                self.pallet_buffer = self.pallet_buffer.saturating_add(1);
                t.ktya_left_in_pallet = self.params.ktya_per_pallet.max(1);
                // §1.3 unwrap before first KTY of the pallet.
                t.next_open_at = self.time + self.params.t_unwrap.max(0.05);
                self.metrics.waste_units = self.metrics.waste_units.saturating_add(1);
                // §1.3 damage is rolled per KTYa, not here — see the per-box roll
                // in the release path below. Rolling once per pallet under-counted
                // it ~20x (185 pallets/h against 3 700 boxes/h) and a single bool
                // could not have marked more than one box on the pallet anyway.
                self.schedule(
                    self.time + 0.1,
                    EventKind::TruckInRelease { truck: truck_id },
                );
                return;
            }
        }

        let mut spawned = 0u32;
        // Start of a new inbound KTYa: sample fill + roll open damage for THIS box.
        let starting_kty = self
            .trucks
            .get(&truck_id)
            .map(|t| t.items_since_open == 0 && t.current_kty_target == 0)
            .unwrap_or(false);
        if starting_kty {
            let target = self.params.sample_items_per_ktya_in(&mut self.rng);
            // §1.3: the unwrap blade can damage the box itself — one roll per KTYa.
            let unwrap_dmg = self.rng.gen::<f32>() < self.params.p_dmg_unwrap;
            // §1.5: the opening blade can nick the contents. The spec scopes this
            // to a *parcel*, so roll it for each item this box will release rather
            // than once for the box: at 27 items per KTYa a per-box roll produced
            // ~3.7 damaged parcels/h against the ~100/h the parameter describes.
            let dmg_items: Vec<bool> = (0..target)
                .map(|_| self.rng.gen::<f32>() < self.params.p_dmg_open)
                .collect();
            if unwrap_dmg {
                self.metrics.dmg_unwrap += 1;
            }
            if let Some(t) = self.trucks.get_mut(&truck_id) {
                t.current_kty_target = target;
                t.unwrap_dmg_kty = unwrap_dmg;
                t.open_dmg_items = dmg_items;
            }
        }

        if let Some(id) = self.spawn_item_at(intake) {
            spawned = 1;
            self.kty_stage = self.kty_stage.saturating_add(1);
            let force_ns = self
                .trucks
                .get_mut(&truck_id)
                .and_then(|t| t.open_dmg_items.pop())
                .unwrap_or(false);
            if force_ns {
                let mut added = false;
                if let Some(it) = self.items.get_mut(&id) {
                    if !it.attrs.is_nonsort {
                        it.attrs.is_nonsort = true;
                        added = true;
                    }
                }
                self.metrics.dmg_open += 1;
                if added {
                    self.metrics.nonsort += 1;
                }
            }
        }
        if spawned > 0 {
            let mut completed_kty: Option<bool> = None;
            let mut pallet_done = false;
            if let Some(t) = self.trucks.get_mut(&truck_id) {
                t.cargo = t.cargo.saturating_sub(spawned);
                t.items_since_open = t.items_since_open.saturating_add(spawned);
                let target = t.current_kty_target.max(1);
                if t.items_since_open >= target {
                    let force_scrap = t.unwrap_dmg_kty;
                    t.unwrap_dmg_kty = false;
                    t.items_since_open = 0;
                    t.current_kty_target = 0;
                    t.ktya_left_in_pallet = t.ktya_left_in_pallet.saturating_sub(1);
                    // Depal time already paid by inter-item spacing; only t_open between KTYa.
                    t.next_open_at = self.time + self.params.t_open.max(0.05);
                    completed_kty = Some(force_scrap);
                    pallet_done = t.ktya_left_in_pallet == 0;
                }
            }
            if let Some(force_scrap) = completed_kty {
                self.return_inbound_tare(force_scrap);
            }
            if pallet_done {
                self.pallet_buffer = self.pallet_buffer.saturating_sub(1);
                // §5: base assumes reusable; p_pallet_scrap for sensitivity only.
                if self.rng.gen::<f32>() >= self.params.p_pallet_scrap {
                    self.pallet_pool = self.pallet_pool.saturating_add(1);
                }
            }
            self.schedule(self.time + 0.001, EventKind::TryDepart { node: intake });
        }

        let left = self.trucks.get(&truck_id).map(|t| t.cargo).unwrap_or(0);
        if left > 0 {
            // §1.4 depal amortized across KTYa fill; §2.2 tipper gates per-item release.
            let per_kty = self
                .trucks
                .get(&truck_id)
                .map(|t| t.current_kty_target.max(1))
                .unwrap_or_else(|| self.params.items_per_ktya_in.max(1)) as f32;
            let depal_share = self.params.t_depal.max(0.05) / per_kty;
            // Analytics: tipper runs in batch (§2.2 / ROAD §3.2.2) — depal pace only.
            // Interactive: keep per-item tipper so Bevy motion stays visible.
            let interval = if self.params.volume_scale <= 1.0 + f32::EPSILON {
                depal_share.max(0.01)
            } else {
                let tipper =
                    SimParams::sample_lognormal(self.params.t_infeed, 0.25, &mut self.rng);
                depal_share.max(tipper).max(0.01)
            };
            self.schedule(
                self.time + interval,
                EventKind::TruckInRelease { truck: truck_id },
            );
        }
    }

    /// §4.1: empty inbound KTYa inspected → tare pool or scrap.
    fn return_inbound_tare(&mut self, force_scrap: bool) {
        let actually_scrap = force_scrap || self.rng.gen::<f32>() < self.params.p_scrap;
        let mut classified_scrap = actually_scrap;
        if self.rng.gen::<f32>() < self.params.p_vision_err {
            classified_scrap = !classified_scrap;
        }
        if classified_scrap {
            self.metrics.scrap += 1;
            self.scrap_store = self.scrap_store.saturating_add(1);
        } else if self.tare_pool < self.params.cap_tare_store {
            self.tare_pool = self.tare_pool.saturating_add(1);
        } else {
            // Sound, but there is nowhere to stand it: the yard is full. A box
            // with no floor goes to the baler like any other, which is the cost
            // of undersizing the store rather than a number that grows past it.
            self.metrics.scrap += 1;
            self.scrap_store = self.scrap_store.saturating_add(1);
        }
    }

    fn on_truck_in_depart(&mut self, truck_id: u64) {
        let dock = self.trucks.get(&truck_id).map(|t| t.dock);
        let Some(dock) = dock else {
            return;
        };

        if let Some(truck) = self.trucks.get(&truck_id) {
            if truck.phase != TruckPhase::Departing {
                let cargo_left = truck.cargo;
                if cargo_left > 0 {
                    // Still unloading: come back later and check again. Do NOT
                    // start another release chain here.
                    //
                    // `on_truck_in_release` is self-sustaining — every path
                    // schedules exactly one successor — so kicking off a second
                    // one adds a parallel unloading pipeline that never merges
                    // back. This fires on every truck by design (serial release
                    // takes ~53 min against a 40 min `t_unload`), so a fresh
                    // chain was being added every second: measured intake climbed
                    // 7 100 → 25 000 items/h over 35 min instead of settling, and
                    // it bypassed the `cap_kty_stage` / `belt_soft_cap` throttles
                    // those chains individually respect.
                    self.schedule(
                        self.time + 1.0,
                        EventKind::TruckInDepart { truck: truck_id },
                    );
                    return;
                }
                // Truly empty: return tare for any partial open KTYa once.
                if truck.items_since_open > 0 || truck.current_kty_target > 0 {
                    let force_scrap = truck.unwrap_dmg_kty;
                    if let Some(t) = self.trucks.get_mut(&truck_id) {
                        t.items_since_open = 0;
                        t.current_kty_target = 0;
                        t.unwrap_dmg_kty = false;
                    }
                    self.return_inbound_tare(force_scrap);
                }
                if self
                    .trucks
                    .get(&truck_id)
                    .map(|t| t.ktya_left_in_pallet > 0)
                    .unwrap_or(false)
                {
                    self.pallet_buffer = self.pallet_buffer.saturating_sub(1);
                    if self.rng.gen::<f32>() >= self.params.p_pallet_scrap {
                        self.pallet_pool = self.pallet_pool.saturating_add(1);
                    }
                }
                if let Some(truck) = self.trucks.get_mut(&truck_id) {
                    truck.phase = TruckPhase::Departing;
                    truck.progress = 0.0;
                    truck.hop_start = self.time;
                    truck.hop_duration = DEPART_SECS;
                    truck.cargo = 0;
                    truck.ktya_left_in_pallet = 0;
                }
                self.schedule(
                    self.time + DEPART_SECS,
                    EventKind::TruckInDepart { truck: truck_id },
                );
                return;
            }
        }

        if self.trucks.remove(&truck_id).is_some() {
            self.metrics.trucks_in_done += 1;
        }
        let wait = SimParams::sample_exp(self.params.arr_truck_in, &mut self.rng);
        self.schedule(
            self.time + wait,
            EventKind::TruckInArrive { dock },
        );
    }

    fn on_truck_out_arrive(&mut self, gate: NodeId) {
        if !self.nodes.contains_key(&gate) {
            return;
        }
        let available = self.outbound_cargo_available(gate);
        if available == 0 {
            let jitter = self.rng.gen_range(0.8..1.2);
            self.schedule(
                self.time + self.params.arr_truck_out * jitter * 0.5,
                EventKind::TruckOutArrive { gate },
            );
            return;
        }
        if self.truck_at_dock(gate).is_some() {
            // Gate busy: the truck waits rather than vanishing. Counting it is
            // the whole point of §6.1 — dispatch is the predicted bottleneck
            // (rho ~ 103%), and a queue that can never form hides exactly that.
            *self.gate_waiting.entry(gate).or_insert(0) += 1;
            let jitter = self.rng.gen_range(0.8..1.2);
            self.schedule(
                self.time + self.params.arr_truck_out * jitter * 0.25,
                EventKind::TruckOutArrive { gate },
            );
            return;
        }
        // A slot opened up: this arrival consumes one waiting truck, if any.
        if let Some(waiting) = self.gate_waiting.get_mut(&gate) {
            *waiting = waiting.saturating_sub(1);
        }

        let id = self.next_truck_id;
        self.next_truck_id += 1;
        let load_secs = self.params.sample_t_load(&mut self.rng);
        let target_dir = roll_direction_cdf(
            &self.dir_cdf,
            self.dir_cdf_sum,
            &mut self.rng,
        );
        let truck = Truck {
            id,
            kind: TruckKind::Outbound,
            dock: gate,
            phase: TruckPhase::Approaching,
            progress: 0.0,
            hop_start: self.time,
            hop_duration: APPROACH_SECS,
            cargo: 0,
            pallets: 0,
            rollcages: 0,
            capacity_pallets: self.params.pallets_per_truck_out.max(1),
            capacity_rollcages: self.params.rollcages_per_truck_out.max(1),
            ktya_left_in_pallet: 0,
            items_since_open: 0,
            next_open_at: 0.0,
            unwrap_dmg_kty: false,
            open_dmg_items: Vec::new(),
            current_kty_target: 0,
            target_dir,
            wx: 0.0,
            wy: 0.0,
        };
        self.trucks.insert(id, truck);
        self.schedule(self.time + APPROACH_SECS, EventKind::TruckOutWork { truck: id });
        let _ = load_secs;
    }

    fn on_truck_out_work(&mut self, truck_id: u64) {
        let gate = self.trucks.get(&truck_id).map(|t| t.dock);
        let Some(gate) = gate else {
            return;
        };
        let available = self.outbound_cargo_available(gate);
        if available == 0 {
            self.trucks.remove(&truck_id);
            let jitter = self.rng.gen_range(0.8..1.2);
            self.schedule(
                self.time + self.params.arr_truck_out * jitter * 0.5,
                EventKind::TruckOutArrive { gate },
            );
            return;
        }

        // Prefer a direction that currently has stock; else keep sampled target.
        if let Some(dir) = self.pick_stocked_outbound_dir() {
            if let Some(t) = self.trucks.get_mut(&truck_id) {
                t.target_dir = dir;
            }
        }

        if let Some(truck) = self.trucks.get_mut(&truck_id) {
            truck.phase = TruckPhase::Working;
            truck.progress = 0.0;
            truck.hop_start = self.time;
            truck.hop_duration = self.params.sample_t_load(&mut self.rng).max(0.1);
            truck.cargo = 0;
            truck.pallets = 0;
            truck.rollcages = 0;
        }

        self.schedule(
            self.time + 0.001,
            EventKind::TruckOutLoad { truck: truck_id },
        );
        let load_dur = self
            .trucks
            .get(&truck_id)
            .map(|t| t.hop_duration)
            .unwrap_or(self.params.t_load.max(0.1));
        self.schedule(
            self.time + load_dur,
            EventKind::TruckOutDepart { truck: truck_id },
        );
    }

    fn on_truck_out_load(&mut self, truck_id: u64) {
        let Some(truck) = self.trucks.get(&truck_id) else {
            return;
        };
        if truck.phase != TruckPhase::Working {
            return;
        }
        let gate = truck.dock;
        let can_pallets = truck.pallets < truck.capacity_pallets;
        let can_roll = truck.rollcages < truck.capacity_rollcages;
        if !can_pallets && !can_roll {
            return;
        }

        let (got_p, got_r, items) =
            self.pull_outbound_unit(gate, can_pallets, can_roll, truck.target_dir);
        if got_p > 0 || got_r > 0 {
            if let Some(t) = self.trucks.get_mut(&truck_id) {
                t.pallets = t.pallets.saturating_add(got_p);
                t.rollcages = t.rollcages.saturating_add(got_r);
                t.cargo = t.pallets + t.rollcages;
            }
            self.metrics.delivered = self.metrics.delivered.saturating_add(items as u64);
        }

        let still = self
            .trucks
            .get(&truck_id)
            .map(|t| {
                t.phase == TruckPhase::Working
                    && (t.pallets < t.capacity_pallets || t.rollcages < t.capacity_rollcages)
            })
            .unwrap_or(false);
        let target = self
            .trucks
            .get(&truck_id)
            .map(|t| t.target_dir)
            .unwrap_or(0);
        let can_pallets = self
            .trucks
            .get(&truck_id)
            .map(|t| t.pallets < t.capacity_pallets)
            .unwrap_or(false);
        let can_roll = self
            .trucks
            .get(&truck_id)
            .map(|t| t.rollcages < t.capacity_rollcages)
            .unwrap_or(false);
        if still
            && self.outbound_pullable_for(target, can_pallets, can_roll) > 0
        {
            let load = self
                .trucks
                .get(&truck_id)
                .map(|t| t.hop_duration)
                .unwrap_or(self.params.t_load.max(0.1));
            let slots = (self.params.pallets_per_truck_out.max(1)
                + self.params.rollcages_per_truck_out.max(1)) as f32;
            let interval = (load / slots).max(0.05);
            self.schedule(
                self.time + interval,
                EventKind::TruckOutLoad { truck: truck_id },
            );
        }
    }

    fn on_truck_out_depart(&mut self, truck_id: u64) {
        let gate = self.trucks.get(&truck_id).map(|t| t.dock);
        let Some(gate) = gate else {
            return;
        };

        if let Some(truck) = self.trucks.get(&truck_id) {
            if truck.phase != TruckPhase::Departing {
                if let Some(truck) = self.trucks.get_mut(&truck_id) {
                    truck.phase = TruckPhase::Departing;
                    truck.progress = 0.0;
                    truck.hop_start = self.time;
                    truck.hop_duration = DEPART_SECS;
                }
                self.schedule(
                    self.time + DEPART_SECS,
                    EventKind::TruckOutDepart { truck: truck_id },
                );
                return;
            }
        }

        if self.trucks.remove(&truck_id).is_some() {
            self.metrics.trucks_out_done += 1;
        }
        let jitter = self.rng.gen_range(0.8..1.2);
        self.schedule(
            self.time + self.params.arr_truck_out * jitter,
            EventKind::TruckOutArrive { gate },
        );
    }

    fn on_sample_history(&mut self) {
        let dt = (self.time - self.last_sample_time).max(0.001);
        let delivered_delta = self.metrics.delivered.saturating_sub(self.last_sample_delivered);
        let throughput = delivered_delta as f32 / dt;
        let live_items = self.items.len() as u32;
        let truck_queue = self.count_outbound_queue();
        let (gate_busy, gate_total) = self.gate_stats();
        let gate_util = if gate_total > 0 {
            gate_busy as f32 / gate_total as f32
        } else {
            0.0
        };
        let inbound_trucks = self
            .trucks
            .values()
            .filter(|t| t.kind == TruckKind::Inbound)
            .count() as u32;
        let outbound_trucks = self
            .trucks
            .values()
            .filter(|t| t.kind == TruckKind::Outbound)
            .count() as u32;

        self.history.push_back(HistorySample {
            time: self.time,
            throughput,
            live_items,
            truck_queue,
            gate_util,
            inbound_trucks,
            outbound_trucks,
        });
        while self.history.len() > MAX_HISTORY {
            self.history.pop_front();
        }

        self.last_sample_time = self.time;
        self.last_sample_delivered = self.metrics.delivered;
        self.schedule(self.time + HISTORY_INTERVAL, EventKind::SampleHistory);
    }

    fn on_try_depart(&mut self, node_id: NodeId) {
        let down = self.nodes.get(&node_id).map(|n| n.down).unwrap_or(true);
        if down {
            return;
        }

        let (head, kind, service_s, already_served) = {
            let Some(n) = self.nodes.get(&node_id) else {
                return;
            };
            if n.serving.is_some() {
                return;
            }
            let Some(&id) = n.queue.front() else {
                return;
            };
            let served = self
                .items
                .get(&id)
                .map(|it| it.served_at == Some(node_id))
                .unwrap_or(false);
            (id, n.kind, n.service_s, served)
        };

        // §3а.1: after a blocked-chute second lap, hold on the sorter until the
        // chute can accept — do not bounce sorter↔conveyor forever.
        if self.items.get(&head).map(|it| it.lap_hold).unwrap_or(false) {
            let dir = self
                .items
                .get(&head)
                .map(|it| it.attrs.direction)
                .unwrap_or(0);
            let chute_ok = self
                .sink_for_dir(dir)
                .map(|s| self.can_accept_parcel_at_chute(s))
                .unwrap_or(false);
            if !chute_ok {
                // Rotate so other sorter items are not starved behind a hold.
                if let Some(n) = self.nodes.get_mut(&node_id) {
                    if let Some(id) = n.queue.pop_front() {
                        n.queue.push_back(id);
                    }
                }
                self.schedule(self.time + 0.2, EventKind::TryDepart { node: node_id });
                return;
            }
            if let Some(it) = self.items.get_mut(&head) {
                it.lap_hold = false;
            }
        }

        if service_s > 0.0 && kind != TileKind::Source && !already_served {
            let dur = if kind == TileKind::ManualSort {
                self.params.sample_t_manual(&mut self.rng)
            } else {
                service_s
            };
            if let Some(n) = self.nodes.get_mut(&node_id) {
                n.serving = Some(head);
                n.queue.pop_front();
            }
            if let Some(it) = self.items.get_mut(&head) {
                it.state = ItemState::Serving;
                it.hop_start = self.time;
                it.hop_duration = dur;
                it.progress = 0.0;
            }
            self.push_log(
                head,
                format!("t={:.2} service at {:?}", self.time, node_id),
            );
            self.apply_machine_effects(head, node_id, kind);
            self.schedule(
                self.time + dur,
                EventKind::ServiceDone {
                    item: head,
                    node: node_id,
                },
            );
            return;
        }

        let next = self.pick_next(node_id, head);
        let Some(next_id) = next else {
            // No hop offered. That means either the parcel genuinely has nowhere
            // to go, or its route is real but currently full and the router
            // declined to send it somewhere useless. Only the first is a reason
            // to discard it: dropping a parcel because the sorter ahead was busy
            // for a moment would be a silent loss of goods.
            if self.has_outbound_route(node_id, head) {
                if let Some(n) = self.nodes.get_mut(&node_id) {
                    n.jammed = true;
                    n.blocked_time += 0.25;
                    // Rotate so a sibling with a free branch is not starved.
                    if let Some(id) = n.queue.pop_front() {
                        n.queue.push_back(id);
                    }
                }
                let blocked_for = self
                    .nodes
                    .get(&node_id)
                    .map(|n| n.blocked_time)
                    .unwrap_or(0.0);
                let wait = (0.75 + blocked_for * 0.35).clamp(0.75, 6.0);
                self.schedule(self.time + wait, EventKind::TryDepart { node: node_id });
                return;
            }
            self.drop_item(head, "no outbound route");
            if let Some(n) = self.nodes.get_mut(&node_id) {
                n.queue.pop_front();
                n.jammed = n.queue.len() as u32 >= n.capacity;
            }
            return;
        };

        let dest_cap_full = self
            .nodes
            .get(&next_id)
            .map(|n| n.down || self.node_slot_full(n))
            .unwrap_or(true);
        if dest_cap_full {
            let blocked_for = self
                .nodes
                .get(&node_id)
                .map(|n| n.blocked_time)
                .unwrap_or(0.0);
            // Prolonged merge jam: hop the head toward its real goal so a drain
            // bubble can form (otherwise tees gridlock for hours). Never send
            // outbound KTYa/pallets to sorter/chute — that used to strand the yard.
            if blocked_for > 2.0
                && matches!(
                    kind,
                    TileKind::ConveyorTee
                        | TileKind::ConveyorTeeMerge
                        | TileKind::ConveyorTeeSplit
                        | TileKind::ConveyorStraight
                        | TileKind::ConveyorTurn
                )
            {
                if let Some((dest, skip)) = self.jam_drain_goal(head) {
                    if let Some(n) = self.nodes.get_mut(&node_id) {
                        n.blocked_time = 0.0;
                    }
                    self.teleport_parcel(head, node_id, Some(dest), skip);
                    self.schedule(self.time + 0.05, EventKind::TryDepart { node: node_id });
                    return;
                }
            }
            if let Some(n) = self.nodes.get_mut(&node_id) {
                n.jammed = true;
                n.blocked_time += 0.25;
                // Rotate head so another item can take a free branch on tees.
                if let Some(id) = n.queue.pop_front() {
                    n.queue.push_back(id);
                }
            }
            // Back off while jammed so a full yard does not melt the event queue.
            // One coalesced TryDepart per node (see schedule); keep interval long.
            let wait = (0.75 + blocked_for * 0.35).clamp(0.75, 6.0);
            self.schedule(self.time + wait, EventKind::TryDepart { node: node_id });
            return;
        }

        let travel = self
            .nodes
            .get(&node_id)
            .map(|n| n.travel_s.max(0.05))
            .unwrap_or(0.2);

        if let Some(n) = self.nodes.get_mut(&node_id) {
            n.queue.pop_front();
            n.jammed = n.queue.len() as u32 >= n.capacity;
            n.throughput += 1;
        }
        self.reserve_inbound(next_id);
        if let Some(it) = self.items.get_mut(&head) {
            it.state = ItemState::Moving;
            it.from = Some(node_id);
            it.to = Some(next_id);
            it.node = node_id;
            it.hop_start = self.time;
            it.hop_duration = travel;
            it.progress = 0.0;
        }
        self.push_log(
            head,
            format!("t={:.2} depart {:?} -> {:?}", self.time, node_id, next_id),
        );
        self.schedule(
            self.time + travel,
            EventKind::Arrive {
                item: head,
                node: next_id,
            },
        );
        self.schedule(self.time + 0.001, EventKind::TryDepart { node: node_id });
    }

    fn apply_machine_effects(&mut self, item_id: u64, node: NodeId, kind: TileKind) {
        let mut late_nonsort = false;
        let mut recirc = false;
        let note = {
            let Some(it) = self.items.get_mut(&item_id) else {
                return;
            };
            let mut note: Option<String> = None;
            match kind {
                TileKind::Scanner => {
                    // §2.5 junction: instant nonsort is exclusive of recirc (§2.6).
                    if !it.attrs.is_nonsort
                        && self.rng.gen::<f32>()
                            < scan_nonsort_probability(&it.attrs, &self.params)
                    {
                        it.attrs.is_nonsort = true;
                        late_nonsort = true;
                        note = Some(format!(
                            "t={:.2} scan nonsort gate (size {:.0}mm)",
                            self.time, it.attrs.max_side_mm
                        ));
                    }

                    if it.attrs.is_nonsort {
                        it.pending_rescan = false;
                        it.rescan_at = None;
                        if note.is_none() {
                            note = Some(format!("t={:.2} scan nonsort route", self.time));
                        }
                    } else if it.pending_rescan {
                        // §2.6: rescan success is Bernoulli(p_retry_success), not re-roll noread.
                        if self.rng.gen::<f32>() < self.params.p_retry_success {
                            it.pending_rescan = false;
                            it.rescan_at = None;
                            note = Some(format!("t={:.2} rescan ok", self.time));
                        } else {
                            self.metrics.rescan_fail += 1;
                            it.attrs.retry_count = it.attrs.retry_count.saturating_add(1);
                            if it.attrs.retry_count >= self.params.n_retry {
                                it.attrs.is_nonsort = true;
                                late_nonsort = true;
                                it.pending_rescan = false;
                                it.rescan_at = None;
                                note = Some(format!(
                                    "t={:.2} rescan exhausted -> nonsort",
                                    self.time
                                ));
                            } else {
                                it.pending_rescan = true;
                                it.rescan_at = Some(node);
                                recirc = true;
                                note = Some(format!(
                                    "t={:.2} rescan fail -> recirc {}/{}",
                                    self.time, it.attrs.retry_count, self.params.n_retry
                                ));
                            }
                        }
                    } else {
                        let fail_p = noread_probability(&it.attrs, &self.params);
                        if self.rng.gen::<f32>() < fail_p {
                            self.metrics.noread += 1;
                            // §2.6: first noread opens the retry loop; N_retry counts rescans only.
                            it.pending_rescan = true;
                            it.rescan_at = Some(node);
                            recirc = true;
                            note = Some(format!(
                                "t={:.2} scan no-read -> recirc (retries left {})",
                                self.time, self.params.n_retry
                            ));
                        } else {
                            it.pending_rescan = false;
                            it.rescan_at = None;
                            note = Some(format!("t={:.2} scan ok", self.time));
                        }
                    }
                }
                TileKind::ManualSort => {
                    if self.rng.gen::<f32>() < self.params.p_addr_err {
                        self.metrics.addr_err += 1;
                        note = Some(format!("t={:.2} manual addr_err", self.time));
                    } else {
                        note = Some(format!("t={:.2} manual ok", self.time));
                    }
                }
                TileKind::Sorter => {
                    if matches!(it.payload, Payload::Parcel)
                        && self.rng.gen::<f32>() < self.params.p_misload
                    {
                        self.metrics.misload += 1;
                        it.is_misload = true;
                        // §3б.1: the sorter return flow — misload and falls — is
                        // part of the manual-sort load, so it counts toward
                        // `nonsort`. Only flag a parcel that was not nonsort
                        // already, so one parcel adds at most one to the counter.
                        if !it.attrs.is_nonsort {
                            it.attrs.is_nonsort = true;
                            late_nonsort = true;
                        }
                        it.passed_manual = false;
                        note = Some(format!(
                            "t={:.2} MISLOAD dir={} -> manual",
                            self.time, it.attrs.direction
                        ));
                    }
                    let fall_p = fall_probability(&it.attrs, &self.params);
                    if self.rng.gen::<f32>() < fall_p {
                        self.metrics.fall += 1;
                        if !it.attrs.is_nonsort {
                            it.attrs.is_nonsort = true;
                            late_nonsort = true;
                        }
                        it.passed_manual = false;
                        note = Some(format!("t={:.2} FALL -> nonsort return", self.time));
                    }
                }
                TileKind::Seal => {
                    if let Payload::Ktya { sealed, .. } = &mut it.payload {
                        if self.rng.gen::<f32>() < self.params.p_seal_fail {
                            self.metrics.seal_fail += 1;
                            note = Some(format!("t={:.2} seal fail -> re-serve", self.time));
                        } else {
                            *sealed = true;
                            note = Some(format!("t={:.2} sealed", self.time));
                        }
                    }
                }
                _ => {}
            }
            note
        };
        if late_nonsort {
            self.metrics.late_nonsort += 1;
            self.metrics.nonsort += 1;
        }
        // §2.6: the parcel is about to be turned onto a fresh face for a rescan.
        // Publish it so the 3D preview can show that turn happening.
        if recirc && self.show_face_turns {
            if let Some(it) = self.items.get(&item_id) {
                self.face_turns.push(FaceTurn {
                    item: item_id,
                    shape: it.attrs.shape,
                    retry_count: it.attrs.retry_count,
                });
            }
        }
        if let Some(msg) = note {
            self.push_log(item_id, msg);
        }
    }

    fn on_service_done(&mut self, item: u64, node: NodeId) {
        let kind = self.nodes.get(&node).map(|n| n.kind);
        if let Some(n) = self.nodes.get_mut(&node) {
            n.serving = None;
        }
        if let Some(it) = self.items.get(&item) {
            if it.state == ItemState::Dropped {
                self.drop_item(item, "fallen from sorter");
                self.schedule(self.time + 0.001, EventKind::TryDepart { node });
                return;
            }
        }

        // Singulator §2.3: probabilistic re-feed instead of advancing.
        if kind == Some(TileKind::Singulator) {
            let retry = self
                .items
                .get(&item)
                .filter(|it| matches!(it.payload, Payload::Parcel))
                .map(|it| {
                    self.rng.gen::<f32>() < singul_probability(&it.attrs, &self.params)
                })
                .unwrap_or(false);
            if retry {
                if let Some(it) = self.items.get_mut(&item) {
                    it.served_at = None;
                    it.state = ItemState::Queued;
                }
                if let Some(n) = self.nodes.get_mut(&node) {
                    n.queue.push_front(item);
                }
                self.schedule(self.time + 0.001, EventKind::TryDepart { node });
                return;
            }
            // §2.1: parcel left the opened-KTYa stage once singulated onto the scan line.
            self.release_kty_stage(item);
        }

        if kind == Some(TileKind::Scanner) {
            // Fallback if the map has no singulator upstream of scan.
            self.release_kty_stage(item);
        }

        // Seal fail → re-serve; success → AMR to palletizer (§3а.7).
        if kind == Some(TileKind::Seal) {
            if let Some(it) = self.items.get(&item) {
                if let Payload::Ktya { sealed, .. } = it.payload {
                    if !sealed {
                        if let Some(it) = self.items.get_mut(&item) {
                            it.served_at = None;
                            it.state = ItemState::Queued;
                        }
                        if let Some(n) = self.nodes.get_mut(&node) {
                            n.queue.push_front(item);
                        }
                        self.schedule(self.time + 0.001, EventKind::TryDepart { node });
                        return;
                    }
                    // §3а.7: AMR to palletizer when the fleet path exists.
                    if !self.palletizer_nodes.is_empty() {
                        self.amr_enqueue(item);
                        // Item left the seal cell — wake the line for the next KTYa.
                        self.schedule(self.time + 0.001, EventKind::TryDepart { node });
                        return;
                    }
                    // No palletizer — keep sealed KTYa on-graph toward ship.
                }
            }
        }

        // ManualSort: pack nonsort parcels into direction rollcages (§3б.2).
        // Item is already off the queue (moved into `serving` at service start).
        if kind == Some(TileKind::ManualSort) {
            if let Some(it) = self.items.get(&item) {
                if matches!(it.payload, Payload::Parcel) && it.attrs.is_nonsort {
                    self.stage_nonsort_parcel(item);
                    self.schedule(self.time + 0.001, EventKind::TryDepart { node });
                    return;
                }
            }
        }

        if kind == Some(TileKind::Palletizer) {
            self.absorb_ktya_at_palletizer(item, node);
            self.schedule(self.time + 0.001, EventKind::TryDepart { node });
            return;
        }

        if matches!(kind, Some(TileKind::Sink) | Some(TileKind::ShipBuffer)) {
            self.deliver(item, node);
            self.schedule(self.time + 0.001, EventKind::TryDepart { node });
            return;
        }

        if let Some(n) = self.nodes.get_mut(&node) {
            n.queue.push_front(item);
        }
        if let Some(it) = self.items.get_mut(&item) {
            it.state = ItemState::Queued;
            it.node = node;
            it.served_at = Some(node);
        }
        self.schedule(self.time + 0.001, EventKind::TryDepart { node });
    }

    fn on_arrive(&mut self, item: u64, node: NodeId) {
        // Reservation was taken at depart; always clear it when the hop resolves.
        self.release_inbound(node);

        let dest = self.nodes.get(&node);
        let down = dest.map(|n| n.down).unwrap_or(true);
        let full = dest
            .map(|n| self.node_occupied(n) >= n.capacity)
            .unwrap_or(true);

        if down || full {
            if let Some(n) = self.nodes.get_mut(&node) {
                n.jammed = true;
                n.blocked_time += 0.05;
            }
            let from = self.items.get(&item).and_then(|it| it.from);
            if let Some(from_id) = from {
                if let Some(n) = self.nodes.get_mut(&from_id) {
                    if !n.queue.contains(&item) && n.serving != Some(item) {
                        n.queue.push_back(item);
                    }
                    n.jammed = n.queue.len() as u32 >= n.capacity || down;
                }
                if let Some(it) = self.items.get_mut(&item) {
                    it.node = from_id;
                    it.from = None;
                    it.to = None;
                    it.state = ItemState::Queued;
                    it.progress = 0.0;
                    it.served_at = Some(from_id);
                }
                self.push_log(
                    item,
                    format!(
                        "t={:.2} bounce {:?} <- blocked {:?}",
                        self.time, from_id, node
                    ),
                );
                self.schedule(self.time + 0.15, EventKind::TryDepart { node: from_id });
            } else if down {
                self.drop_item(item, "arrive at down node with no upstream");
            } else {
                // No upstream to bounce to — re-reserve and retry entry.
                self.reserve_inbound(node);
                self.schedule(self.time + 0.05, EventKind::Arrive { item, node });
            }
            return;
        }

        if let Some(n) = self.nodes.get_mut(&node) {
            n.queue.push_back(item);
            n.jammed = n.queue.len() as u32 >= n.capacity;
        }
        if let Some(it) = self.items.get_mut(&item) {
            it.node = node;
            it.from = None;
            it.to = None;
            it.state = ItemState::Queued;
            it.progress = 0.0;
            // New cell → not yet served here (enables §2.6 re-scan after the loop).
            it.served_at = None;
        }
        self.push_log(item, format!("t={:.2} arrive {:?}", self.time, node));
        self.schedule(self.time + 0.001, EventKind::TryDepart { node });
    }

    fn pick_next(&mut self, from: NodeId, item_id: u64) -> Option<NodeId> {
        let neighbors: Vec<NodeId> = self
            .adj
            .get(&from)
            .map(|v| v.iter().map(|(_, n)| *n).collect())
            .unwrap_or_default();
        if neighbors.is_empty() {
            return None;
        }

        let payload = self.items.get(&item_id).map(|i| i.payload).unwrap_or(Payload::Parcel);
        match payload {
            Payload::Parcel => self.pick_next_parcel(from, item_id, &neighbors),
            Payload::Ktya { sealed, .. } => self.pick_next_ktya(from, sealed, &neighbors),
            Payload::Pallet { .. } | Payload::Rollcage { .. } => {
                self.pick_next_to_ship(from, &neighbors)
            }
        }
    }

    fn pick_next_parcel(
        &mut self,
        from: NodeId,
        item_id: u64,
        neighbors: &[NodeId],
    ) -> Option<NodeId> {
        let kind = self.nodes.get(&from).map(|n| n.kind);
        if kind == Some(TileKind::ManualSort) {
            if let Some(it) = self.items.get_mut(&item_id) {
                it.passed_manual = true;
            }
        }

        let (dir, is_nonsort, is_misload, passed_manual, pending_rescan, rescan_at) = self
            .items
            .get(&item_id)
            .map(|i| {
                (
                    i.attrs.direction,
                    i.attrs.is_nonsort,
                    i.is_misload,
                    i.passed_manual,
                    i.pending_rescan,
                    i.rescan_at,
                )
            })
            .unwrap_or((0, false, false, false, false, None));

        if pending_rescan {
            if let Some(scanner) = rescan_at {
                if let Some(next) = self.pick_recirc_next(from, scanner, neighbors) {
                    return Some(next);
                }
            }
        }

        if (is_nonsort || is_misload) && passed_manual {
            return self.pick_next_to_ship(from, neighbors);
        }

        if (is_nonsort || is_misload) && !passed_manual && kind != Some(TileKind::ManualSort) {
            if let Some(manual) = self
                .nodes
                .values()
                .find(|n| n.kind == TileKind::ManualSort)
                .map(|n| n.id)
            {
                if let Some(next) = self.next_toward_free(from, manual) {
                    return Some(next);
                }
            }
            for n in neighbors {
                if self.nodes.get(n).map(|ns| ns.kind) == Some(TileKind::ManualSort) {
                    return Some(*n);
                }
            }
        }

        if is_nonsort || is_misload {
            return neighbors.first().copied();
        }

        if let Some(goal) = self.sink_for_dir(dir) {
            if self.can_accept_parcel_at_chute(goal) {
                if let Some(next) = self.next_toward_free(from, goal) {
                    return self.hop_unless_stuck(next);
                }
                for n in neighbors {
                    if *n == goal {
                        return Some(*n);
                    }
                }
            } else if let Some(sorter) = self.sorter_for_dir(dir) {
                if let Some(next) = self.next_toward_free(from, sorter) {
                    return self.hop_unless_stuck(next);
                }
                for n in neighbors {
                    if self.nodes.get(n).map(|ns| ns.kind) == Some(TileKind::Sorter) {
                        return Some(*n);
                    }
                }
            }
        }
        neighbors.first().copied()
    }

    fn pick_next_ktya(
        &mut self,
        from: NodeId,
        sealed: bool,
        neighbors: &[NodeId],
    ) -> Option<NodeId> {
        let goal = if !sealed {
            self.nearest_machine(from, &self.seal_nodes.clone())
                .or_else(|| self.nearest_machine(from, &self.palletizer_nodes.clone()))
                .or_else(|| self.ship_buffers.first().copied())
        } else if self.palletizer_nodes.is_empty() {
            self.ship_buffers.first().copied()
        } else {
            self.nearest_machine(from, &self.palletizer_nodes.clone())
                .or_else(|| self.ship_buffers.first().copied())
        };
        if let Some(goal) = goal {
            if from != goal {
                if let Some(next) = self.next_toward_free(from, goal) {
                    return Some(next);
                }
            }
        }
        for n in neighbors {
            let nk = self.nodes.get(n).map(|ns| ns.kind);
            if nk == Some(TileKind::Seal)
                || nk == Some(TileKind::Palletizer)
                || nk == Some(TileKind::ShipBuffer)
                || nk == Some(TileKind::Buffer)
            {
                return Some(*n);
            }
        }
        neighbors.first().copied()
    }

    /// Prefer same-island (same Y) reachable machine, else nearest by Manhattan.
    fn nearest_machine(&mut self, from: NodeId, candidates: &[NodeId]) -> Option<NodeId> {
        if candidates.is_empty() {
            return None;
        }
        let mut best: Option<(i32, NodeId)> = None;
        for &c in candidates {
            if c == from {
                return Some(c);
            }
            // Skip unreachable goals.
            if self.next_toward(from, c).is_none() && from != c {
                continue;
            }
            let same_row = if c.1 == from.1 { 0 } else { 10_000 };
            let dist = (c.0 - from.0).abs() + (c.1 - from.1).abs();
            let score = same_row + dist;
            if best.map(|(s, _)| score < s).unwrap_or(true) {
                best = Some((score, c));
            }
        }
        best.map(|(_, id)| id).or_else(|| candidates.first().copied())
    }

    fn pick_next_to_ship(&mut self, from: NodeId, neighbors: &[NodeId]) -> Option<NodeId> {
        if let Some(&ship) = self.ship_buffers.first() {
            if let Some(next) = self.next_toward_free(from, ship) {
                return Some(next);
            }
            for n in neighbors {
                if *n == ship {
                    return Some(*n);
                }
            }
        }
        neighbors.first().copied()
    }

    /// Prefer the conveyor loop north of the scan line; never divert into the sorter while rescanning.
    fn pick_recirc_next(
        &mut self,
        from: NodeId,
        scanner: NodeId,
        neighbors: &[NodeId],
    ) -> Option<NodeId> {
        // The recirculation loop is a local detour around one scanner, so it
        // stays on that scanner's storey.
        let lvl = scanner.2;
        let exit = NodeId(scanner.0 + 1, scanner.1, lvl);
        let loop_ne = NodeId(scanner.0 + 1, scanner.1 - 1, lvl);
        let loop_nw = NodeId(scanner.0 - 1, scanner.1 - 1, lvl);
        let approach = NodeId(scanner.0 - 1, scanner.1, lvl);

        if from == scanner {
            if neighbors.contains(&exit) {
                return Some(exit);
            }
        }
        if from == exit {
            if neighbors.contains(&loop_ne) {
                return Some(loop_ne);
            }
            for n in neighbors {
                if n.1 < from.1 {
                    return Some(*n);
                }
            }
        }
        let goal = if self.nodes.contains_key(&approach) {
            approach
        } else {
            scanner
        };
        if let Some(next) = self.next_toward(from, goal) {
            if self.nodes.get(&next).map(|n| n.kind) != Some(TileKind::Sorter) {
                return Some(next);
            }
        }
        for preferred in [loop_ne, loop_nw, approach, scanner] {
            if neighbors.contains(&preferred) {
                return Some(preferred);
            }
        }
        neighbors
            .iter()
            .copied()
            .find(|n| self.nodes.get(n).map(|ns| ns.kind) != Some(TileKind::Sorter))
    }

    fn next_toward(&mut self, from: NodeId, goal: NodeId) -> Option<NodeId> {
        if from == goal {
            return None;
        }
        if let Some(cached) = self.route_next.get(&(from, goal)) {
            return *cached;
        }
        let mut prev: HashMap<NodeId, Option<NodeId>> = HashMap::new();
        let mut q = VecDeque::new();
        q.push_back(from);
        prev.insert(from, None);
        while let Some(n) = q.pop_front() {
            if n == goal {
                break;
            }
            if let Some(neis) = self.adj.get(&n) {
                for (_, m) in neis {
                    if let std::collections::hash_map::Entry::Vacant(e) = prev.entry(*m) {
                        e.insert(Some(n));
                        q.push_back(*m);
                    }
                }
            }
        }
        let result = if !prev.contains_key(&goal) {
            None
        } else {
            let mut cur = goal;
            let mut hop = None;
            while let Some(Some(p)) = prev.get(&cur).cloned() {
                if p == from {
                    hop = Some(cur);
                    break;
                }
                cur = p;
            }
            hop
        };
        self.route_next.insert((from, goal), result);
        result
    }

    fn requeue_at(&mut self, item: u64, node: NodeId, clear_served: bool) {
        if let Some(n) = self.nodes.get_mut(&node) {
            if !n.queue.contains(&item) {
                n.queue.push_front(item);
            }
            let occ = n.queue.len() as u32 + u32::from(n.serving.is_some());
            n.jammed = occ >= n.capacity;
        }
        if let Some(it) = self.items.get_mut(&item) {
            it.state = ItemState::Queued;
            it.node = node;
            if clear_served {
                it.served_at = None;
            } else {
                it.served_at = Some(node);
            }
        }
        self.schedule(self.time + 0.05, EventKind::TryDepart { node });
    }

    fn deliver(&mut self, item: u64, node: NodeId) {
        let kind = self.nodes.get(&node).map(|n| n.kind);
        let payload = self.items.get(&item).map(|it| it.payload);
        match (kind, payload) {
            (Some(TileKind::Sink), Some(Payload::Parcel)) => {
                self.deliver_parcel_to_chute(item, node);
            }
            (Some(TileKind::ShipBuffer), Some(Payload::Pallet { ktya, items })) => {
                self.accept_pallet_at_ship(item, node, ktya, items);
            }
            (Some(TileKind::ShipBuffer), Some(Payload::Rollcage { items })) => {
                self.accept_rollcage_at_ship(item, node, items);
            }
            (Some(TileKind::ShipBuffer), Some(Payload::Ktya { items, sealed })) => {
                self.accept_ktya_at_ship(item, node, items, sealed);
            }
            _ => {
                // Unknown combo — put back rather than destroy.
                self.requeue_at(item, node, true);
            }
        }
    }

    fn deliver_parcel_to_chute(&mut self, item: u64, sink: NodeId) {
        if self
            .items
            .get(&item)
            .map(|it| it.is_misload || it.attrs.is_nonsort)
            .unwrap_or(true)
        {
            // Sink has no west edge to ManualSort — teleport onto the manual station.
            self.teleport_parcel(item, sink, self.manual_sort_node(), false);
            return;
        }
        if !self.can_accept_parcel_at_chute(sink) {
            let tare_blocked = self
                .nodes
                .get(&sink)
                .map(|n| n.cargo == 0 && self.tare_pool == 0)
                .unwrap_or(false);
            if let Some(n) = self.nodes.get_mut(&sink) {
                if tare_blocked && !n.tare_starved {
                    n.tare_starved = true;
                    self.metrics.tare_empty += 1;
                } else if !tare_blocked {
                    n.tare_starved = false;
                }
            }
            // §3а.1 second lap: no reverse conveyor from sink — bounce to island sorter.
            let dir = self
                .items
                .get(&item)
                .map(|it| it.attrs.direction)
                .unwrap_or(0);
            if let Some(sorter) = self.sorter_for_dir(dir) {
                self.teleport_parcel(item, sink, Some(sorter), true);
            } else {
                // Hold at chute; retry deliver without departing east.
                self.requeue_at(item, sink, true);
                self.schedule(self.time + 0.2, EventKind::TryDepart { node: sink });
            }
            return;
        }

        let (cargo, fill_target) = self
            .nodes
            .get(&sink)
            .map(|n| (n.cargo, n.fill_target))
            .unwrap_or((0, 0));
        let has_open_kty = fill_target > 0 || cargo > 0;

        // §3а.3: the damage roll belongs to the KTYa, not to each parcel dropped
        // into it — `kty_dmg_pending` was decided once when this box was opened.
        // Rolling per parcel turned a 0.3% box risk into 1-(1-p)^24 ≈ 7%, which
        // inflated tare draw (§4.2) and scrap (§4.3) by a factor of ~23.
        let dmg_now = has_open_kty
            && self
                .nodes
                .get(&sink)
                .map(|n| n.kty_dmg_pending)
                .unwrap_or(false);
        if dmg_now {
            if self.tare_pool == 0 {
                if let Some(n) = self.nodes.get_mut(&sink) {
                    if !n.tare_starved {
                        n.tare_starved = true;
                        self.metrics.tare_empty += 1;
                    }
                }
                self.requeue_at(item, sink, true);
                self.schedule(self.time + 0.2, EventKind::TryDepart { node: sink });
                return;
            }
            self.tare_pool = self.tare_pool.saturating_sub(1);
            self.metrics.scrap += 1;
            self.scrap_store = self.scrap_store.saturating_add(1);
            let fill = self
                .params
                .sample_dist_fill(&mut self.rng)
                .max(cargo.saturating_add(1))
                .max(1);
            let soft = self.params.soft_chute_flush_seconds();
            // The replacement box is a new KTYa, so it gets its own damage roll.
            let next_dmg = self.rng.gen::<f32>() < self.params.p_kty_dmg_sort;
            if let Some(n) = self.nodes.get_mut(&sink) {
                n.fill_target = fill;
                n.soft_flush_at = soft.map(|s| self.time + s).unwrap_or(0.0);
                n.soft_flush_gen = 0;
                n.kty_dmg_pending = next_dmg;
            }
            if let Some(s) = soft {
                self.schedule(self.time + s, EventKind::FlushChute { sink });
            }
        }

        let open_new = self
            .nodes
            .get(&sink)
            .map(|n| n.cargo == 0 && n.fill_target == 0)
            .unwrap_or(true);
        if open_new {
            if self.tare_pool == 0 {
                if let Some(n) = self.nodes.get_mut(&sink) {
                    if !n.tare_starved {
                        n.tare_starved = true;
                        self.metrics.tare_empty += 1;
                    }
                }
                self.requeue_at(item, sink, true);
                self.schedule(self.time + 0.2, EventKind::TryDepart { node: sink });
                return;
            }
            // Cap concurrent open KTYa so soft-flush dirs cannot empty §4.2 overnight.
            let open_chutes = self
                .chute_sinks
                .iter()
                .filter(|id| {
                    self.nodes
                        .get(id)
                        .map(|n| n.fill_target > 0)
                        .unwrap_or(false)
                })
                .count() as u32;
            let open_cap = self.params.soft_chute_open_cap(self.tare_pool);
            if open_chutes >= open_cap {
                self.requeue_at(item, sink, true);
                self.schedule(self.time + 0.2, EventKind::TryDepart { node: sink });
                return;
            }
            self.tare_pool = self.tare_pool.saturating_sub(1);
            if let Some(n) = self.nodes.get_mut(&sink) {
                n.tare_starved = false;
            }
            let fill = self.params.sample_dist_fill(&mut self.rng).max(1);
            let soft = self.params.soft_chute_flush_seconds();
            // §3а.3 damage roll: once per box, at open time.
            let dmg = self.rng.gen::<f32>() < self.params.p_kty_dmg_sort;
            if let Some(n) = self.nodes.get_mut(&sink) {
                n.fill_target = fill;
                n.soft_flush_at = soft.map(|s| self.time + s).unwrap_or(0.0);
                n.soft_flush_gen = 0;
                n.kty_dmg_pending = dmg;
            }
            // Soft close (interactive only): ship under-filled KTYa if dir stays sparse.
            if let Some(s) = soft {
                self.schedule(self.time + s, EventKind::FlushChute { sink });
            }
        }

        let (vol, mass) = self
            .items
            .get(&item)
            .map(|it| (it.attrs.volume_m3, it.attrs.mass_kg))
            .unwrap_or((0.0, 0.0));
        self.finish_item(item);
        self.metrics.sorted += 1;
        let params = self.params.clone();
        let ready = {
            let n = self.nodes.get_mut(&sink).unwrap();
            n.cargo = n.cargo.saturating_add(1);
            n.kty_volume_m3 += vol;
            n.kty_mass_kg += mass;
            n.throughput += 1;
            // Closed when the box physically has no room left, or when the
            // nominal count is reached — whichever comes first. The volume test
            // is the real one; `fill_target` remains as an upper guard so a run
            // of tiny goods cannot pack a box indefinitely.
            //
            // The room test lives in `SimParams` so the calibration test and the
            // simulation ask the same question — they had a copy each, and two
            // copies of one rule drift apart.
            params.ktya_is_full(n.kty_volume_m3, n.kty_mass_kg)
                || (n.fill_target > 0 && n.cargo >= n.fill_target)
        };
        // §3а.4: pickup reaction starts when KTYa is full; chute stays blocked until then.
        if ready {
            self.schedule(
                self.time + self.params.t_pickup.max(0.05),
                EventKind::FlushChute { sink },
            );
        }
    }

    /// Move a live parcel from `from` onto `dest` without riding east post-sort belts.
    /// `skip_service`: true for sorter second-lap (re-route only); false for ManualSort (must serve).
    fn teleport_parcel(
        &mut self,
        item: u64,
        from: NodeId,
        dest: Option<NodeId>,
        skip_service: bool,
    ) {
        let Some(dest) = dest else {
            self.requeue_at(item, from, true);
            return;
        };
        let dest_blocked = self
            .nodes
            .get(&dest)
            .map(|n| n.down || self.node_slot_full(n))
            .unwrap_or(true);
        if dest_blocked {
            // Hold at origin until destination has room (do not overfill sorter/manual).
            self.requeue_at(item, from, true);
            self.schedule(self.time + 0.2, EventKind::TryDepart { node: from });
            return;
        }
        if let Some(n) = self.nodes.get_mut(&from) {
            n.queue.retain(|&id| id != item);
            if n.serving == Some(item) {
                n.serving = None;
            }
        }
        if let Some(it) = self.items.get_mut(&item) {
            it.node = dest;
            it.state = ItemState::Queued;
            it.served_at = if skip_service { Some(dest) } else { None };
            // Second-lap teleport onto sorter → hold until chute frees.
            it.lap_hold = skip_service;
            it.from = None;
            it.to = None;
            it.progress = 0.0;
        }
        if let Some(n) = self.nodes.get_mut(&dest) {
            if !n.queue.contains(&item) {
                n.queue.push_back(item);
            }
            let occ = n.queue.len() as u32 + u32::from(n.serving.is_some());
            n.jammed = occ >= n.capacity;
        }
        self.schedule(self.time + 0.001, EventKind::TryDepart { node: dest });
    }

    fn manual_sort_node(&self) -> Option<NodeId> {
        self.nodes
            .values()
            .find(|n| n.kind == TileKind::ManualSort)
            .map(|n| n.id)
    }

    /// Defer a hard-blocked chute to the shared flush-sweep instead of scheduling a
    /// per-chute polling timer (this is what removes the super-linear event growth).
    fn defer_flush(&mut self, sink: NodeId) {
        self.flush_pending.insert(sink);
        self.arm_flush_sweep();
    }

    /// Ensure exactly one FlushSweep is in flight while chutes are waiting.
    fn arm_flush_sweep(&mut self) {
        if !self.flush_sweep_armed && !self.flush_pending.is_empty() {
            self.flush_sweep_armed = true;
            self.schedule(self.time + 0.5, EventKind::FlushSweep);
        }
    }

    /// Service every currently-blocked chute once, then re-arm if any are still stuck.
    /// Cost is O(#stuck) work but only one event per 0.5s — not one event per chute.
    fn on_flush_sweep(&mut self) {
        self.flush_sweep_armed = false;
        let due: Vec<NodeId> = self.flush_pending.iter().copied().collect();
        self.flush_pending.clear();
        for sink in due {
            self.try_flush_chute(sink); // re-inserts via defer_flush if still blocked
        }
        self.arm_flush_sweep();
    }

    fn try_flush_chute(&mut self, sink: NodeId) {
        let (cargo, fill_target, dir) = match self.nodes.get(&sink) {
            Some(n) if n.kind == TileKind::Sink => (n.cargo, n.fill_target, n.sink_dir),
            _ => return,
        };
        if fill_target == 0 {
            // Orphaned remainder waiting for tare to reopen a KTYa.
            if cargo > 0 {
                if self.tare_pool == 0 {
                    self.defer_flush(sink);
                    return;
                }
                self.tare_pool = self.tare_pool.saturating_sub(1);
                let fill = self
                    .params
                    .sample_dist_fill(&mut self.rng)
                    .max(cargo)
                    .max(1);
                let soft = self.params.soft_chute_flush_seconds();
                // Reopening a box for the leftover parcels is a fresh KTYa (§3а.3).
                let dmg = self.rng.gen::<f32>() < self.params.p_kty_dmg_sort;
                if let Some(n) = self.nodes.get_mut(&sink) {
                    n.fill_target = fill;
                    n.soft_flush_at = soft.map(|s| self.time + s).unwrap_or(0.0);
                    n.soft_flush_gen = 0;
                    n.kty_dmg_pending = dmg;
                }
                if cargo >= fill {
                    self.schedule(
                        self.time + self.params.t_pickup.max(0.05),
                        EventKind::FlushChute { sink },
                    );
                } else if let Some(s) = soft {
                    self.schedule(self.time + s, EventKind::FlushChute { sink });
                }
            }
            return;
        }
        let mut fill_target = fill_target;
        if cargo < fill_target {
            let soft_due = self
                .nodes
                .get(&sink)
                .map(|n| n.soft_flush_at > 0.0 && self.time + 1e-3 >= n.soft_flush_at)
                .unwrap_or(false);
            let soft_gen = self
                .nodes
                .get(&sink)
                .map(|n| n.soft_flush_gen)
                .unwrap_or(0);
            let min_soft = if soft_gen >= 2 {
                1
            } else {
                self.params.soft_chute_min_fill(fill_target)
            };
            if cargo >= min_soft && soft_due {
                // Sparse direction: ship the partial KTYa instead of holding forever.
                fill_target = cargo;
                if let Some(n) = self.nodes.get_mut(&sink) {
                    n.fill_target = cargo;
                }
            } else if soft_due {
                // Too empty — defer (gen 0/1) then escalate to ship-any (gen ≥ 2).
                if let Some(s) = self.params.soft_chute_flush_seconds() {
                    if let Some(n) = self.nodes.get_mut(&sink) {
                        n.soft_flush_gen = n.soft_flush_gen.saturating_add(1);
                        n.soft_flush_at = self.time + s;
                    }
                    self.schedule(self.time + s, EventKind::FlushChute { sink });
                }
                return;
            } else {
                return;
            }
        }
        if self.items.len() >= self.params.live_items_soft_cap() {
            self.defer_flush(sink);
            return;
        }
        let spawn_at = self.east_neighbor(sink).unwrap_or(sink);
        let dest_blocked = self
            .nodes
            .get(&spawn_at)
            .map(|n| n.down || self.node_slot_full(n))
            .unwrap_or(true);
        if dest_blocked {
            // Keep cargo in chute until the pick belt has a free slot.
            self.defer_flush(sink);
            return;
        }
        if let Some(n) = self.nodes.get_mut(&sink) {
            // Saturating like every other cargo mutation: `fill_target` is read
            // before several early-return branches that can lower `cargo`, and a
            // debug build would panic on overflow instead of degrading.
            n.cargo = n.cargo.saturating_sub(fill_target);
            n.fill_target = 0;
            n.soft_flush_at = 0.0;
            n.soft_flush_gen = 0;
            // The box left with its contents, so the volume and mass it was
            // holding leave with it. Anything still on the chute belongs to the
            // next box, which is why this is a reset and not a subtraction:
            // partial flushes take whatever was accumulated.
            n.kty_volume_m3 = 0.0;
            n.kty_mass_kg = 0.0;
            // Box is gone; the next one rolls its own §3а.3 damage.
            n.kty_dmg_pending = false;
        }
        self.flush_pending.remove(&sink);
        self.spawn_ktya_from_chute(sink, fill_target, dir);
        // Reopen immediately if remainder parcels stay in the chute.
        self.schedule(self.time + 0.001, EventKind::FlushChute { sink });
    }

    fn spawn_ktya_from_chute(&mut self, sink: NodeId, items: u32, dir: u16) {
        let spawn_at = self.east_neighbor(sink).unwrap_or(sink);
        let id = self.next_item_id;
        self.next_item_id += 1;
        let attrs = ItemAttrs {
            shape: ShapeKind::Korobka,
            direction: dir,
            max_side_mm: 200.0,
            is_nonsort: false,
            bad_barcode: false,
            retry_count: 0,
            // A KTYa is an aggregate: its volume and mass live on the node that
            // filled it, not on these placeholder attributes.
            mass_kg: 0.0,
            volume_m3: 0.0,
            high_value: false,
        };
        let item = Item {
            id,
            payload: Payload::Ktya {
                items,
                sealed: self.seal_nodes.is_empty(),
            },
            attrs,
            node: spawn_at,
            progress: 0.0,
            hop_start: self.time,
            hop_duration: 0.0,
            from: None,
            to: None,
            state: ItemState::Queued,
            served_at: None,
            pending_rescan: false,
            rescan_at: None,
            passed_manual: false,
            is_misload: false,
            released_kty_stage: true,
            lap_hold: false,
            log: Vec::new(),
        };
        self.items.insert(id, item);
        if let Some(n) = self.nodes.get_mut(&spawn_at) {
            n.queue.push_back(id);
            n.jammed = n.queue.len() as u32 >= n.capacity;
        }
        self.schedule(self.time + 0.001, EventKind::TryDepart { node: spawn_at });
    }

    fn absorb_ktya_at_palletizer(&mut self, item: u64, node: NodeId) {
        let (sealed, kty_items, dir) = match self.items.get(&item).map(|it| (it.payload, it.attrs.direction)) {
            Some((Payload::Ktya { sealed, items }, dir)) => (sealed, items, dir),
            _ => {
                self.requeue_at(item, node, true);
                return;
            }
        };
        if !sealed {
            self.requeue_at(item, node, false);
            return;
        }

        let kpp = self.params.ktya_per_pallet.max(1);
        let cargo_now = self.nodes.get(&node).map(|n| n.cargo).unwrap_or(0);
        if cargo_now >= kpp && !self.try_flush_palletizer(node) {
            self.requeue_at(item, node, true);
            return;
        }

        let rule = self.params.consolidation_rule.max(1) as usize;
        let dirs = self.palletizer_dirs.entry(node).or_default();
        let known = dirs.iter().any(|&d| d == dir);
        if !known && dirs.len() >= rule {
            // Prefer a full pallet flush; if dirs are full but cargo < kpp,
            // ship the partial pallet so a new direction set can start
            // (otherwise the foreign KTYa livelocks forever).
            let flushed = if cargo_now >= kpp {
                self.try_flush_palletizer(node)
            } else if cargo_now > 0 {
                self.try_flush_palletizer_partial(node)
            } else {
                self.palletizer_dirs.insert(node, Vec::new());
                true
            };
            if !flushed {
                self.requeue_at(item, node, true);
                return;
            }
        }
        let dirs = self.palletizer_dirs.entry(node).or_default();
        if !dirs.iter().any(|&d| d == dir) {
            dirs.push(dir);
        }

        self.finish_item(item);
        {
            let entry = self.palletizer_items.entry(node).or_insert(0);
            *entry = entry.saturating_add(kty_items);
        }
        let ready = {
            let n = self.nodes.get_mut(&node).unwrap();
            n.cargo = n.cargo.saturating_add(1);
            n.throughput += 1;
            n.cargo >= kpp
        };
        if ready {
            let _ = self.try_flush_palletizer(node);
        } else if let Some(s) = self.params.soft_pallet_flush_seconds() {
            // Sparse interactive: don't wait forever for a full 20-KTYa pallet.
            let due = self.time + s;
            let should_sched = self
                .nodes
                .get(&node)
                .map(|n| n.soft_flush_at <= 0.0 || due + 1e-3 < n.soft_flush_at)
                .unwrap_or(true);
            if should_sched {
                if let Some(n) = self.nodes.get_mut(&node) {
                    n.soft_flush_at = due;
                }
                self.schedule(due, EventKind::FlushPalletizer { node });
            }
        }
    }

    fn on_flush_palletizer(&mut self, node: NodeId) {
        let cargo = self.nodes.get(&node).map(|n| n.cargo).unwrap_or(0);
        if cargo == 0 {
            if let Some(n) = self.nodes.get_mut(&node) {
                n.soft_flush_at = 0.0;
            }
            return;
        }
        let kpp = self.params.ktya_per_pallet.max(1);
        let soft_due = self
            .nodes
            .get(&node)
            .map(|n| n.soft_flush_at > 0.0 && self.time + 1e-3 >= n.soft_flush_at)
            .unwrap_or(false);
        let ok = if cargo >= kpp {
            self.try_flush_palletizer(node)
        } else if soft_due {
            self.try_flush_palletizer_partial(node)
        } else {
            false
        };
        if ok {
            if let Some(n) = self.nodes.get_mut(&node) {
                n.soft_flush_at = 0.0;
            }
        } else if let Some(s) = self.params.soft_pallet_flush_seconds() {
            self.schedule(self.time + s.max(1.0), EventKind::FlushPalletizer { node });
        }
    }

    /// Flush one full outbound pallet (exactly `ktya_per_pallet` KTYa).
    fn try_flush_palletizer(&mut self, node: NodeId) -> bool {
        let kpp = self.params.ktya_per_pallet.max(1);
        let cargo = self.nodes.get(&node).map(|n| n.cargo).unwrap_or(0);
        if cargo < kpp {
            return false;
        }
        self.flush_palletizer_cargo(node, kpp)
    }

    /// Ship whatever KTYa are already stacked so consolidation can restart.
    fn try_flush_palletizer_partial(&mut self, node: NodeId) -> bool {
        let cargo = self.nodes.get(&node).map(|n| n.cargo).unwrap_or(0);
        if cargo == 0 {
            self.palletizer_dirs.insert(node, Vec::new());
            return true;
        }
        self.flush_palletizer_cargo(node, cargo)
    }

    /// Where a finished pallet lands when it leaves `node`.
    ///
    /// One definition for both the capacity check and the spawn. They used to
    /// disagree — the check preferred the ship buffer, the spawn preferred the
    /// east neighbour — so `cap_ship_buffer` (§3а.9) was enforced against a node
    /// the pallet never reached, and the belt cell that actually received it grew
    /// an unbounded queue with no backpressure at all.
    fn pallet_spawn_cell(&self, node: NodeId) -> NodeId {
        self.east_neighbor(node)
            .or_else(|| self.ship_buffers.first().copied())
            .unwrap_or(node)
    }

    fn flush_palletizer_cargo(&mut self, node: NodeId, ktya: u32) -> bool {
        if ktya == 0 {
            return false;
        }
        if self.pallet_pool == 0 {
            if let Some(n) = self.nodes.get_mut(&node) {
                n.jammed = true;
            }
            return false;
        }
        let ship_full = self
            .ship_buffers
            .first()
            .and_then(|s| self.nodes.get(s))
            .map(|n| n.cargo >= n.capacity)
            .unwrap_or(true);
        if ship_full {
            if let Some(n) = self.nodes.get_mut(&node) {
                n.jammed = true;
            }
            return false;
        }
        if self.items.len() >= self.params.live_items_soft_cap() {
            if let Some(n) = self.nodes.get_mut(&node) {
                n.jammed = true;
            }
            return false;
        }
        let spawn_at = self.pallet_spawn_cell(node);
        let dest_blocked = self
            .nodes
            .get(&spawn_at)
            .map(|n| n.down || self.node_slot_full(n))
            .unwrap_or(false);
        // ShipBuffer can hold many pallets in cargo; only block live-item cells.
        let dest_is_ship = self
            .nodes
            .get(&spawn_at)
            .map(|n| n.kind == TileKind::ShipBuffer)
            .unwrap_or(false);
        if dest_blocked && !dest_is_ship {
            if let Some(n) = self.nodes.get_mut(&node) {
                n.jammed = true;
            }
            return false;
        }
        self.pallet_pool = self.pallet_pool.saturating_sub(1);
        let cargo_before = self.nodes.get(&node).map(|n| n.cargo).unwrap_or(0);
        if let Some(n) = self.nodes.get_mut(&node) {
            n.cargo = n.cargo.saturating_sub(ktya);
            n.jammed = false;
        }
        let primary_dir = self
            .palletizer_dirs
            .get(&node)
            .and_then(|d| d.first().copied())
            .unwrap_or(0);
        let items_all = self.palletizer_items.get(&node).copied().unwrap_or(0);
        let take_items = if cargo_before == 0 {
            0
        } else {
            ((items_all as u64 * ktya as u64) / cargo_before as u64) as u32
        };
        let left_items = items_all.saturating_sub(take_items);
        if left_items == 0 || self.nodes.get(&node).map(|n| n.cargo).unwrap_or(0) == 0 {
            self.palletizer_items.remove(&node);
            self.palletizer_dirs.insert(node, Vec::new());
        } else {
            self.palletizer_items.insert(node, left_items);
            // Full pallet flush clears dirs; partial also clears so consolidation can restart.
            self.palletizer_dirs.insert(node, Vec::new());
        }
        self.spawn_pallet_from_palletizer(node, ktya, primary_dir, take_items.max(1));
        true
    }

    fn spawn_pallet_from_palletizer(
        &mut self,
        node: NodeId,
        ktya: u32,
        direction: u16,
        items: u32,
    ) {
        let spawn_at = self.pallet_spawn_cell(node);
        let id = self.next_item_id;
        self.next_item_id += 1;
        let item = Item {
            id,
            payload: Payload::Pallet { ktya, items },
            attrs: ItemAttrs {
                shape: ShapeKind::Korobka,
                direction,
                max_side_mm: 0.0,
                is_nonsort: false,
                bad_barcode: false,
                retry_count: 0,
                mass_kg: 0.0,
                volume_m3: 0.0,
                high_value: false,
            },
            node: spawn_at,
            progress: 0.0,
            hop_start: self.time,
            hop_duration: 0.0,
            from: None,
            to: None,
            state: ItemState::Queued,
            served_at: None,
            pending_rescan: false,
            rescan_at: None,
            passed_manual: false,
            is_misload: false,
            released_kty_stage: true,
            lap_hold: false,
            log: Vec::new(),
        };
        self.items.insert(id, item);
        if let Some(n) = self.nodes.get_mut(&spawn_at) {
            n.queue.push_back(id);
            // Keep the cell's jam flag honest. The caller
            // (`flush_palletizer_cargo`) already refuses to spawn into a full
            // cell, so this only records the state the queue is now in — but
            // without it the belt reported "free" while holding a pallet.
            let occ = n.queue.len() as u32 + u32::from(n.serving.is_some());
            n.jammed = occ >= n.capacity;
        }
        self.schedule(self.time + 0.001, EventKind::TryDepart { node: spawn_at });
    }

    fn accept_pallet_at_ship(&mut self, item: u64, node: NodeId, ktya: u32, items: u32) {
        let full = self
            .nodes
            .get(&node)
            .map(|n| n.cargo >= n.capacity)
            .unwrap_or(true);
        if full {
            self.requeue_at(item, node, false);
            return;
        }
        let dir = self
            .items
            .get(&item)
            .map(|it| it.attrs.direction)
            .unwrap_or(0);
        self.finish_item(item);
        if let Some(n) = self.nodes.get_mut(&node) {
            n.cargo = n.cargo.saturating_add(1);
            n.throughput += 1;
            n.jammed = false;
        }
        self.ship_pallets.push_back((dir, items.max(1)));
        let _ = ktya;
        for &p in &self.palletizer_nodes.clone() {
            if self.nodes.get(&p).map(|n| n.jammed).unwrap_or(false) {
                let _ = self.try_flush_palletizer(p);
                self.schedule(self.time + 0.001, EventKind::TryDepart { node: p });
            }
        }
        for &ship in &self.ship_buffers.clone() {
            self.try_flush_ship_ktya_acc(ship);
        }
    }

    fn accept_rollcage_at_ship(&mut self, item: u64, node: NodeId, items: u32) {
        // §3а.9 cap_ship_buffer is pallet slots; rollcages use a separate soft cap.
        let full = self
            .nodes
            .get(&node)
            .map(|n| n.rollcages >= n.capacity)
            .unwrap_or(true);
        if full {
            self.requeue_at(item, node, false);
            return;
        }
        let cluster = self
            .items
            .get(&item)
            .map(|it| it.attrs.direction)
            .unwrap_or(0);
        self.finish_item(item);
        if let Some(n) = self.nodes.get_mut(&node) {
            n.rollcages = n.rollcages.saturating_add(1);
            n.throughput += 1;
        }
        self.ship_rollcages.push_back((cluster, items.max(1)));
    }

    fn accept_ktya_at_ship(&mut self, item: u64, node: NodeId, items: u32, sealed: bool) {
        // Seals present → unsealed KTYa must not skip sealing into the ship buffer.
        //
        // Send it back to a sealer rather than re-queueing here. `requeue_at`
        // with `clear_served` re-serves the buffer, which lands right back in
        // this branch — a livelock burning ~20 events/s forever. Reachable
        // whenever a sealer is down (`mtbf_sealer`), because the KTYa routing
        // fallback accepts ShipBuffer as a next hop regardless of seal state.
        if !sealed && !self.seal_nodes.is_empty() {
            let seal = self
                .nearest_machine(node, &self.seal_nodes.clone())
                .or_else(|| self.seal_nodes.first().copied());
            match seal {
                Some(seal) if seal != node => {
                    self.teleport_parcel(item, node, Some(seal), false);
                }
                // No reachable sealer at all: hold without re-serving, and let the
                // periodic depart sweep retry once the line is back.
                _ => {
                    self.requeue_at(item, node, false);
                    self.schedule(self.time + 1.0, EventKind::TryDepart { node });
                }
            }
            return;
        }
        // No second §3а.6 reseal roll here. A KTYa is born with
        // `sealed = seal_nodes.is_empty()` (see `spawn_ktya_from_chute`), so
        // `!sealed` implies sealers exist — and that case already returned above.
        // The roll that used to sit here was therefore unreachable, and it would
        // have double-counted `seal_fail` against the real roll at the Seal tile
        // the moment anything started spawning unsealed KTYa elsewhere.
        let dir = self
            .items
            .get(&item)
            .map(|it| it.attrs.direction)
            .unwrap_or(0);
        self.finish_item(item);
        {
            let n = self.nodes.get_mut(&node).unwrap();
            n.ktya_acc = n.ktya_acc.saturating_add(1);
        }
        self.ship_ktya_pending.push_back((dir, items.max(1)));
        self.try_flush_ship_ktya_acc(node);
    }

    fn try_flush_ship_ktya_acc(&mut self, node: NodeId) {
        let kpp = self.params.ktya_per_pallet.max(1);
        loop {
            let (acc, cargo, cap) = match self.nodes.get(&node) {
                Some(n) => (n.ktya_acc, n.cargo, n.capacity),
                None => return,
            };
            if acc < kpp {
                return;
            }
            if cargo >= cap || self.pallet_pool == 0 {
                if let Some(n) = self.nodes.get_mut(&node) {
                    n.jammed = true;
                }
                return;
            }
            let mut items_sum = 0u32;
            let mut primary_dir = 0u16;
            for i in 0..kpp {
                if let Some((d, it)) = self.ship_ktya_pending.pop_front() {
                    if i == 0 {
                        primary_dir = d;
                    }
                    items_sum = items_sum.saturating_add(it);
                }
            }
            self.pallet_pool = self.pallet_pool.saturating_sub(1);
            if let Some(n) = self.nodes.get_mut(&node) {
                n.ktya_acc = n.ktya_acc.saturating_sub(kpp);
                n.cargo = n.cargo.saturating_add(1);
                n.jammed = false;
            }
            self.ship_pallets
                .push_back((primary_dir, items_sum.max(1)));
        }
    }

    fn amr_enqueue(&mut self, item: u64) {
        if let Some(it) = self.items.get_mut(&item) {
            it.state = ItemState::Queued;
            it.from = None;
            it.to = None;
            it.progress = 0.0;
        }
        self.amr_queue.push_back(item);
        self.try_dispatch_amr();
    }

    fn try_dispatch_amr(&mut self) {
        let batch_sz = self.params.amr_batch.max(1) as usize;
        while self.amr_free > 0 && !self.amr_queue.is_empty() {
            let n = batch_sz.min(self.amr_queue.len());
            let mut batch = Vec::with_capacity(n);
            for _ in 0..n {
                if let Some(id) = self.amr_queue.pop_front() {
                    batch.push(id);
                }
            }
            if batch.is_empty() {
                break;
            }
            self.amr_free = self.amr_free.saturating_sub(1);
            let mission = self.params.sample_t_amr_mission(&mut self.rng);
            self.schedule(
                self.time + mission,
                EventKind::AmrMissionDone { items: batch },
            );
        }
    }

    fn on_amr_mission_done(&mut self, items: Vec<u64>) {
        self.amr_free = self
            .amr_free
            .saturating_add(1)
            .min(self.params.n_amr.max(1));
        for item in items {
            if !self.items.contains_key(&item) {
                continue;
            }
            let from = self.items.get(&item).map(|it| it.node);
            let dest = from
                .and_then(|f| self.nearest_machine(f, &self.palletizer_nodes.clone()))
                .or_else(|| self.palletizer_nodes.first().copied())
                .or_else(|| self.ship_buffers.first().copied());
            let Some(dest) = dest else {
                self.drop_item(item, "AMR mission with no destination");
                continue;
            };
            if let Some(it) = self.items.get_mut(&item) {
                it.node = dest;
                it.served_at = None;
                it.lap_hold = false;
                it.state = ItemState::Queued;
            }
            if let Some(n) = self.nodes.get_mut(&dest) {
                if !n.queue.contains(&item) {
                    n.queue.push_back(item);
                }
            }
            self.schedule(self.time + 0.001, EventKind::TryDepart { node: dest });
        }
        self.try_dispatch_amr();
    }

    fn stage_nonsort_parcel(&mut self, item: u64) {
        let dir = self
            .items
            .get(&item)
            .map(|it| it.attrs.direction)
            .unwrap_or(0);
        let cluster = self.params.dir_cluster(dir);
        self.finish_item(item);
        let pack = self.params.sample_t_pack(&mut self.rng);
        self.schedule(
            self.time + pack,
            EventKind::PackRollcage { cluster },
        );
    }

    fn on_pack_rollcage(&mut self, cluster: u16) {
        let entry = self.rollcage_staging.entry(cluster).or_insert(0);
        *entry = entry.saturating_add(1);
        self.try_spawn_rollcage(cluster);
    }

    fn try_spawn_rollcage(&mut self, cluster: u16) {
        let need = self.params.rollcage_capacity.max(1);
        let staged = self.rollcage_staging.get(&cluster).copied().unwrap_or(0);
        if staged < need {
            return;
        }
        if self.items.len() >= self.params.live_items_soft_cap() {
            self.schedule(self.time + 0.5, EventKind::FlushRollcage { cluster });
            return;
        }
        let items = need;
        if let Some(v) = self.rollcage_staging.get_mut(&cluster) {
            *v = v.saturating_sub(need);
        }
        let spawn_at = self
            .ship_buffers
            .first()
            .copied()
            .or_else(|| self.manual_sort_node())
            .unwrap_or(NodeId(0, 0, 0));
        let id = self.next_item_id;
        self.next_item_id += 1;
        let roll = Item {
            id,
            payload: Payload::Rollcage { items },
            attrs: ItemAttrs {
                shape: ShapeKind::Korobka,
                direction: cluster,
                max_side_mm: 0.0,
                is_nonsort: true,
                bad_barcode: false,
                retry_count: 0,
                mass_kg: 0.0,
                volume_m3: 0.0,
                high_value: false,
            },
            node: spawn_at,
            progress: 0.0,
            hop_start: self.time,
            hop_duration: 0.0,
            from: None,
            to: None,
            state: ItemState::Queued,
            served_at: None,
            pending_rescan: false,
            rescan_at: None,
            passed_manual: true,
            is_misload: false,
            released_kty_stage: true,
            lap_hold: false,
            log: Vec::new(),
        };
        self.items.insert(id, roll);
        if let Some(n) = self.nodes.get_mut(&spawn_at) {
            n.queue.push_back(id);
        }
        self.schedule(self.time + 0.001, EventKind::TryDepart { node: spawn_at });
        if self.rollcage_staging.get(&cluster).copied().unwrap_or(0) >= need {
            self.schedule(self.time + 0.001, EventKind::FlushRollcage { cluster });
        }
    }

    fn finish_item(&mut self, item: u64) {
        if let Some(mut it) = self.items.remove(&item) {
            // Parcels that skip Scanner (early nonsort → ManualSort) must free the stage slot.
            if matches!(it.payload, Payload::Parcel) && !it.released_kty_stage {
                it.released_kty_stage = true;
                self.kty_stage = self.kty_stage.saturating_sub(1);
            }
            it.state = ItemState::Done;
            if self.selected_item == Some(item) {
                self.selected_item = None;
            }
        }
    }

    fn release_kty_stage(&mut self, item: u64) {
        let Some(it) = self.items.get_mut(&item) else {
            return;
        };
        if !matches!(it.payload, Payload::Parcel) || it.released_kty_stage {
            return;
        }
        it.released_kty_stage = true;
        self.kty_stage = self.kty_stage.saturating_sub(1);
    }

    /// §2.1: `cap_kty_stage` is in KTYa; stage counter tracks parcels.
    fn kty_stage_parcel_cap(&self) -> u32 {
        self.params
            .cap_kty_stage
            .saturating_mul(self.params.items_per_ktya_in.max(1))
    }

    fn node_occupied(&self, n: &NodeState) -> u32 {
        n.queue.len() as u32 + u32::from(n.serving.is_some())
    }

    /// Occupancy including in-flight arrivals reserved at depart time.
    fn node_effective_occ(&self, n: &NodeState) -> u32 {
        self.node_occupied(n)
            + self.inbound_reserved.get(&n.id).copied().unwrap_or(0)
    }

    fn node_slot_full(&self, n: &NodeState) -> bool {
        self.node_effective_occ(n) >= n.capacity
    }

    /// Puts a bare parcel bound for `dir` on `node`. Tests only.
    #[cfg(test)]
    fn spawn_probe_parcel(&mut self, node: NodeId, dir: u16) -> u64 {
        let id = self.next_item_id;
        self.next_item_id += 1;
        let attrs = ItemAttrs {
            shape: ShapeKind::Korobka,
            direction: dir,
            max_side_mm: 200.0,
            is_nonsort: false,
            bad_barcode: false,
            retry_count: 0,
            // A KTYa is an aggregate: its volume and mass live on the node that
            // filled it, not on these placeholder attributes.
            mass_kg: 0.0,
            volume_m3: 0.0,
            high_value: false,
        };
        self.items.insert(
            id,
            Item {
                id,
                payload: Payload::Parcel,
                attrs,
                node,
                progress: 0.0,
                hop_start: self.time,
                hop_duration: 0.0,
                from: None,
                to: None,
                state: ItemState::Queued,
                served_at: None,
                pending_rescan: false,
                rescan_at: None,
                passed_manual: false,
                is_misload: false,
                released_kty_stage: false,
                lap_hold: false,
                log: Vec::new(),
            },
        );
        self.nodes.get_mut(&node).unwrap().queue.push_back(id);
        id
    }

    /// The offered hop, or `None` when taking it would only bounce.
    ///
    /// `next_toward_free` hands back its first choice even when that node is
    /// full — it means "nothing better", not "this will work". Usually setting
    /// off anyway is right: `on_try_depart` re-checks the destination, parks the
    /// parcel and lets the queue drain, and refusing to move there instead
    /// throttles the whole belt (measured: 32321 -> 8709 sorted/h).
    ///
    /// The exception is a parcel standing directly next to its own goal. Then
    /// every neighbour is further from the goal than the parcel already is, so
    /// the detour search in `next_toward_free` finds nothing and returns the
    /// full goal itself; the parcel hops, is refused, falls back to the tee
    /// behind and comes straight round again. That is the orbit — two parcels
    /// shuttling between the tees either side of the scanner with the sorter one
    /// cell away — and the bouncing hid it from the jam machinery, because every
    /// bounce was a *successful* hop that reset `blocked_time`.
    fn hop_unless_stuck(&self, next: NodeId) -> Option<NodeId> {
        let full = self
            .nodes
            .get(&next)
            .map(|n| n.down || self.node_slot_full(n))
            .unwrap_or(false);
        if !full {
            return Some(next);
        }
        // The next cell is full. Setting off anyway is normally right: by the
        // time the parcel arrives the queue has usually moved, and declining
        // every full hop throttles the whole belt (measured: 32321 -> 8709
        // sorted/h when a full next cell always meant waiting).
        //
        // It is wrong when this cell is the parcel's only way forward. Then the
        // hop is refused on arrival, the parcel drops back to the tee behind and
        // comes round again — two parcels circling the tees either side of the
        // scanner while the sorter they want sits one cell away. The bouncing
        // also hid the jam from `on_try_depart`, every bounce being a
        // *successful* hop that reset `blocked_time`, so `jam_drain_goal` never
        // saw the two seconds it needs to break the deadlock.
        // Machines are the cells that refuse: a sorter or a chute admits a
        // parcel only when it has room, so hopping onto a full one is always a
        // wasted trip that ends back where it started. Belt cells are different
        // — a parcel may ride onto one that is momentarily full, because the
        // queue there drains as it travels.
        let refuses_on_arrival = self
            .nodes
            .get(&next)
            .map(|n| !n.kind.is_conveyor())
            .unwrap_or(false);
        (!refuses_on_arrival).then_some(next)
    }

    /// Whether `item` has anywhere to go from `node`, ignoring how busy it is.
    ///
    /// Separates "this parcel is stranded" from "the way ahead is full right
    /// now", which look identical to the router — both make it return no hop —
    /// but mean opposite things: the first is a broken map, the second is
    /// ordinary congestion that clears on its own.
    fn has_outbound_route(&mut self, node: NodeId, item: u64) -> bool {
        if self.adj.get(&node).map(|v| v.is_empty()).unwrap_or(true) {
            return false;
        }
        let Some(it) = self.items.get(&item) else {
            return false;
        };
        match it.payload {
            // A parcel is only really stranded if neither its chute nor its
            // sorter is reachable from here.
            Payload::Parcel => {
                let dir = it.attrs.direction;
                let chute = self.sink_for_dir(dir);
                let sorter = self.sorter_for_dir(dir);
                [chute, sorter].into_iter().flatten().any(|goal| {
                    goal == node || self.next_toward(node, goal).is_some()
                })
            }
            // Everything else just needs somewhere onward to exist.
            _ => true,
        }
    }

    fn reserve_inbound(&mut self, node: NodeId) {
        *self.inbound_reserved.entry(node).or_insert(0) += 1;
    }

    fn release_inbound(&mut self, node: NodeId) {
        let clear = match self.inbound_reserved.get_mut(&node) {
            Some(v) => {
                *v = v.saturating_sub(1);
                *v == 0
            }
            None => false,
        };
        if clear {
            self.inbound_reserved.remove(&node);
        }
    }

    /// Parcels/KTYa sitting on conveyor tiles (straight/turn/tee).
    fn conveyor_live_count(&self) -> u32 {
        self.items
            .values()
            .filter(|it| {
                self.nodes
                    .get(&it.node)
                    .map(|n| n.kind.is_conveyor())
                    .unwrap_or(false)
                    || matches!(it.state, ItemState::Moving)
                        && it
                            .to
                            .and_then(|d| self.nodes.get(&d))
                            .map(|n| n.kind.is_conveyor())
                            .unwrap_or(false)
            })
            .count() as u32
    }

    /// Soft cap: leave ~⅓ slack so merges can drain (ROAD_TO_100K §3 / §4.2.2).
    /// Interactive also clamps to 72 for Bevy sprite budget.
    fn belt_soft_cap(&self) -> u32 {
        let slots: u32 = self
            .nodes
            .values()
            .filter(|n| n.kind.is_conveyor())
            .map(|n| n.capacity)
            .sum();
        let relative = (slots * 2 / 3).max(40);
        if self.params.volume_scale <= 1.0 + f32::EPSILON {
            relative
        } else {
            relative.min(72)
        }
    }

    /// Next hop toward `goal`, preferring a neighbor that still has a free slot.
    fn next_toward_free(&mut self, from: NodeId, goal: NodeId) -> Option<NodeId> {
        let primary = self.next_toward(from, goal)?;
        if self
            .nodes
            .get(&primary)
            .map(|n| !n.down && !self.node_slot_full(n))
            .unwrap_or(false)
        {
            return Some(primary);
        }
        let dist = |a: NodeId| (a.0 - goal.0).abs() + (a.1 - goal.1).abs();
        let from_d = dist(from);
        let neighbors = self.adj.get(&from)?;
        let mut best: Option<(u32, NodeId)> = None;
        for (_, n) in neighbors {
            let Some(ns) = self.nodes.get(n) else {
                continue;
            };
            if ns.down || self.node_slot_full(ns) {
                continue;
            }
            if dist(*n) >= from_d {
                continue;
            }
            let occ = self.node_effective_occ(ns);
            if best.map(|(o, _)| occ < o).unwrap_or(true) {
                best = Some((occ, *n));
            }
        }
        // Returning a full `primary` is deliberate: `on_try_depart` re-checks
        // the destination and parks the parcel, so this is "no better option"
        // rather than a promise the hop will happen. The caller decides whether
        // waiting is preferable — see `adjacent_and_full`.
        best.map(|(_, n)| n).or(Some(primary))
    }

    fn jam_drain_goal(&self, item: u64) -> Option<(NodeId, bool)> {
        let it = self.items.get(&item)?;
        match it.payload {
            Payload::Parcel => {
                let dir = it.attrs.direction;
                let goal = self
                    .sink_for_dir(dir)
                    .filter(|s| self.can_accept_parcel_at_chute(*s))
                    .or_else(|| self.sorter_for_dir(dir))?;
                let skip = self
                    .nodes
                    .get(&goal)
                    .map(|n| n.kind == TileKind::Sorter)
                    .unwrap_or(false);
                Some((goal, skip))
            }
            Payload::Ktya { sealed, .. } => {
                let prefer_free = |nodes: &[NodeId]| {
                    nodes
                        .iter()
                        .copied()
                        .find(|n| {
                            self.nodes
                                .get(n)
                                .map(|ns| !ns.down && !self.node_slot_full(ns))
                                .unwrap_or(false)
                        })
                        .or_else(|| nodes.first().copied())
                };
                let goal = if !sealed {
                    prefer_free(&self.seal_nodes)
                        .or_else(|| prefer_free(&self.palletizer_nodes))
                        .or_else(|| self.ship_buffers.first().copied())
                } else {
                    prefer_free(&self.palletizer_nodes)
                        .or_else(|| self.ship_buffers.first().copied())
                }?;
                Some((goal, false))
            }
            Payload::Pallet { .. } | Payload::Rollcage { .. } => {
                let goal = self.ship_buffers.first().copied()?;
                Some((goal, false))
            }
        }
    }

    fn can_accept_parcel_at_chute(&self, sink: NodeId) -> bool {
        let Some(n) = self.nodes.get(&sink) else {
            return false;
        };
        if n.cargo >= n.capacity || self.node_occupied(n) >= n.capacity {
            return false;
        }
        // Pending soft-cap flush or orphaned remainder without an open KTYa.
        if n.fill_target > 0 && n.cargo >= n.fill_target {
            return false;
        }
        if n.cargo > 0 && n.fill_target == 0 {
            return false;
        }
        if n.cargo == 0 && self.tare_pool == 0 {
            return false;
        }
        true
    }

    /// The sorter feeding `dir`'s chute — public for tests, which pin that every
    /// direction resolves (§3а.1 needs it for the blocked-chute second lap).
    pub fn sorter_for_dir(&self, dir: u16) -> Option<NodeId> {
        let sink = self.sink_for_dir(dir)?;
        self.sink_to_sorter.get(&sink).copied()
    }

    fn east_neighbor(&self, node: NodeId) -> Option<NodeId> {
        self.adj.get(&node).and_then(|v| {
            v.iter()
                .filter(|(_, n)| n.0 > node.0)
                .min_by_key(|(_, n)| n.0 - node.0)
                .map(|(_, n)| *n)
        })
    }

    fn drop_item(&mut self, item: u64, reason: &str) {
        if let Some(it) = self.items.get(&item) {
            if let Some(to) = it.to {
                if matches!(it.state, ItemState::Moving) {
                    self.release_inbound(to);
                }
            }
        }
        let should_release = self
            .items
            .get(&item)
            .map(|it| matches!(it.payload, Payload::Parcel) && !it.released_kty_stage)
            .unwrap_or(false);
        if should_release {
            if let Some(it) = self.items.get_mut(&item) {
                it.released_kty_stage = true;
            }
            self.kty_stage = self.kty_stage.saturating_sub(1);
        }
        if let Some(mut it) = self.items.remove(&item) {
            it.state = ItemState::Dropped;
            let _ = (it, reason);
            self.metrics.dropped += 1;
            if self.selected_item == Some(item) {
                self.selected_item = None;
            }
        }
    }

    fn sources_reachable_from(&self, start: NodeId) -> HashSet<NodeId> {
        let mut found = HashSet::new();
        let mut q = VecDeque::new();
        let mut seen = HashSet::new();
        q.push_back(start);
        seen.insert(start);
        while let Some(n) = q.pop_front() {
            if let Some(ns) = self.nodes.get(&n) {
                if ns.kind == TileKind::Source {
                    found.insert(n);
                }
            }
            if let Some(neis) = self.adj.get(&n) {
                for (_, m) in neis {
                    if seen.insert(*m) {
                        q.push_back(*m);
                    }
                }
            }
        }
        found
    }

    fn best_intake_from(&self, start: NodeId) -> Option<NodeId> {
        if let Some(d) = self.find_kind_from(start, TileKind::Depalletizer) {
            return Some(d);
        }
        self.find_kind_from(start, TileKind::Source)
    }

    fn find_kind_from(&self, start: NodeId, kind: TileKind) -> Option<NodeId> {
        let mut q = VecDeque::new();
        let mut seen = HashSet::new();
        q.push_back(start);
        seen.insert(start);
        while let Some(n) = q.pop_front() {
            if let Some(ns) = self.nodes.get(&n) {
                if ns.kind == kind {
                    return Some(n);
                }
            }
            if let Some(neis) = self.adj.get(&n) {
                for (_, m) in neis {
                    if seen.insert(*m) {
                        q.push_back(*m);
                    }
                }
            }
        }
        None
    }

    fn outbound_cargo_available(&self, _gate: NodeId) -> u32 {
        self.ship_pallets.len() as u32 + self.ship_rollcages.len() as u32
    }

    fn outbound_pullable_for(
        &self,
        target_dir: u16,
        want_pallets: bool,
        want_rollcages: bool,
    ) -> u32 {
        let tc = self.params.dir_cluster(target_dir);
        let mut n = 0u32;
        if want_pallets {
            n += self
                .ship_pallets
                .iter()
                .filter(|(d, _)| *d == target_dir || self.params.dir_cluster(*d) == tc)
                .count() as u32;
        }
        if want_rollcages {
            n += self
                .ship_rollcages
                .iter()
                .filter(|(c, _)| *c == tc)
                .count() as u32;
        }
        n
    }

    fn pick_stocked_outbound_dir(&self) -> Option<u16> {
        self.ship_pallets
            .front()
            .map(|(d, _)| *d)
            .or_else(|| {
                self.ship_rollcages
                    .front()
                    .map(|(c, _)| self.params.cluster_base_dir(*c))
            })
    }

    fn pull_outbound_unit(
        &mut self,
        _gate: NodeId,
        want_pallets: bool,
        want_rollcages: bool,
        target_dir: u16,
    ) -> (u32, u32, u32) {
        let tc = self.params.dir_cluster(target_dir);
        if want_pallets {
            if let Some(idx) = self
                .ship_pallets
                .iter()
                .position(|(d, _)| *d == target_dir || self.params.dir_cluster(*d) == tc)
            {
                if let Some((_d, items)) = self.ship_pallets.remove(idx) {
                    if let Some(ship) = self.ship_buffers.first().copied() {
                        if let Some(n) = self.nodes.get_mut(&ship) {
                            n.cargo = n.cargo.saturating_sub(1);
                        }
                    }
                    return (1, 0, items);
                }
            }
        }
        if want_rollcages {
            if let Some(idx) = self.ship_rollcages.iter().position(|(c, _)| *c == tc) {
                if let Some((_c, items)) = self.ship_rollcages.remove(idx) {
                    if let Some(ship) = self.ship_buffers.first().copied() {
                        if let Some(n) = self.nodes.get_mut(&ship) {
                            n.rollcages = n.rollcages.saturating_sub(1);
                        }
                    }
                    return (0, 1, items);
                }
            }
        }
        (0, 0, 0)
    }

    fn truck_at_dock(&self, dock: NodeId) -> Option<u64> {
        self.trucks
            .values()
            .find(|t| t.dock == dock)
            .map(|t| t.id)
    }

    /// Outbound trucks waiting for a gate (§6.1).
    ///
    /// Two populations: those on the approach (a 1.5 s phase, so nearly always
    /// zero) and those that arrived to a busy gate and are being held. Only the
    /// second one reflects dispatch being overloaded, which is the metric the
    /// spec names as the system-level indicator.
    fn count_outbound_queue(&self) -> u32 {
        let approaching = self
            .trucks
            .values()
            .filter(|t| t.kind == TruckKind::Outbound && t.phase == TruckPhase::Approaching)
            .count() as u32;
        let waiting: u32 = self.gate_waiting.values().sum();
        approaching + waiting
    }

    fn gate_stats(&self) -> (u32, u32) {
        let gate_total = self.dock_outs.len() as u32;
        let gate_busy = self
            .trucks
            .values()
            .filter(|t| {
                t.kind == TruckKind::Outbound
                    && matches!(t.phase, TruckPhase::Working | TruckPhase::Departing)
            })
            .count() as u32;
        (gate_busy, gate_total.max(1))
    }

    /// Items that exist but are neither queued, serving, nor currently moving.
    #[cfg(test)]
    pub fn count_orphaned_items(&self) -> usize {
        let mut referenced = HashSet::new();
        for n in self.nodes.values() {
            if let Some(id) = n.serving {
                referenced.insert(id);
            }
            for &id in &n.queue {
                referenced.insert(id);
            }
        }
        for &id in &self.amr_queue {
            referenced.insert(id);
        }
        self.items
            .iter()
            .filter(|(id, it)| {
                !referenced.contains(id)
                    && !matches!(it.state, ItemState::Moving | ItemState::Serving)
            })
            .count()
    }

    /// Live item counts grouped by the tile kind they currently sit on (tests / CLI).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn live_items_by_kind(&self) -> Vec<(TileKind, usize)> {
        let mut map: HashMap<TileKind, usize> = HashMap::new();
        for it in self.items.values() {
            let kind = self
                .nodes
                .get(&it.node)
                .map(|n| n.kind)
                .unwrap_or(TileKind::Floor);
            *map.entry(kind).or_default() += 1;
        }
        let mut v: Vec<_> = map.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| format!("{:?}", a.0).cmp(&format!("{:?}", b.0))));
        v
    }

    /// Chute fill pressure: how many sinks are blocked from accepting / waiting flush.
    #[cfg(test)]
    pub fn chute_pressure(&self) -> (u32, u32, u32, u32) {
        let mut full = 0u32;
        let mut waiting_flush = 0u32;
        let mut open = 0u32;
        let mut empty = 0u32;
        for id in &self.chute_sinks {
            let Some(n) = self.nodes.get(id) else {
                continue;
            };
            if n.cargo == 0 && n.fill_target == 0 {
                empty += 1;
            } else if n.fill_target > 0 && n.cargo >= n.fill_target {
                waiting_flush += 1;
            } else if n.cargo >= n.capacity {
                full += 1;
            } else {
                open += 1;
            }
        }
        (empty, open, waiting_flush, full)
    }

    fn update_item_progress(&mut self) {
        let t = self.time;
        for it in self.items.values_mut() {
            if it.hop_duration > 0.0
                && matches!(it.state, ItemState::Moving | ItemState::Serving)
            {
                it.progress = ((t - it.hop_start) / it.hop_duration).clamp(0.0, 1.0);
            }
        }
    }

    fn update_truck_progress(&mut self) {
        let t = self.time;
        for truck in self.trucks.values_mut() {
            if truck.hop_duration > 0.0 {
                truck.progress =
                    ((t - truck.hop_start) / truck.hop_duration).clamp(0.0, 1.0);
            }
        }
    }

    pub fn select_item_at(&mut self, wx: f32, wy: f32, radius: f32) -> Option<u64> {
        let mut best = None;
        let mut best_d = radius * radius;
        for it in self.items.values() {
            let (x, y) = self.item_world_pos(it);
            let d = (x - wx).powi(2) + (y - wy).powi(2);
            if d < best_d {
                best_d = d;
                best = Some(it.id);
            }
        }
        self.selected_item = best;
        best
    }

    /// Any parcel currently on the floor, for the preview to show when the user
    /// has not picked one. Deterministic (first by id) so the same run always
    /// opens on the same parcel.
    pub fn any_live_parcel(&self) -> Option<(u64, ShapeKind, u8)> {
        self.items
            .values()
            .find(|it| matches!(it.payload, Payload::Parcel))
            .map(|it| (it.id, it.attrs.shape, it.attrs.retry_count))
    }

    pub fn selected_log(&self) -> Option<(u64, &ItemAttrs, &[String])> {
        let id = self.selected_item?;
        let it = self.items.get(&id)?;
        Some((id, &it.attrs, &it.log))
    }

    fn item_world_pos(&self, it: &Item) -> (f32, f32) {
        match (it.state, it.from, it.to) {
            (ItemState::Moving, Some(a), Some(b)) => {
                let (ax, ay) = self.nodes.get(&a).map(|n| (n.wx, n.wy)).unwrap_or((0.0, 0.0));
                let (bx, by) = self.nodes.get(&b).map(|n| (n.wx, n.wy)).unwrap_or((0.0, 0.0));
                let p = it.progress;
                (ax + (bx - ax) * p, ay + (by - ay) * p)
            }
            _ => self
                .nodes
                .get(&it.node)
                .map(|n| (n.wx, n.wy))
                .unwrap_or((0.0, 0.0)),
        }
    }

    fn truck_world_pos(&self, truck: &Truck) -> (f32, f32) {
        let (dx, dy) = self
            .nodes
            .get(&truck.dock)
            .map(|n| (n.wx, n.wy))
            .unwrap_or((0.0, 0.0));
        let offset = TRUCK_APPROACH_TILES * TILE_PX;
        match truck.kind {
            TruckKind::Inbound => {
                let left = dx - offset;
                match truck.phase {
                    TruckPhase::Approaching => {
                        let p = truck.progress;
                        (left + (dx - left) * p + truck.wx, dy + truck.wy)
                    }
                    TruckPhase::Departing => {
                        let p = truck.progress;
                        (dx + (left - dx) * p + truck.wx, dy + truck.wy)
                    }
                    TruckPhase::Working => (dx + truck.wx, dy + truck.wy),
                }
            }
            TruckKind::Outbound => {
                let right = dx + offset;
                match truck.phase {
                    TruckPhase::Approaching => {
                        let p = truck.progress;
                        (right + (dx - right) * p + truck.wx, dy + truck.wy)
                    }
                    TruckPhase::Departing => {
                        let p = truck.progress;
                        (dx + (right - dx) * p + truck.wx, dy + truck.wy)
                    }
                    TruckPhase::Working => (dx + truck.wx, dy + truck.wy),
                }
            }
        }
    }

    pub fn snapshot(&self) -> SimSnapshot {
        let cap = self.params.max_visible_items.max(1);
        let live = self.items.len();
        let stride = ((live + cap - 1) / cap).max(1);
        let mut items: Vec<ItemView> = self
            .items
            .values()
            .filter(|it| {
                self.selected_item == Some(it.id) || (it.id as usize) % stride == 0
            })
            .take(cap)
            .map(|it| {
                let (x, y) = self.item_world_pos(it);
                ItemView {
                    id: it.id,
                    x,
                    y,
                    direction: it.attrs.direction,
                    shape_label: it.attrs.shape.label().into(),
                    node: it.node,
                    progress: it.progress,
                    state: match it.state {
                        ItemState::Queued => "Queued",
                        ItemState::Moving => "Moving",
                        ItemState::Serving => "Serving",
                        ItemState::Done => "Done",
                        ItemState::Dropped => "Dropped",
                    }
                    .into(),
                }
            })
            .collect();
        // Ensure selected is present even if stride skipped it.
        if let Some(sel) = self.selected_item {
            if !items.iter().any(|i| i.id == sel) {
                if let Some(it) = self.items.get(&sel) {
                    let (x, y) = self.item_world_pos(it);
                    items.push(ItemView {
                        id: it.id,
                        x,
                        y,
                        direction: it.attrs.direction,
                        shape_label: it.attrs.shape.label().into(),
                        node: it.node,
                        progress: it.progress,
                        state: match it.state {
                            ItemState::Queued => "Queued",
                            ItemState::Moving => "Moving",
                            ItemState::Serving => "Serving",
                            ItemState::Done => "Done",
                            ItemState::Dropped => "Dropped",
                        }
                        .into(),
                    });
                }
            }
        }
        items.sort_by_key(|i| i.id);

        let nodes: Vec<NodeView> = self
            .nodes
            .values()
            .map(|n| NodeView {
                id: n.id,
                queue_len: n.queue.len() as u32 + n.serving.is_some() as u32,
                capacity: n.capacity,
                jammed: n.jammed || n.down,
                down: n.down,
                fill: if n.capacity > 0 {
                    (n.queue.len() as f32) / n.capacity as f32
                } else {
                    0.0
                },
                throughput: n.throughput,
                blocked_time: n.blocked_time,
                cargo: n.cargo,
            })
            .collect();

        let trucks: Vec<TruckView> = self
            .trucks
            .values()
            .map(|t| {
                let (x, y) = self.truck_world_pos(t);
                TruckView {
                    id: t.id,
                    kind: t.kind,
                    phase: t.phase,
                    dock: t.dock,
                    x,
                    y,
                    progress: t.progress,
                    cargo: t.cargo,
                    capacity: t.capacity_pallets + t.capacity_rollcages,
                }
            })
            .collect();

        let jammed_nodes = nodes.iter().filter(|n| n.jammed).count() as u32;
        let (gate_busy, gate_total) = self.gate_stats();
        let truck_queue = self.count_outbound_queue();

        SimSnapshot {
            time: self.time,
            items,
            nodes,
            trucks,
            history: self.history.iter().cloned().collect(),
            spawned: self.metrics.spawned,
            delivered: self.metrics.delivered,
            dropped: self.metrics.dropped,
            jammed_nodes,
            trucks_in_done: self.metrics.trucks_in_done,
            trucks_out_done: self.metrics.trucks_out_done,
            truck_queue,
            gate_busy,
            gate_total,
            live_items: live as u32,
        }
    }
}

#[cfg(test)]
mod orbit_regression {
    use super::*;

    /// A parcel next to a full sorter used to be handed the sorter anyway,
    /// bounce off it, fall back to the tee behind and come round again —
    /// circling the scan line forever instead of waiting its turn.
    #[test]
    fn parcel_next_to_full_sorter_waits_instead_of_bouncing() {
        let mut w = SimWorld::default();
        w.apply(SimCommand::Start {
            map: crate::map::demo_map(),
            params: SimParams::analytics(),
        });

        // Find an island: its sorter, and the tee immediately west of it.
        let sorter = w
            .nodes
            .values()
            .find(|n| n.kind == TileKind::Sorter)
            .map(|n| n.id)
            .expect("demo map has sorters");
        let tee = NodeId(sorter.0 - 1, sorter.1, sorter.2);
        assert!(w.nodes.contains_key(&tee), "tee west of sorter exists");

        // Fill the sorter to capacity.
        let cap = w.nodes.get(&sorter).unwrap().capacity;
        for _ in 0..cap {
            w.nodes.get_mut(&sorter).unwrap().queue.push_back(u64::MAX);
        }
        assert!(w.node_slot_full(w.nodes.get(&sorter).unwrap()));

        // A parcel on the tee, bound for a chute this sorter serves.
        let dir = w
            .nodes
            .values()
            .find(|n| n.kind == TileKind::Sink && w.sink_to_sorter.get(&n.id) == Some(&sorter))
            .map(|n| n.sink_dir)
            .expect("sorter serves at least one chute");
        let item = w.spawn_probe_parcel(tee, dir);

        // The router must decline rather than send it into the full sorter or
        // off to an arbitrary neighbour.
        let hop = w.pick_next(tee, item);
        assert_ne!(hop, Some(sorter), "must not hop into a full sorter");
        assert_eq!(hop, None, "must wait, not wander: got {hop:?}");
    }
}
