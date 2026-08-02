use crate::map::ports::{build_adjacency, connects};
use crate::map::{
    demo_map, validate_map, CellPos, Map, MapDocument, Rot, Tile, TileKind, TileSize,
};
use crate::map::demo::{DEMO_CHUTES, DEMO_DIRS, DEMO_GATES, DEMO_SORTERS, sorter_for_dir};
use crate::sim::params::{ANALYTICS_GATES, ANALYTICS_NUM_DIRECTIONS, ANALYTICS_SORTERS};
use crate::sim::{SimCommand, SimParams, SimWorld, Speed};

#[test]
fn demo_matches_analytics_counts() {
    assert_eq!(DEMO_GATES as u32, ANALYTICS_GATES);
    assert_eq!(DEMO_DIRS as u16, ANALYTICS_NUM_DIRECTIONS);
    assert_eq!(DEMO_CHUTES, DEMO_DIRS);
    assert_eq!(DEMO_SORTERS as u32, ANALYTICS_SORTERS);
    let map = demo_map();
    let sorters = map.tiles().filter(|t| t.kind == TileKind::Sorter).count();
    let chutes = map.tiles().filter(|t| t.kind == TileKind::Sink).count();
    let gates = map.tiles().filter(|t| t.kind == TileKind::DockOut).count();
    let ships = map.tiles().filter(|t| t.kind == TileKind::ShipBuffer).count();
    let manuals = map.tiles().filter(|t| t.kind == TileKind::ManualSort).count();
    let docks = map.tiles().filter(|t| t.kind == TileKind::DockIn).count();
    assert_eq!(sorters, DEMO_SORTERS as usize);
    assert_eq!(chutes, DEMO_CHUTES as usize);
    assert_eq!(gates, DEMO_GATES as usize);
    assert_eq!(ships, 1);
    // A hall of workstations, not one tile: §3б.1 puts ~22 people on the
    // residual nonsort stream, and they need floor. One cell for all of them
    // understated the manual area by three orders of magnitude and hid the part
    // of the process that automation is measured against.
    assert!(
        manuals >= 20,
        "manual sorting should be a block of stations, got {manuals} cell(s)"
    );
    assert_eq!(docks, 8, "ROAD_TO_100K §4: eight inbound docks");
}

#[test]
fn demo_map_validates() {
    let map = demo_map();
    let report = validate_map(&map);
    assert!(
        report.ok,
        "demo map invalid: {:?}",
        report.errors.iter().map(|e| &e.message).collect::<Vec<_>>()
    );
}

#[test]
fn induction_and_recirc_use_conveyors_not_buffers() {
    let map = demo_map();
    // Trunk column: package induction must be belt/tee, never storage Buffer.
    const TRUNK_X: i32 = 9;
    for t in map.tiles().filter(|t| t.pos.x == TRUNK_X) {
        assert_ne!(
            t.kind,
            TileKind::Buffer,
            "trunk cell {:?} is a Buffer — use conveyor/tee",
            t.pos
        );
        assert!(
            t.kind.is_conveyor()
                || matches!(
                    t.kind,
                    TileKind::Wall | TileKind::Scanner | TileKind::ManualSort | TileKind::Source
                ),
            "unexpected trunk kind {:?} at {:?}",
            t.kind,
            t.pos
        );
    }
    // Each island has a §2.6 U-loop row immediately south of the scanner.
    //
    // Found from the scanners themselves rather than from a hardcoded row
    // pitch: the islands moved when the chutes went up to the mezzanine, and a
    // test written against the old spacing stops checking anything real long
    // before it starts failing.
    let scanners: Vec<_> = map
        .tiles()
        .filter(|t| t.kind == TileKind::Scanner)
        .collect();
    assert_eq!(
        scanners.len(),
        DEMO_SORTERS as usize,
        "one scanner per island"
    );
    for scan in scanners {
        let loop_cell = map
            .get_at(CellPos::at_level(scan.pos.x, scan.pos.y - 1, scan.pos.level))
            .unwrap_or_else(|| panic!("no recirc loop cell south of scanner at {:?}", scan.pos));
        assert!(
            loop_cell.kind.is_conveyor(),
            "recirc south of scanner at {:?} should be conveyor/tee, got {:?}",
            scan.pos,
            loop_cell.kind
        );
    }
}

