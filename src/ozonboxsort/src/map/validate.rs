//! Route validation: Source/DockIN must reach Sink(s); machines need in+out.

use super::ports::{build_adjacency, ports_for};
use super::{Map, NodeId, TileKind};
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Debug, Clone)]
pub struct ValidationError {
    pub node: Option<NodeId>,
    pub message: String,
}

#[derive(Debug, Clone, Default)]
pub struct ValidationReport {
    pub ok: bool,
    pub errors: Vec<ValidationError>,
    pub warnings: Vec<String>,
}

pub fn validate_map(map: &Map) -> ValidationReport {
    let mut report = ValidationReport {
        ok: true,
        errors: Vec::new(),
        warnings: Vec::new(),
    };

    let sources: Vec<_> = map
        .tiles()
        .filter(|t| matches!(t.kind, TileKind::Source | TileKind::DockIn))
        .map(|t| t.node_id())
        .collect();
    let real_sinks: Vec<_> = map
        .tiles()
        .filter(|t| t.kind == TileKind::Sink)
        .cloned()
        .collect();

    if sources.is_empty() {
        report.ok = false;
        report.errors.push(ValidationError {
            node: None,
            message: "no Source or DockIN on map".into(),
        });
    }
    if real_sinks.is_empty() {
        report.ok = false;
        report.errors.push(ValidationError {
            node: None,
            message: "no Sink on map".into(),
        });
    }

    let adj = build_adjacency(map);

    let mut inbound: HashMap<NodeId, u32> = HashMap::new();
    for (_from, neis) in &adj {
        for (_, to) in neis {
            *inbound.entry(*to).or_default() += 1;
        }
    }

    for tile in map.tiles() {
        if tile.kind.needs_throughput() {
            let out_n = adj.get(&tile.node_id()).map(|v| v.len()).unwrap_or(0);
            let in_n = inbound.get(&tile.node_id()).copied().unwrap_or(0);
            if out_n == 0 {
                report.ok = false;
                report.errors.push(ValidationError {
                    node: Some(tile.node_id()),
                    message: format!("{} has no outbound connection", tile.kind.label()),
                });
            }
            if in_n == 0 {
                report.ok = false;
                report.errors.push(ValidationError {
                    node: Some(tile.node_id()),
                    message: format!("{} has no inbound connection", tile.kind.label()),
                });
            }
            let _ = ports_for(tile);
        }
    }

    for src in &sources {
        let reachable = bfs_reachable(*src, &adj);
        let hit_sink = real_sinks.iter().any(|s| reachable.contains(&s.node_id()));
        if !hit_sink {
            report.ok = false;
            report.errors.push(ValidationError {
                node: Some(*src),
                message: format!(
                    "entry at ({},{}) cannot reach any Sink",
                    src.pos().x,
                    src.pos().y
                ),
            });
            continue;
        }
        // Pre-sort induction may reach every chute via the correct sorter band.
        // Post-sort remix (one spine for all sorted traffic) is forbidden by layout.
        let missing: Vec<_> = real_sinks
            .iter()
            .filter(|s| !reachable.contains(&s.node_id()))
            .map(|s| format!("({},{})#{}", s.pos.x, s.pos.y, s.sink_dir))
            .collect();
        if !missing.is_empty() {
            report.ok = false;
            report.errors.push(ValidationError {
                node: Some(*src),
                message: format!(
                    "entry at ({},{}) cannot reach all chutes (missing {} of {} e.g. {})",
                    src.pos().x,
                    src.pos().y,
                    missing.len(),
                    real_sinks.len(),
                    missing.first().cloned().unwrap_or_default()
                ),
            });
        }
    }

    let mut from_sources = HashSet::new();
    for src in &sources {
        from_sources.extend(bfs_reachable(*src, &adj));
    }
    for tile in map.tiles() {
        if tile.kind.is_traversable() && !from_sources.contains(&tile.node_id()) {
            let msg = format!(
                "unreachable {} at ({},{})",
                tile.kind.label(),
                tile.pos.x,
                tile.pos.y
            );
            if tile.kind.is_machine() {
                report.ok = false;
                report.errors.push(ValidationError {
                    node: Some(tile.node_id()),
                    message: msg,
                });
            } else {
                report.warnings.push(msg);
            }
        }
    }

    let mut dir_counts: HashMap<u16, u32> = HashMap::new();
    for tile in &real_sinks {
        *dir_counts.entry(tile.sink_dir).or_default() += 1;
    }
    for (d, c) in &dir_counts {
        if *c > 1 {
            report.warnings.push(format!(
                "multiple Sinks share chute_id={d} (count={c})"
            ));
        }
    }
    report.warnings.push(format!(
        "{} direction chutes / {} gates / {} dock tiles (ref: {} dirs / {} gates / {} sorters)",
        real_sinks.len(),
        map.tiles().filter(|t| t.kind == TileKind::DockOut).count(),
        map.tiles().filter(|t| t.kind.is_dock()).count(),
        super::demo::DEMO_DIRS,
        super::demo::DEMO_GATES,
        super::demo::DEMO_SORTERS,
    ));

    report
}

fn bfs_reachable(
    start: NodeId,
    adj: &HashMap<NodeId, Vec<(super::ports::Dir, NodeId)>>,
) -> HashSet<NodeId> {
    let mut seen = HashSet::new();
    let mut q = VecDeque::new();
    q.push_back(start);
    seen.insert(start);
    while let Some(n) = q.pop_front() {
        if let Some(neis) = adj.get(&n) {
            for (_, m) in neis {
                if seen.insert(*m) {
                    q.push_back(*m);
                }
            }
        }
    }
    seen
}