#[test]
fn write_demo_ron_file() {
    let map = demo_map();
    let mut path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("maps");
    path.push("demo.ron");
    map.to_document().save_ron(&path).expect("save demo.ron");
    assert!(path.exists());
}

#[test]
fn same_seed_is_reproducible() {
    // Guards the BTreeMap + sorted-iteration determinism fix from regressing.
    fn run() -> (u64, u64, u64, u64, u64, u64, u64, u64) {
        let mut w = SimWorld::default();
        let mut p = SimParams::analytics();
        p.rng_seed = 20_240_718;
        w.apply(SimCommand::Start { map: demo_map(), params: p });
        w.apply(SimCommand::SetSpeed(Speed::Max));
        w.step_until(600.0);
        let m = &w.metrics;
        (
            m.spawned, m.sorted, m.delivered, m.nonsort, m.scrap, m.noread, m.misload, m.fall,
        )
    }
    assert_eq!(
        run(),
        run(),
        "two runs with the same seed must produce identical metrics"
    );
}

#[test]
fn chute_damage_is_scoped_to_the_box_not_each_parcel() {
    // §3а.3 scopes p_kty_dmg_sort to the KTYa being filled. Rolling it per parcel
    // turned a 0.3% box risk into 1-(1-p)^24 ~ 7%, inflating tare draw (§4.2) and
    // scrap (§4.3) ~23x. Drive the probability to 1.0: with a per-box roll every
    // box is damaged exactly once, so scrap can never exceed the number of boxes
    // opened, which is bounded by the tare drawn from the pool.
    let mut world = SimWorld::default();
    let mut params = SimParams::default();
    params.p_kty_dmg_sort = 1.0;
    // Give the empty-tare yard room to spare. It is bounded now (Q&A [67:25]),
    // and a full yard sends sound boxes to the baler — real behaviour, but a
    // second source of scrap that would mask what this test measures.
    params.cap_tare_store = u32::MAX;
    params.rng_seed = 11;
    params.arr_truck_in = 2.0;
    params.t_unload = 1.0;
    params.items_per_truck_in = 400;
    params.init_tare_pool = 4000;
    world.apply(SimCommand::Start {
        map: demo_map(),
        params,
    });
    world.apply(SimCommand::SetSpeed(Speed::Max));
    world.step_until(240.0);

    let sorted = world.metrics.sorted;
    let scrap = world.metrics.scrap;
    assert!(sorted > 20, "need parcels in chutes to judge, got {sorted}");
    // Per-parcel rolling would make scrap track `sorted` one-for-one at p = 1.0.
    assert!(
        scrap < sorted,
        "scrap {scrap} vs {sorted} sorted: damage is being rolled per parcel, not per box"
    );
}

#[test]
fn sorter_return_flow_counts_toward_nonsort() {
    // §3б.1: the manual-sort load is branch nonsort + retry-exhausted + the sorter
    // return flow (misload and falls). Misload used to flag the parcel without
    // touching metrics.nonsort, so the reported manual load was understated.
    let mut world = SimWorld::default();
    let mut params = SimParams::default();
    params.p_misload = 1.0; // every sorted parcel misloads
    params.p_nonsort = 0.0; // isolate the return flow from the §2.5 branch
    params.p_noread = 0.0;
    params.rng_seed = 13;
    params.arr_truck_in = 2.0;
    params.t_unload = 1.0;
    params.items_per_truck_in = 200;
    world.apply(SimCommand::Start {
        map: demo_map(),
        params,
    });
    world.apply(SimCommand::SetSpeed(Speed::Max));
    world.step_until(240.0);

    let misload = world.metrics.misload;
    let nonsort = world.metrics.nonsort;
    assert!(misload > 0, "expected misloads with p_misload = 1.0");
    assert!(
        nonsort >= misload,
        "nonsort {nonsort} < misload {misload}: the sorter return flow is not counted (§3б.1)"
    );
}

#[test]
fn analytics_params_match_spec() {
    // Freezes the params-vs-specification.md audit so drift is caught at compile-of-tests.
    let p = SimParams::analytics();
    assert_eq!(p.target_items_per_hour, 100_000.0);
    assert_eq!(p.num_directions, 400);
    // Residual in-house rejects, not a share of the inbound stream: unsortable
    // goods are separated upstream and never reach this block (Q&A [15:26]).
    assert_eq!(p.p_nonsort, 0.02);
    assert_eq!(p.p_high_value, 0.004);
    // A KTYa is capped by what the equipment can lift, and the sizing of every
    // downstream handler depends on it holding.
    assert_eq!(p.max_ktya_mass_kg, 30.0);
    assert_eq!(p.max_parcel_mass_kg, 10.0);
    // Ten sorters covered the target only while 4% of the stream was written off
    // as inbound nonsort and planned service was ignored (Q&A [42:09]).
    assert_eq!(p.sorters_required(), 12);
    assert_eq!(p.p_scrap, 0.20);
    assert_eq!(p.fill_mean, 24.0);
    assert_eq!(p.fill_min, 12.0);
    assert_eq!(p.fill_max, 30.0);
    assert_eq!(p.cap_chute, 40);
    assert_eq!(p.cap_ship_buffer, 300);
    assert_eq!(p.rollcage_capacity, 24);
    assert_eq!(p.items_per_truck_in, 17_280);
    // The 16+16 split is not fixed and spare slots may take pallets
    // (Q&A [19:20], [20:23]); with nonsort gone the trailer is all pallets,
    // which is what moves the bottleneck off the gates and onto the sorter.
    assert_eq!(p.pallets_per_truck_out, 32);
    assert_eq!(p.rollcages_per_truck_out, 16);
}

#[test]
fn sim_delivers_items() {
    let map = demo_map();
    let mut world = SimWorld::default();
    let mut params = SimParams::default();
    params.arr_truck_in = 5.0;
    params.t_unload = 8.0;
    params.items_per_truck_in = 40;
    params.pallets_per_truck_in = 2;
    params.items_per_ktya_in = 5;
    params.ktya_per_pallet = 4;
    params.arr_truck_out = 8.0;
    params.t_load = 4.0;
    params.t_load_min = 2.0;
    params.t_load_max = 6.0;
    params.pallets_per_truck_out = 4;
    params.rollcages_per_truck_out = 4;
    params.fill_mean = 2.0;
    params.fill_min = 1.0;
    params.fill_max = 3.0;
    params.cap_kty_stage = 80;
    params.cap_pallet_buffer = 20;
    params.init_tare_pool = 500;
    params.t_amr_mission = 8.0;
    params.amr_batch = 2;
    params.n_amr = 4;
    params.rng_seed = 1;
    world.apply(SimCommand::Start { map, params });
    world.apply(SimCommand::SetSpeed(Speed::Max));
    world.step_until(300.0);
    let snap = world.snapshot();
    assert!(snap.spawned > 0, "expected spawns");
    assert!(
        world.metrics.sorted > 0 || snap.delivered > 0,
        "expected chute sort or dock deliveries, metrics={:?} snap_del={}",
        world.metrics,
        snap.delivered
    );
}

#[test]
fn trucks_complete_cycle() {
    let map = demo_map();
    let mut world = SimWorld::default();
    let mut params = SimParams::default();
    params.arr_truck_in = 4.0;
    params.t_unload = 6.0;
    params.items_per_truck_in = 30;
    params.pallets_per_truck_in = 2;
    params.items_per_ktya_in = 5;
    params.ktya_per_pallet = 4;
    params.arr_truck_out = 5.0;
    params.t_load = 3.0;
    params.t_load_min = 1.5;
    params.t_load_max = 4.0;
    params.pallets_per_truck_out = 4;
    params.rollcages_per_truck_out = 4;
    params.fill_mean = 2.0;
    params.fill_min = 1.0;
    params.fill_max = 3.0;
    params.cap_kty_stage = 80;
    params.cap_pallet_buffer = 20;
    params.init_tare_pool = 500;
    params.rng_seed = 3;
    world.apply(SimCommand::Start { map, params });
    world.apply(SimCommand::SetSpeed(Speed::Max));
    world.step_until(600.0);
    let snap = world.snapshot();
    assert!(
        snap.trucks_in_done > 0,
        "expected inbound trucks, metrics={:?}",
        world.metrics
    );
    assert!(
        snap.trucks_out_done > 0 || snap.delivered > 0 || world.metrics.sorted > 0,
        "expected outbound trucks or cargo flow: in={} out={} del={} sorted={}",
        snap.trucks_in_done,
        snap.trucks_out_done,
        snap.delivered,
        world.metrics.sorted
    );
}

#[test]
fn stop_clears_graph() {
    let map = demo_map();
    let mut world = SimWorld::default();
    world.apply(SimCommand::Start { map, params: SimParams::default() });
    world.step_until(2.0);
    assert!(!world.snapshot().nodes.is_empty());
    world.apply(SimCommand::Stop);
    assert!(world.snapshot().nodes.is_empty());
    assert_eq!(world.snapshot().spawned, 0);
}

#[test]
fn keeps_400_logical_directions_one_to_one() {
    let map = demo_map();
    let mut world = SimWorld::default();
    let mut params = SimParams::default();
    params.num_directions = ANALYTICS_NUM_DIRECTIONS;
    world.apply(SimCommand::Start { map, params });
    assert_eq!(world.params.num_directions, 400);
    assert_eq!(world.chute_count(), DEMO_CHUTES as usize);
    assert_ne!(world.sink_for_dir(0), world.sink_for_dir(15));
    assert_ne!(world.sink_for_dir(0), world.sink_for_dir(399));
}

#[test]
fn every_chute_reachable_from_some_intake() {
    let map = demo_map();
    let adj = build_adjacency(&map);
    let mut seen = std::collections::HashSet::new();
    let mut q = std::collections::VecDeque::new();
    for dock in map.tiles().filter(|t| t.kind == TileKind::DockIn) {
        q.push_back(dock.node_id());
        seen.insert(dock.node_id());
    }
    while let Some(n) = q.pop_front() {
        if let Some(neis) = adj.get(&n) {
            for (_, m) in neis {
                if seen.insert(*m) {
                    q.push_back(*m);
                }
            }
        }
    }
    let reachable_chutes = map
        .tiles()
        .filter(|t| t.kind == TileKind::Sink && seen.contains(&t.node_id()))
        .count();
    assert_eq!(
        reachable_chutes, DEMO_CHUTES as usize,
        "union of DockINs must reach every direction chute"
    );
}

#[test]
fn sorter_does_not_reach_foreign_direction_chutes() {
    let map = demo_map();
    let adj = build_adjacency(&map);
    let sink0 = map
        .tiles()
        .find(|t| t.kind == TileKind::Sink && t.sink_dir == 0)
        .expect("chute0");
    // Island 0's sorter is the northernmost one, not "the one on chute 0's row":
    // with the chutes on the mezzanine a chute shares no row with any sorter, so
    // matching on `y` silently picked whichever sorter happened to line up and
    // then reported it reaching foreign directions.
    let _ = sink0;
    let sorter0 = map
        .tiles()
        .filter(|t| t.kind == TileKind::Sorter)
        .min_by_key(|t| t.pos.y)
        .expect("sorter0")
        .node_id();
    let mut seen = std::collections::HashSet::new();
    let mut q = std::collections::VecDeque::new();
    q.push_back(sorter0);
    seen.insert(sorter0);
    while let Some(n) = q.pop_front() {
        if let Some(neis) = adj.get(&n) {
            for (_, m) in neis {
                if seen.insert(*m) {
                    q.push_back(*m);
                }
            }
        }
    }
    for r in 0..40u16 {
        let dir = r * DEMO_SORTERS as u16; // island 0 owns 0,10,20,…
        let sink = map
            .tiles()
            .find(|t| t.kind == TileKind::Sink && t.sink_dir == dir)
            .unwrap()
            .node_id();
        assert!(seen.contains(&sink), "sorter0 must reach own dir {dir}");
    }
    let foreign = 1u16; // island 1
    assert_ne!(sorter_for_dir(foreign), 0);
    let foreign_sink = map
        .tiles()
        .find(|t| t.kind == TileKind::Sink && t.sink_dir == foreign)
        .unwrap()
        .node_id();
    assert!(
        !seen.contains(&foreign_sink),
        "sorter0 must NOT reach foreign direction {foreign}"
    );
}

#[test]
fn sink_not_adjacent_to_dock_out() {
    let map = demo_map();
    let adj = build_adjacency(&map);
    for sink in map.tiles().filter(|t| t.kind == TileKind::Sink) {
        let sid = sink.node_id();
        if let Some(neis) = adj.get(&sid) {
            for (_, n) in neis {
                let is_gate = map
                    .get(*n)
                    .map(|t| t.kind == TileKind::DockOut)
                    .unwrap_or(false);
                assert!(
                    !is_gate,
                    "chute {:?} must not connect directly to a gate",
                    sid
                );
            }
        }
    }
}

#[test]
fn chute_path_must_visit_sorter() {
    let map = demo_map();
    let adj = build_adjacency(&map);
    let source = map
        .tiles()
        .find(|t| t.kind == TileKind::Source)
        .expect("source")
        .node_id();
    let sink = map
        .tiles()
        .find(|t| t.kind == TileKind::Sink && t.sink_dir == 0)
        .expect("sink0")
        .node_id();

    let mut parent = std::collections::HashMap::new();
    let mut q = std::collections::VecDeque::new();
    q.push_back(source);
    parent.insert(source, source);
    while let Some(n) = q.pop_front() {
        if n == sink {
            break;
        }
        if let Some(neis) = adj.get(&n) {
            for (_, m) in neis {
                if parent.contains_key(m) {
                    continue;
                }
                parent.insert(*m, n);
                q.push_back(*m);
            }
        }
    }
    assert!(parent.contains_key(&sink), "source must reach sink 0");
    let mut cur = sink;
    let mut saw_sorter = false;
    while cur != source {
        if map.get(cur).map(|t| t.kind) == Some(TileKind::Sorter) {
            saw_sorter = true;
            break;
        }
        cur = parent[&cur];
    }
    assert!(saw_sorter, "path to chute 0 must visit a Sorter");
}

#[test]
fn sorter_l_connects_east_at_rot0() {
    let mut map = Map::from_document(MapDocument::empty(8, 8));
    let _ = map.place(Tile::new(CellPos::new(1, 1), TileKind::Source));
    let mut sorter = Tile::new(CellPos::new(2, 1), TileKind::Sorter);
    sorter.size = TileSize::L;
    sorter.rot = Rot(0);
    let _ = map.place(sorter);
    let mut sink = Tile::new(CellPos::new(4, 1), TileKind::Sink);
    sink.sink_dir = 0;
    let _ = map.place(sink);
    let adj = build_adjacency(&map);
    let s = CellPos::new(2, 1);
    let sn = map.node_at(s).unwrap();
    let outs: Vec<_> = adj.get(&sn).map(|v| v.clone()).unwrap_or_default();
    assert!(
        outs.iter().any(|(_, n)| map.get(*n).map(|t| t.kind) == Some(TileKind::Sink)),
        "sorter L rot0 should reach sink to the east"
    );
    let _ = connects(
        map.get(sn).unwrap(),
        map.get(map.node_at(CellPos::new(4, 1)).unwrap()).unwrap(),
    );
}

#[test]
fn every_sorter_line_reachable() {
    let map = demo_map();
    let adj = build_adjacency(&map);
    let mut seen = std::collections::HashSet::new();
    let mut q = std::collections::VecDeque::new();
    for dock in map.tiles().filter(|t| t.kind == TileKind::DockIn) {
        q.push_back(dock.node_id());
        seen.insert(dock.node_id());
    }
    while let Some(n) = q.pop_front() {
        if let Some(neis) = adj.get(&n) {
            for (_, m) in neis {
                if seen.insert(*m) {
                    q.push_back(*m);
                }
            }
        }
    }
    let reachable_sorters = map
        .tiles()
        .filter(|t| t.kind == TileKind::Sorter && seen.contains(&t.node_id()))
        .count();
    assert_eq!(
        reachable_sorters, DEMO_SORTERS as usize,
        "union of DockINs must reach all sorter lines"
    );
}

#[test]
fn belt_tiles_are_single_file() {
    // Belts keep a small multi-slot capacity so merge tees can drain without
    // hard deadlocks; soft_cap still throttles intake (§2.3 singulation pressure).
    assert_eq!(TileKind::ConveyorStraight.default_capacity(), 3);
    assert_eq!(TileKind::ConveyorTee.default_capacity(), 3);
    assert_eq!(TileKind::ConveyorTeeMerge.default_capacity(), 3);
    assert_eq!(Tile::new(CellPos::new(0, 0), TileKind::ConveyorTeeSplit).capacity(), 1);
    assert_eq!(TileKind::Buffer.default_capacity(), 6);
    let mainline = Tile {
        pos: CellPos::new(0, 0),
        kind: TileKind::Buffer,
        rot: Rot(0),
        size: TileSize::L,
        sink_dir: 0,
    };
    assert_eq!(mainline.capacity(), 20, "L buffer holds a dense local stream");
    let ind = Tile::new(CellPos::new(1, 0), TileKind::ConveyorStraight);
    assert_eq!(ind.capacity(), 3, "M belt cells share tee-safe slot count");
}

#[test]
fn belt_size_matches_cargo_gauge() {
    // ROAD_TO_100K §4.1: the size of a belt follows what physically rides on it.
    // S = loose parcel after singulation, M = mainline parcels, L = KTYa/pallets.
    use crate::map::demo::{PALLET_X, SCAN_X};
    let map = demo_map();

    // Chute rows only: the nonsort corridor to ManualSort also crosses this column
    // further south and legitimately stays M (it carries loose parcels, not KTYa).
    let chute_rows: std::collections::HashSet<i32> = map
        .tiles()
        .filter(|t| t.kind == TileKind::Sink)
        .map(|t| t.pos.y)
        .collect();
    // Takeaway belts sit beside the chutes, on the chutes' own storey. Matching
    // by column alone also caught the level-2 distribution gallery that crosses
    // overhead, which carries loose parcels and is rightly M gauge.
    let chute_level = map
        .tiles()
        .find(|t| t.kind == TileKind::Sink)
        .map(|t| t.pos.level)
        .expect("chutes exist");
    let takeaway: Vec<_> = map
        .tiles()
        .filter(|t| {
            t.kind.is_conveyor()
                && t.pos.level == chute_level
                && chute_rows.contains(&t.pos.y)
                && map
                    .get_at(CellPos::at_level(t.pos.x - 1, t.pos.y, chute_level))
                    .map(|w| w.kind == TileKind::Sink)
                    .unwrap_or(false)
        })
        .collect();
    assert!(
        !takeaway.is_empty(),
        "no KTYa takeaway belts found at CHUTE_X+1"
    );
    for t in &takeaway {
        assert_eq!(
            t.size,
            TileSize::L,
            "KTYa takeaway at {:?} must be L (KTYa 600×400)",
            t.pos
        );
    }
    // One L tile spans two chute rows → one takeaway per pair of the 400 chutes.
    assert_eq!(takeaway.len(), DEMO_CHUTES as usize / 2);

    // Pallet column: every palletizer discharges onto it and it carries finished
    // pallets south to the ship buffer, so it is the pallet-gauge run (§4.1).
    // Its cells are L except at the island diverts, which are junctions and one
    // cell wide by construction.
    // Ground floor only: the level-2 distribution gallery crosses this column
    // overhead, and it carries loose parcels rather than pallets.
    let pallet_col: Vec<_> = map
        .tiles()
        .filter(|t| t.kind.is_conveyor() && t.pos.x == PALLET_X + 1 && t.pos.level == 0)
        .collect();
    assert!(!pallet_col.is_empty(), "no pallet column east of the palletizers");
    let junctions = pallet_col
        .iter()
        .filter(|t| t.kind == TileKind::ConveyorTee)
        .count();
    // Straight runs carry the pallet and must be L (800×1200); junctions are
    // single cells by construction and cannot be.
    //
    // Counting both together made this a test of island spacing rather than of
    // gauge: junctions sit on every island row and every mezzanine landing row,
    // and once those rows crowded together the share of L fell below half with
    // no straight run having changed size.
    let straights: Vec<_> = pallet_col
        .iter()
        .filter(|t| t.kind != TileKind::ConveyorTee)
        .collect();
    // An L needs two clear rows. Where a junction sits directly below, only an
    // M fits — that is the layout being dense, not the gauge being wrong, so the
    // check is that no straight is needlessly narrow: every M must have a
    // junction immediately south of it.
    for t in &straights {
        if t.size == TileSize::L {
            continue;
        }
        let below = map.get_at(CellPos::at_level(t.pos.x, t.pos.y + 1, t.pos.level));
        assert!(
            below.map(|b| b.kind == TileKind::ConveyorTee).unwrap_or(false),
            "pallet column straight at {:?} is M with room for an L (pallet 800×1200)",
            t.pos
        );
    }
    // One divert per island plus the ship row; anything else means the column
    // broke into pieces and pallets would be stranded.
    assert_eq!(
        junctions,
        DEMO_SORTERS as usize + 1,
        "pallet column must have exactly one junction per island plus the ship row"
    );
    for t in pallet_col.iter().filter(|t| t.kind != TileKind::ConveyorTee) {
        assert_ne!(
            t.size,
            TileSize::S,
            "pallet column cell at {:?} is S — far too small for a pallet",
            t.pos
        );
    }

    // A gate approach is the belt that feeds a gate, so it is identified by
    // having one to its east — not by sitting in that column, which the
    // mezzanine landing runs also cross on their way west to the spine.
    let gate_approach: Vec<_> = map
        .tiles()
        .filter(|t| {
            t.kind.is_conveyor()
                && t.pos.level == 0
                && map
                    .get_at(CellPos::at_level(t.pos.x + 2, t.pos.y, 0))
                    .map(|e| e.kind == TileKind::DockOut)
                    .unwrap_or(false)
        })
        .collect();
    assert_eq!(gate_approach.len(), DEMO_GATES as usize);
    for t in &gate_approach {
        assert_eq!(
            t.size,
            TileSize::L,
            "gate approach at {:?} must be L (loaded pallets/rollcages)",
            t.pos
        );
    }

    // `SCAN_X - 1` is the §2.6 recirculation rejoin tee, so the singulated run is
    // the cell west of it. Restrict to island rows: the nonsort corridor to
    // ManualSort crosses the same column further south and stays M.
    let island_rows: std::collections::HashSet<i32> = map
        .tiles()
        .filter(|t| t.kind == TileKind::Scanner)
        .map(|t| t.pos.y)
        .collect();
    let post_singul: Vec<_> = map
        .tiles()
        .filter(|t| {
            t.kind.is_conveyor() && t.pos.x == SCAN_X - 2 && island_rows.contains(&t.pos.y)
        })
        .collect();
    assert_eq!(post_singul.len(), DEMO_SORTERS as usize);
    for t in &post_singul {
        assert_eq!(
            t.size,
            TileSize::S,
            "post-singulation belt at {:?} must be S (one loose parcel)",
            t.pos
        );
        assert_eq!(t.capacity(), 1, "S belt holds exactly one parcel");
    }
}

#[test]
fn logical_dir_399_maps_to_last_chute() {
    let map = demo_map();
    let mut world = SimWorld::default();
    let params = SimParams::default();
    world.apply(SimCommand::Start { map: map.clone(), params });
    assert_eq!(world.params.num_directions, 400);
    let last = map
        .tiles()
        .find(|t| t.kind == TileKind::Sink && t.sink_dir == DEMO_DIRS - 1)
        .map(|t| t.node_id());
    let first = map
        .tiles()
        .find(|t| t.kind == TileKind::Sink && t.sink_dir == 0)
        .map(|t| t.node_id());
    assert_eq!(world.sink_for_dir(399), last);
    assert_eq!(world.sink_for_dir(0), first);
}

#[test]
fn jam_bounce_does_not_lose_items() {
    let map = demo_map();
    let mut world = SimWorld::default();
    let mut params = SimParams::default();
    params.arr_truck_in = 2.0;
    params.t_unload = 1.0;
    params.items_per_truck_in = 50;
    params.arr_truck_out = 10.0;
    params.t_load = 5.0;
    params.pallets_per_truck_out = 12;
    params.rollcages_per_truck_out = 12;
    params.rng_seed = 7;
    world.apply(SimCommand::Start { map, params });
    world.apply(SimCommand::SetSpeed(Speed::Max));
    world.step_until(30.0);
    let snap = world.snapshot();
    let live = snap.live_items as u64;
    // delivered can exceed spawned only if aggregate payloads invent ids — parcels should not.
    assert!(
        snap.delivered <= snap.spawned + 1,
        "delivered {} > spawned {}",
        snap.delivered,
        snap.spawned
    );
    assert!(
        live + snap.dropped <= snap.spawned + 200,
        "runaway live={live} drop={} spawned={}",
        snap.dropped,
        snap.spawned
    );
    assert!(
        world.count_orphaned_items() == 0,
        "orphaned items not on any node queue/serving"
    );
}

#[test]
fn interactive_does_not_stall_for_hours() {
    let map = demo_map();
    let mut world = SimWorld::default();
    let mut params = SimParams::interactive();
    params.rng_seed = 1;
    world.apply(SimCommand::Start { map, params });
    world.apply(SimCommand::SetSpeed(Speed::Max));

    let mut last_spawned = 0u64;
    // 2h catches tee-gridlock / tare death; keep wall-time sane under Max.
    for hour in 1..=2 {
        world.step_until(hour as f32 * 3600.0);
        let snap = world.snapshot();
        let d = world.ops_diag();
        assert!(
            snap.spawned > last_spawned,
            "intake stall by H{hour}: spawned={} (was {last_spawned}) sorted={} del={} live={} stage={}/{} jam={} orphans={} tare={} ktya={} pal={} ship={} pending_ship={} in_trucks={} cargo={} chute={} chute_e/o/w/f={:?} by_kind={:?}",
            snap.spawned,
            world.metrics.sorted,
            snap.delivered,
            snap.live_items,
            d.kty_stage,
            d.kty_stage_cap,
            snap.jammed_nodes,
            world.count_orphaned_items(),
            d.tare_pool,
            d.live_ktya,
            d.live_pallets,
            d.ship_cargo,
            d.ship_pending,
            d.inbound_trucks,
            d.inbound_cargo,
            d.chute_cargo,
            world.chute_pressure(),
            world.live_items_by_kind(),
        );
        last_spawned = snap.spawned;
    }
    let snap = world.snapshot();
    assert!(
        snap.delivered > 0 || world.metrics.sorted > 100,
        "expected flow over 2h: del={} sorted={}",
        snap.delivered,
        world.metrics.sorted
    );
}

#[test]
fn every_direction_resolves_to_its_sorter() {
    // §3а.1: a blocked chute sends the parcel round its own sorter for another
    // lap. Resolving that sorter by matching grid rows only worked when the
    // chute sat on the sorter's row — 10 of 400 directions — and the other 390
    // silently fell back to parking the parcel in the chute it was waiting on.
    let mut world = SimWorld::default();
    world.apply(SimCommand::Start {
        map: demo_map(),
        params: SimParams::default(),
    });

    let mut unresolved = Vec::new();
    for dir in 0..DEMO_DIRS {
        if world.sorter_for_dir(dir).is_none() {
            unresolved.push(dir);
        }
    }
    assert!(
        unresolved.is_empty(),
        "{} of {} directions have no sorter, e.g. {:?}",
        unresolved.len(),
        DEMO_DIRS,
        &unresolved[..unresolved.len().min(5)]
    );

    // And it must be the island's own sorter, not just any: island i owns
    // directions {i, i+10, ...}, so dir and dir+DEMO_SORTERS share a sorter.
    let a = world.sorter_for_dir(0).expect("dir 0");
    let b = world
        .sorter_for_dir(DEMO_SORTERS as u16)
        .expect("dir 10 is on the same island");
    assert_eq!(a, b, "same-island directions must share a sorter");
    let other = world.sorter_for_dir(1).expect("dir 1");
    assert_ne!(a, other, "different islands must have different sorters");
}


/// Empty tare and damaged boxes take floor, and the model has to say how much.
///
/// "Постоянно нужно ставить и вынимать эти коробки пустые, не забывать про них
/// — если динамически посчитаете, они очень быстро могут накопиться... зоны с
/// выбраковкой... это может привести к большим потерям площади" (Q&A [67:25]).
/// Both were counters before: the tare pool was capped at an arbitrary multiple
/// of its starting size and scrap only ever incremented.
#[test]
fn tare_and_scrap_are_bounded_by_their_floor_space() {
    let mut world = SimWorld::default();
    let params = SimParams::analytics();
    let tare_cap = params.cap_tare_store;
    let scrap_cap = params.cap_scrap_store;
    world.apply(SimCommand::Start { map: demo_map(), params });
    world.apply(SimCommand::SetSpeed(Speed::Max));
    world.step_until(3600.0 * 3.0);

    let d = world.ops_diag();
    assert!(
        d.tare_pool <= tare_cap,
        "empty tare {} exceeds the {} boxes the yard holds",
        d.tare_pool,
        tare_cap
    );
    assert!(
        d.scrap_store <= scrap_cap,
        "scrap pile {} exceeds the {} boxes the baling area holds",
        d.scrap_store,
        scrap_cap
    );
    // The baler has to actually run: a pile that only grows would sit at its cap
    // and the bound above would pass while meaning nothing.
    assert!(
        world.metrics.scrap > 0,
        "expected damaged boxes over three hours to exercise the baler"
    );
    assert!(
        d.scrap_store < scrap_cap,
        "scrap pile is pinned at {scrap_cap}: the baler is not clearing it"
    );
}
