//! Headless CLI: throughput / capacity runs without Bevy window.

use std::path::PathBuf;
use std::time::Instant;

use crate::map::area::AreaReport;
use crate::map::{demo_map, validate_map, Map, MapDocument, TileKind};
use crate::sim::{
    CalendarDuration, OpAgg, SimCalendar, SimCommand, SimMetrics, SimParams, SimWorld, Speed,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scale {
    Interactive,
    Analytics,
}

impl Scale {
    fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "interactive" | "ui" | "i" => Ok(Self::Interactive),
            "analytics" | "full" | "a" => Ok(Self::Analytics),
            other => Err(format!(
                "unknown --scale '{other}' (expected interactive|analytics)"
            )),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Interactive => "interactive",
            Self::Analytics => "analytics",
        }
    }

    fn params(self) -> SimParams {
        match self {
            Self::Interactive => SimParams::interactive(),
            Self::Analytics => SimParams::analytics(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct BenchArgs {
    /// Run length as calendar parts (additive).
    pub duration: CalendarDuration,
    /// Warmup excluded from rate stats.
    pub warmup: CalendarDuration,
    pub scale: Scale,
    pub seed: u64,
    /// True when --seed was passed explicitly (then it overrides a params file).
    pub seed_set: bool,
    pub map_path: Option<PathBuf>,
    /// If set, load the full SimParams from this RON file instead of the
    /// --scale preset (sensitivity runs without recompilation).
    pub params_path: Option<PathBuf>,
    /// If set, write the effective preset params as RON and exit.
    pub dump_params: Option<PathBuf>,
    pub chunk_seconds: f32,
    pub json: bool,
    pub quiet: bool,
    pub verbose: bool,
    /// If set, write per-operation + global metrics time-series CSVs.
    pub csv: Option<PathBuf>,
    /// If set, write the final JSON summary object to this file.
    pub json_out: Option<PathBuf>,
    /// If set, write the layout as a glTF 2.0 model and exit.
    pub gltf_out: Option<PathBuf>,
}

impl Default for BenchArgs {
    fn default() -> Self {
        Self {
            duration: CalendarDuration {
                hours: 1.0,
                ..Default::default()
            },
            warmup: CalendarDuration {
                minutes: 6.0, // 0.1 h
                ..Default::default()
            },
            scale: Scale::Analytics,
            seed: 1,
            seed_set: false,
            map_path: None,
            params_path: None,
            dump_params: None,
            chunk_seconds: 30.0,
            json: false,
            quiet: false,
            verbose: false,
            csv: None,
            json_out: None,
            gltf_out: None,
        }
    }
}

pub fn print_help() {
    eprintln!(
        "\
ozonboxsort — sorting-center constructor + DES

USAGE:
  ozonboxsort                 Launch Bevy GUI editor/sim
  ozonboxsort gui             Same as above
  ozonboxsort bench [OPTS]    Headless throughput run on a map
  ozonboxsort help            Show this help

BENCH DURATION (calendar; flags add together):
  --days <F>        Simulated days
  --hours <F>       Simulated hours (default: 1 if no duration flags)
  --minutes <F>     Simulated minutes
  --seconds <F>     Simulated seconds
  --warmup-days <F> / --warmup-hours <F> / --warmup-minutes <F> / --warmup-seconds <F>
                    Warmup excluded from rate stats (default: 6 minutes)

OTHER:
  --scale <NAME>    interactive | analytics (default: analytics)
  --seed <U64>      RNG seed (default: 1; overrides rng_seed from --params)
  --map <PATH>      RON map path (default: built-in demo)
  --params <PATH>   Load full SimParams from a RON file (replaces the --scale
                    preset; edit any p_/t_/cap_/mtbf_ knob without recompiling)
  --dump-params <PATH>
                    Write the effective --scale preset as RON and exit
                    (dump -> edit -> rerun with --params)
  --chunk <F>       Sim seconds between progress prints (default: 30)
  --csv <PATH>      Write per-operation time-series CSV (+ <stem>.global.csv)
                    aggregated at 1min / 1h / 12h / 24h intervals
  --json            Print final report as one JSON object (stdout)
  --json-out <PATH> Write the final JSON summary object to a file
  --gltf <PATH>     Write the layout as a glTF 2.0 model and exit (open in
                    Blender / three.js / any model viewer)
  --quiet           No progress lines (final report only)
  --verbose         Extra ops diagnostics each progress tick

Calendar: Day 1 starts at 00:00:00. Time is counted in seconds → minutes → hours → days.
"
    );
}

pub fn parse_args(args: &[String]) -> Result<CliAction, String> {
    if args.is_empty() {
        return Ok(CliAction::Gui);
    }
    match args[0].as_str() {
        "help" | "-h" | "--help" => Ok(CliAction::Help),
        "gui" => Ok(CliAction::Gui),
        "bench" => Ok(CliAction::Bench(parse_bench(&args[1..])?)),
        other if other.starts_with('-') => Err(format!(
            "unknown option '{other}'. Try `ozonboxsort help` or put flags after `bench`."
        )),
        other => Err(format!(
            "unknown command '{other}'. Try `ozonboxsort help`."
        )),
    }
}

#[derive(Debug)]
pub enum CliAction {
    Gui,
    Help,
    Bench(BenchArgs),
}

fn parse_bench(args: &[String]) -> Result<BenchArgs, String> {
    let mut out = BenchArgs {
        duration: CalendarDuration::default(),
        warmup: CalendarDuration::default(),
        ..BenchArgs::default()
    };
    let mut dur_set = false;
    let mut warm_set = false;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--days" => {
                out.duration.days = next_f64(args, &mut i, a)?;
                dur_set = true;
            }
            "--hours" => {
                out.duration.hours = next_f64(args, &mut i, a)?;
                dur_set = true;
            }
            "--minutes" => {
                out.duration.minutes = next_f64(args, &mut i, a)?;
                dur_set = true;
            }
            "--seconds" => {
                out.duration.seconds = next_f64(args, &mut i, a)?;
                dur_set = true;
            }
            "--warmup-days" => {
                out.warmup.days = next_f64(args, &mut i, a)?;
                warm_set = true;
            }
            "--warmup-hours" | "--warmup" => {
                // `--warmup` kept as hours alias for older scripts
                out.warmup.hours = next_f64(args, &mut i, a)?;
                warm_set = true;
            }
            "--warmup-minutes" => {
                out.warmup.minutes = next_f64(args, &mut i, a)?;
                warm_set = true;
            }
            "--warmup-seconds" => {
                out.warmup.seconds = next_f64(args, &mut i, a)?;
                warm_set = true;
            }
            "--scale" => {
                out.scale = Scale::parse(&next_str(args, &mut i, a)?)?;
            }
            "--seed" => {
                out.seed = next_str(args, &mut i, a)?
                    .parse()
                    .map_err(|e| format!("--seed: {e}"))?;
                out.seed_set = true;
            }
            "--map" => {
                out.map_path = Some(PathBuf::from(next_str(args, &mut i, a)?));
            }
            "--gltf" => {
                out.gltf_out = Some(PathBuf::from(next_str(args, &mut i, a)?));
            }
            "--params" => {
                out.params_path = Some(PathBuf::from(next_str(args, &mut i, a)?));
            }
            "--dump-params" => {
                out.dump_params = Some(PathBuf::from(next_str(args, &mut i, a)?));
            }
            "--chunk" => {
                out.chunk_seconds = next_f32(args, &mut i, a)?;
            }
            "--csv" => {
                out.csv = Some(PathBuf::from(next_str(args, &mut i, a)?));
            }
            "--json" => {
                out.json = true;
            }
            "--json-out" => {
                out.json_out = Some(PathBuf::from(next_str(args, &mut i, a)?));
            }
            "--quiet" => {
                out.quiet = true;
            }
            "--verbose" | "-v" => {
                out.verbose = true;
            }
            "-h" | "--help" => {
                return Err("__help__".into());
            }
            other => return Err(format!("unknown bench option '{other}'")),
        }
        i += 1;
    }
    if !dur_set {
        out.duration.hours = 1.0;
    }
    if !warm_set {
        out.warmup.minutes = 6.0;
    }
    let target_s = out.duration.to_seconds();
    let warm_s = out.warmup.to_seconds();
    if target_s <= 0.0 {
        return Err("duration must be > 0 (use --days/--hours/--minutes/--seconds)".into());
    }
    if warm_s < 0.0 || warm_s >= target_s {
        return Err("warmup must be >= 0 and shorter than total duration".into());
    }
    if out.chunk_seconds <= 0.0 {
        return Err("--chunk must be > 0".into());
    }
    Ok(out)
}

fn next_str(args: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    *i += 1;
    args.get(*i)
        .cloned()
        .ok_or_else(|| format!("{flag} requires a value"))
}

fn next_f32(args: &[String], i: &mut usize, flag: &str) -> Result<f32, String> {
    next_str(args, i, flag)?
        .parse()
        .map_err(|e| format!("{flag}: {e}"))
}

fn next_f64(args: &[String], i: &mut usize, flag: &str) -> Result<f64, String> {
    next_str(args, i, flag)?
        .parse()
        .map_err(|e| format!("{flag}: {e}"))
}

fn load_map(path: Option<&PathBuf>) -> Result<Map, String> {
    match path {
        None => Ok(demo_map()),
        Some(p) => {
            let doc = MapDocument::load_ron(p)?;
            Ok(Map::from_document(doc))
        }
    }
}

#[derive(Debug, Clone)]
struct MetricSnap {
    time: f32,
    m: SimMetrics,
    live: u32,
    jammed: u32,
    truck_q: u32,
}

fn snap_metrics(world: &SimWorld) -> MetricSnap {
    let s = world.snapshot();
    MetricSnap {
        time: world.time,
        m: world.metrics.clone(),
        live: s.live_items,
        jammed: s.jammed_nodes,
        truck_q: s.truck_queue,
    }
}

fn rate(delta: u64, hours: f32) -> f32 {
    if hours <= 1e-6 {
        0.0
    } else {
        delta as f32 / hours
    }
}

/// One time-stamped snapshot for the analytics CSV export.
struct CsvSample {
    time: f32,
    m: SimMetrics,
    live: u32,
    jammed: u32,
    truck_q: u32,
    ops: Vec<(TileKind, OpAgg)>,
}

fn take_csv_sample(world: &SimWorld) -> CsvSample {
    let s = world.snapshot();
    CsvSample {
        time: world.time,
        m: world.metrics.clone(),
        live: s.live_items,
        jammed: s.jammed_nodes,
        truck_q: s.truck_queue,
        ops: world.op_stats(),
    }
}

/// Sample nearest a target time (samples are sorted ascending by time).
fn nearest_sample(samples: &[CsvSample], target: f32) -> &CsvSample {
    let mut best = 0usize;
    let mut best_d = f32::INFINITY;
    for (i, s) in samples.iter().enumerate() {
        let d = (s.time - target).abs();
        if d < best_d {
            best_d = d;
            best = i;
        }
        if s.time > target + 1e-3 {
            break;
        }
    }
    &samples[best]
}

fn op_agg_for<'a>(sample: &'a CsvSample, kind: TileKind) -> OpAgg {
    sample
        .ops
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, a)| *a)
        .unwrap_or_default()
}

/// `metrics.csv` -> `metrics.global.csv`.
fn global_csv_path(base: &std::path::Path) -> PathBuf {
    let stem = base.file_stem().and_then(|s| s.to_str()).unwrap_or("metrics");
    let ext = base.extension().and_then(|s| s.to_str()).unwrap_or("csv");
    base.with_file_name(format!("{stem}.global.{ext}"))
}

/// Write the per-operation + global time-series CSVs from the recorded samples,
/// aggregated at 1min / 1h / 12h / 24h grains. Returns the two paths written.
fn write_csv_reports(
    samples: &[CsvSample],
    base: &std::path::Path,
) -> std::io::Result<(PathBuf, PathBuf)> {
    let grains: [(&str, f32); 4] = [
        ("1min", 60.0),
        ("1h", 3600.0),
        ("12h", 43200.0),
        ("24h", 86400.0),
    ];
    let end_time = samples.last().map(|s| s.time).unwrap_or(0.0);

    let mut op = String::from(
        "interval,bucket_start_s,bucket_end_s,operation,nodes,items_processed,throughput_per_h,blocked_s,blocked_pct,cargo_end,queue_end\n",
    );
    let mut g = String::from(
        "interval,bucket_start_s,bucket_end_s,spawned,sorted,delivered,nonsort,scrap,noread,misload,fall,seal_fail,tare_empty,live_items,jammed_nodes,truck_queue,spawned_per_h,sorted_per_h,delivered_per_h\n",
    );

    for (label, grain) in grains {
        // Only emit a grain if the run is at least one bucket long.
        if grain > end_time + 1.0 {
            continue;
        }
        let mut prev = &samples[0];
        let mut b = grain;
        while b <= end_time + 1e-3 {
            let cur = nearest_sample(samples, b);
            let window = (cur.time - prev.time).max(1e-6);
            let bstart = prev.time;
            let bend = cur.time;

            // global row
            let d = |now: u64, was: u64| now.saturating_sub(was);
            let d_spawn = d(cur.m.spawned, prev.m.spawned);
            let d_sorted = d(cur.m.sorted, prev.m.sorted);
            let d_deliv = d(cur.m.delivered, prev.m.delivered);
            g.push_str(&format!(
                "{label},{bstart:.0},{bend:.0},{},{},{},{},{},{},{},{},{},{},{},{},{},{:.1},{:.1},{:.1}\n",
                d_spawn,
                d_sorted,
                d_deliv,
                d(cur.m.nonsort, prev.m.nonsort),
                d(cur.m.scrap, prev.m.scrap),
                d(cur.m.noread, prev.m.noread),
                d(cur.m.misload, prev.m.misload),
                d(cur.m.fall, prev.m.fall),
                d(cur.m.seal_fail, prev.m.seal_fail),
                d(cur.m.tare_empty, prev.m.tare_empty),
                cur.live,
                cur.jammed,
                cur.truck_q,
                d_spawn as f32 / window * 3600.0,
                d_sorted as f32 / window * 3600.0,
                d_deliv as f32 / window * 3600.0,
            ));

            // per-operation rows
            for (kind, agg) in &cur.ops {
                let pa = op_agg_for(prev, *kind);
                let d_tp = agg.throughput.saturating_sub(pa.throughput);
                let d_bl = (agg.blocked_time - pa.blocked_time).max(0.0);
                let per_h = d_tp as f32 / window * 3600.0;
                let blocked_pct = if agg.nodes > 0 {
                    (d_bl / (window * agg.nodes as f32) * 100.0).min(100.0)
                } else {
                    0.0
                };
                op.push_str(&format!(
                    "{label},{bstart:.0},{bend:.0},{},{},{},{:.1},{:.1},{:.2},{},{}\n",
                    op_label(*kind),
                    agg.nodes,
                    d_tp,
                    per_h,
                    d_bl,
                    blocked_pct,
                    agg.cargo,
                    agg.queue,
                ));
            }
            prev = cur;
            b += grain;
        }
    }

    let gpath = global_csv_path(base);
    std::fs::write(base, op)?;
    std::fs::write(&gpath, g)?;
    Ok((base.to_path_buf(), gpath))
}

/// Compact operation name for the CSV (conveyors collapse to one label).
fn op_label(kind: TileKind) -> &'static str {
    match kind {
        TileKind::ConveyorStraight | TileKind::ConveyorTurn | TileKind::ConveyorTee
        | TileKind::ConveyorTeeMerge | TileKind::ConveyorTeeSplit => "Conveyor",
        _ => kind.label(),
    }
}

pub fn run_bench(mut args: BenchArgs) -> Result<(), String> {
    // --dump-params: write the effective preset as an editable RON and exit.
    if let Some(path) = &args.dump_params {
        let mut params = args.scale.params();
        params.rng_seed = args.seed;
        params.save_ron(path)?;
        println!(
            "params ({}) written to {} — edit and rerun with `bench --params {}`",
            args.scale.label(),
            path.display(),
            path.display()
        );
        return Ok(());
    }

    // --gltf: write the layout as a 3D model and exit. Independent of any run,
    // so it does not wait for a simulation it does not use.
    if let Some(path) = &args.gltf_out {
        let map = load_map(args.map_path.as_ref())?;
        let doc = crate::map::gltf::export_gltf(&map);
        std::fs::write(path, doc).map_err(|e| format!("write {}: {e}", path.display()))?;
        println!(
            "glTF ({} tiles, {}x{} cells) written to {}",
            map.tiles().count(),
            map.bounds.width,
            map.bounds.height,
            path.display()
        );
        return Ok(());
    }

    let map = load_map(args.map_path.as_ref())?;
    let map_name = map.name.clone();
    let area = AreaReport::compute(&map);
    // Equipment inventory and its cost do not depend on the run, so they are
    // taken before the map moves into the world.
    let econ_breakdown = crate::map::economics::Economics::equipment_breakdown(&map);
    let econ_map = map.clone();
    let report = validate_map(&map);
    if !report.ok {
        let errs = report
            .errors
            .iter()
            .map(|e| e.message.as_str())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(format!("map validation failed: {errs}"));
    }

    let mut params = match &args.params_path {
        Some(p) => SimParams::load_ron(p)?,
        None => args.scale.params(),
    };
    // Explicit --seed wins; otherwise a params file keeps its own rng_seed.
    if args.seed_set || args.params_path.is_none() {
        params.rng_seed = args.seed;
    } else {
        args.seed = params.rng_seed;
    }
    let target = params.target_items_per_hour;
    let dock_ins = map
        .tiles()
        .filter(|t| t.kind == TileKind::DockIn)
        .count();
    let design = params.design_inflow_per_hour(dock_ins);
    let line = params.sorter_effective_items_per_hour();

    let mut world = SimWorld::default();
    world.apply(SimCommand::Start {
        map,
        params: params.clone(),
    });
    world.apply(SimCommand::SetSpeed(Speed::Max));

    let target_t = args.duration.to_seconds() as f32;
    let warmup_t = args.warmup.to_seconds() as f32;
    let wall0 = Instant::now();
    let end_cal = SimCalendar::from_seconds(target_t);

    if !args.quiet && !args.json {
        match &args.params_path {
            Some(p) => println!(
                "bench  map={map_name}  params={}  seed={}",
                p.display(),
                args.seed
            ),
            None => println!(
                "bench  map={map_name}  scale={}  seed={}",
                args.scale.label(),
                args.seed
            ),
        }
        println!(
            "       duration {}  → ends at {}",
            args.duration.format(true),
            end_cal.format_long(true)
        );
        println!(
            "       warmup {}  target={:.0}/h  design_in={:.0}/h  sorter={:.0}/h",
            args.warmup.format(true),
            target,
            design,
            line
        );
        if !report.warnings.is_empty() {
            println!("       warnings={}", report.warnings.len());
        }
    }

    // For CSV export we need samples at least once a minute and aligned to 60 s so
    // the 1-min / 1-h / 12-h / 24-h buckets land on real samples. Clamp the step.
    if args.csv.is_some() && (args.chunk_seconds > 60.0 || (60.0 % args.chunk_seconds) > 1e-3) {
        args.chunk_seconds = 60.0;
    }
    let mut samples: Vec<CsvSample> = Vec::new();
    if args.csv.is_some() {
        samples.push(take_csv_sample(&world)); // baseline at t=0
    }

    let mut warmup: Option<MetricSnap> = None;
    let mut next_print = args.chunk_seconds.min(target_t);
    let mut t = 0.0_f32;
    while t < target_t {
        let step_to = (t + args.chunk_seconds).min(target_t);
        if warmup.is_none() && step_to >= warmup_t && t < warmup_t {
            world.step_until(warmup_t);
            warmup = Some(snap_metrics(&world));
            if warmup_t < step_to {
                world.step_until(step_to);
            }
        } else {
            world.step_until(step_to);
        }
        t = step_to;

        if args.csv.is_some() {
            samples.push(take_csv_sample(&world));
        }

        if warmup.is_none() && world.time + 1e-3 >= warmup_t {
            warmup = Some(snap_metrics(&world));
        }

        if !args.quiet && !args.json && t + 1e-3 >= next_print {
            let s = snap_metrics(&world);
            let cal = SimCalendar::from_seconds(s.time);
            let d = world.ops_diag();
            println!(
                "  {}  spawned={:<8} sorted={:<8} delivered={:<8} live={:<5} jam={} q={}",
                cal.format_compact(),
                s.m.spawned,
                s.m.sorted,
                s.m.delivered,
                s.live,
                s.jammed,
                s.truck_q
            );
            if args.verbose {
                println!(
                    "           tare={} kty_stage={}/{} in_trucks={} cargo_left={} ship={}/{} chute={} ktya={} pal={} jam_path conv_down={} ev={}",
                    d.tare_pool,
                    d.kty_stage,
                    d.kty_stage_cap,
                    d.inbound_trucks,
                    d.inbound_cargo,
                    d.ship_cargo,
                    d.ship_pending,
                    d.chute_cargo,
                    d.live_ktya,
                    d.live_pallets,
                    d.conv_down,
                    d.events_queued
                );
            }
            if (s.time - t).abs() > 1.0 {
                eprintln!(
                    "warning: sim clock lag world.time={:.1} vs chunk t={:.1}",
                    s.time, t
                );
            }
            next_print = (next_print + args.chunk_seconds).min(target_t);
            if (target_t - next_print).abs() < 1e-3 {
                next_print = target_t;
            }
        }
    }

    let end = snap_metrics(&world);
    let warm = warmup.unwrap_or_else(|| MetricSnap {
        time: 0.0,
        m: SimMetrics::default(),
        live: 0,
        jammed: 0,
        truck_q: 0,
    });
    let wall = wall0.elapsed().as_secs_f32();
    let measure_h = ((end.time - warm.time) / 3600.0).max(0.0);
    let end_clock = SimCalendar::from_seconds(end.time);
    let elapsed = CalendarDuration::from_seconds(end.time as f64);
    debug_assert!((end_clock.to_seconds_f64() - end.time.floor() as f64).abs() < 1.0);

    let d_spawned = end.m.spawned.saturating_sub(warm.m.spawned);
    let d_sorted = end.m.sorted.saturating_sub(warm.m.sorted);
    let d_delivered = end.m.delivered.saturating_sub(warm.m.delivered);
    let d_dropped = end.m.dropped.saturating_sub(warm.m.dropped);

    let r_spawn = rate(d_spawned, measure_h);
    let r_sorted = rate(d_sorted, measure_h);
    let r_delivered = rate(d_delivered, measure_h);

    let util_sorted = if target > 0.0 {
        r_sorted / target * 100.0
    } else {
        0.0
    };
    let util_delivered = if target > 0.0 {
        r_delivered / target * 100.0
    } else {
        0.0
    };

    let params_file_json = match &args.params_path {
        Some(p) => format!("{:?}", p.display().to_string()),
        None => "null".to_string(),
    };
    // Economics belongs in the machine-readable output too: the text report is
    // for reading, but scripts and the dashboard consume the JSON, and a figure
    // that exists in only one of them is a figure that will drift.
    let econ_json = crate::map::economics::Economics::from_map(
        &econ_map,
        rate(d_sorted, measure_h) as f32,
        params.n_manual_workers + 20,
    );
    let json = format!(
            "{{\
\"map\":{map_name:?},\
\"scale\":{:?},\
\"params_file\":{params_file_json},\
\"seed\":{},\
\"calendar\":\"{}\",\
\"elapsed\":\"{}\",\
\"sim_seconds\":{:.3},\
\"sim_hours\":{:.6},\
\"warmup_seconds\":{:.3},\
\"measure_hours\":{:.6},\
\"wall_seconds\":{:.3},\
\"day\":{},\
\"hour\":{},\
\"minute\":{},\
\"second\":{},\
\"target_per_hour\":{:.1},\
\"design_inflow_per_hour\":{:.1},\
\"sorter_effective_per_hour\":{:.1},\
\"spawned\":{},\
\"sorted\":{},\
\"delivered\":{},\
\"dropped\":{},\
\"scrap\":{},\
\"noread\":{},\
\"misload\":{},\
\"fall\":{},\
\"nonsort\":{},\
\"trucks_in\":{},\
\"trucks_out\":{},\
\"live_end\":{},\
\"jammed_end\":{},\
\"truck_queue_end\":{},\
\"rate_spawned_per_hour\":{:.1},\
\"rate_sorted_per_hour\":{:.1},\
\"rate_delivered_per_hour\":{:.1},\
\"util_sorted_pct\":{:.2},\
\"util_delivered_pct\":{:.2},\
\"envelope_m2\":{:.0},\
\"process_m2\":{:.0},\
\"free_m2\":{:.0},\
\"area_utilization_pct\":{:.1},\
\"width_m\":{},\
\"height_m\":{},\
\"capex_mrub\":{:.0},\
\"equipment_mrub\":{:.0},\
\"building_mrub\":{:.0},\
\"opex_mrub_year\":{:.0},\
\"cost_per_parcel_rub\":{:.3},\
\"manual_cost_per_parcel_rub\":{:.3},\
\"headcount\":{},\
\"manual_headcount\":{},\
\"payback_years\":{:.1},\
\"parcels_per_year\":{:.0}\
}}",
            args.scale.label(),
            args.seed,
            end_clock.format_compact(),
            elapsed.format(false),
            end.time,
            end.time / 3600.0,
            warm.time,
            measure_h,
            wall,
            end_clock.day,
            end_clock.hour,
            end_clock.minute,
            end_clock.second,
            target,
            design,
            line,
            end.m.spawned,
            end.m.sorted,
            end.m.delivered,
            end.m.dropped,
            end.m.scrap,
            end.m.noread,
            end.m.misload,
            end.m.fall,
            end.m.nonsort,
            end.m.trucks_in_done,
            end.m.trucks_out_done,
            end.live,
            end.jammed,
            end.truck_q,
            r_spawn,
            r_sorted,
            r_delivered,
            util_sorted,
            util_delivered,
            area.envelope_m2,
            area.process_m2,
            area.free_m2,
            area.utilization() * 100.0,
            area.width_cells,
            area.height_cells,
            econ_json.capex_mrub(),
            econ_json.equipment_mrub,
            econ_json.building_mrub,
            econ_json.opex_mrub_year(),
            econ_json.cost_per_parcel_rub,
            econ_json.manual_cost_per_parcel_rub,
            econ_json.headcount,
            econ_json.manual_headcount,
            econ_json.payback_years,
            econ_json.parcels_per_year,
        );
    if let Some(p) = &args.json_out {
        std::fs::write(p, &json).map_err(|e| format!("write {}: {e}", p.display()))?;
    }
    if args.json {
        println!("{json}");
    } else {
        println!();
        println!("=== throughput report ===");
        println!("map            {map_name}");
        match &args.params_path {
            Some(p) => println!("params         {}", p.display()),
            None => println!("scale          {}", args.scale.label()),
        }
        println!("seed           {}", args.seed);
        println!("calendar       {}", end_clock.format_long(true));
        println!(
            "elapsed        {}  ({:.1} с)",
            elapsed.format(true),
            end.time
        );
        println!(
            "warmup         {}  measure {:.2} h",
            args.warmup.format(true),
            measure_h
        );
        println!("wall clock     {wall:.2} s");
        println!();
        println!("targets        {target:.0}/h  (design in {design:.0}/h, sorter {line:.0}/h)");
        println!();
        println!(
            "totals         spawned={:<8} sorted={:<8} delivered={:<8} dropped={}",
            end.m.spawned, end.m.sorted, end.m.delivered, end.m.dropped
        );
        println!(
            "quality        noread={} misload={} fall={} nonsort={} scrap={}",
            end.m.noread, end.m.misload, end.m.fall, end.m.nonsort, end.m.scrap
        );
        // §1.3 / §1.5 ask for these explicitly ("фактическая доля повреждений",
        // "доля повреждений содержимого") and they were counted but never shown.
        println!(
            "damage         unwrap={} (KTYa, §1.3)  open={} (parcels, §1.5)  seal_fail={} (§3а.6)",
            end.m.dmg_unwrap, end.m.dmg_open, end.m.seal_fail
        );
        println!(
            "trucks         in={} out={}  queue_end={}  live_end={}  jammed={}",
            end.m.trucks_in_done, end.m.trucks_out_done, end.truck_q, end.live, end.jammed
        );
        let d = world.ops_diag();
        println!(
            // `pal_buf` gates unloading: a full pallet buffer stops inbound
            // trucks releasing, which looks like starvation everywhere upstream
            // while the hall itself sits empty. Without it on this line that
            // failure mode is invisible.
            "ops            tare={}/{} scrap_pile={}/{} kty_stage={}/{} pal_pool={} pal_buf={}/{} trucks in={} out={} cargo_left={} conv_down={}",
            d.tare_pool,
            d.tare_store_cap,
            d.scrap_store,
            d.scrap_store_cap,
            d.kty_stage,
            d.kty_stage_cap,
            // The pallet pool (§5) and the trucks loading at the gates were the
            // two quantities `OpsDiag` carried that nothing ever printed.
            d.pallet_pool,
            d.pallet_buffer,
            params.cap_pallet_buffer,
            d.inbound_trucks,
            d.outbound_trucks,
            d.inbound_cargo,
            d.conv_down
        );
        // Where live items actually sit: the fastest way to see which node a jam
        // is banking up behind.
        {
            let mut by_kind = world.live_items_by_kind();
            by_kind.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
            let top: Vec<String> = by_kind
                .iter()
                .take(6)
                .filter(|(_, n)| *n > 0)
                .map(|(k, n)| format!("{}={}", k.label(), n))
                .collect();
            if !top.is_empty() {
                println!("live by node   {}", top.join("  "));
            }
        }
        println!();
        println!(
            "facility area  envelope {:.0} m²  ({}×{} m)  ·  {}",
            area.envelope_m2,
            area.width_cells,
            area.height_cells,
            area.target_verdict()
        );
        println!(
            "               process {:.0} m²  ·  free/aisle {:.0} m²  ·  utilization {:.0}%  ·  target {:.0}–{:.0} m²",
            area.process_m2,
            area.free_m2,
            area.utilization() * 100.0,
            crate::map::area::AREA_TARGET_LO,
            crate::map::area::AREA_TARGET_HI,
        );
        for (zone, m2) in &area.per_zone {
            println!("                 {:<40} {:>8.0} m²", zone.label(), m2);
        }
        // Analytical cross-check (doc/AREA_MODEL.md): the closed-form scheme must
        // reproduce the measured map. Only meaningful for the built-in demo layout.
        if map_name == "demo_islands_shipyard" {
            let predicted = crate::map::area_model::AreaScheme::demo().compute();
            let zones_match = predicted.per_zone.iter().all(|(z, want)| {
                area.per_zone
                    .iter()
                    .find(|(az, _)| az == z)
                    .map(|(_, got)| got == want)
                    .unwrap_or(false)
            }) && predicted.per_zone.len() == area.per_zone.len();
            let ok = predicted.envelope_m2 == area.envelope_m2
                && predicted.width_cells == area.width_cells
                && predicted.height_cells == area.height_cells
                && predicted.process_m2 == area.process_m2
                && predicted.free_m2 == area.free_m2
                && zones_match;
            println!(
                "area cross-check  analytical scheme {:.0} m² vs map {:.0} m²  ·  per-zone {}",
                predicted.envelope_m2,
                area.envelope_m2,
                if ok { "match ✓" } else { "MISMATCH ✗" }
            );
        }
        println!();
        // Bottleneck ranking (§5.3): operations ranked by cumulative blocked time —
        // the model surfacing its own узкие места, not just an external plot.
        let mut ops = world.op_stats();
        ops.retain(|(k, a)| {
            a.blocked_time > 0.0 && !matches!(k, TileKind::Wall | TileKind::Floor)
        });
        ops.sort_by(|a, b| {
            b.1.blocked_time
                .partial_cmp(&a.1.blocked_time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        println!("bottlenecks    (ops by blocked time — higher = more starved/blocked)");
        if ops.is_empty() {
            println!("  (none measurable)");
        } else {
            for (k, a) in ops.iter().take(5) {
                let pct = if end.time > 0.0 && a.nodes > 0 {
                    (a.blocked_time / (end.time * a.nodes as f32) * 100.0).min(100.0)
                } else {
                    0.0
                };
                println!(
                    "  {:<12} blocked {:>8.0} s  ({:>4.1}% node-time)  nodes={:<3} cargo={} queue={}",
                    op_label(*k),
                    a.blocked_time,
                    pct,
                    a.nodes,
                    a.cargo,
                    a.queue
                );
            }
        }
        println!();
        println!("steady rates   (after warmup)");
        println!("  spawned      {r_spawn:>10.0} /h");
        println!("  sorted       {r_sorted:>10.0} /h   ({util_sorted:.1}% of target)");
        println!("  delivered    {r_delivered:>10.0} /h   ({util_delivered:.1}% of target)");
        println!(
            "  dropped      {:>10.0} /h",
            rate(d_dropped, measure_h)
        );

        // §Economics (Q&A [17:38], [28:37]): what the facility costs to build
        // and run, and what that makes one parcel cost to handle. Equipment is
        // counted from the map, so the figures move with the layout rather than
        // being maintained by hand beside it.
        let econ = crate::map::economics::Economics::from_map(
            &econ_map,
            r_sorted as f32,
            params.n_manual_workers + 20,
        );
        println!();
        println!(
            "economics      capex {:.0} M₽ (equipment {:.0} + building {:.0})  ·  opex {:.0} M₽/yr",
            econ.capex_mrub(),
            econ.equipment_mrub,
            econ.building_mrub,
            econ.opex_mrub_year()
        );
        println!(
            "               {:.2} ₽/parcel automated  vs  {:.2} ₽/parcel by hand  ·  staff {} vs {}  ·  payback {:.1} yr",
            econ.cost_per_parcel_rub,
            econ.manual_cost_per_parcel_rub,
            econ.headcount,
            econ.manual_headcount,
            econ.payback_years
        );
        // Sizing: how many sorters the target actually needs once availability
        // is honest. Ten was enough only while 4-5% of the stream was written
        // off as inbound nonsort and planned service was ignored (Q&A [42:09]);
        // the figure belongs in the report rather than in a test.
        {
            let installed = econ_map
                .tiles()
                .filter(|t| t.kind == TileKind::Sorter)
                .count();
            let required = params.sorters_required();
            println!(
                "sizing         sorters {installed} installed vs {required} required  ·  availability {:.1}% (MTBF/MTTR {:.1}%, planned service {:.1}%)",
                params.sorter_availability() * 100.0,
                params.sorter_uptime_fraction() * 100.0,
                params.planned_service_fraction * 100.0
            );
        }

        // Service floor the organisers asked to see accounted for (Q&A [09:33],
        // [47:39]). Not tiles — a maintenance clearance is the absence of one —
        // so it is reported against free space rather than added to the zone
        // table, where it would count the same square metre twice.
        {
            use crate::map::area::service_areas;
            let machines = econ_map.tiles().filter(|t| t.kind.is_machine()).count();
            let areas = service_areas(
                machines,
                params.n_manual_workers + 20,
                params.cap_tare_store,
                params.cap_scrap_store,
            );
            let total: f32 = areas.iter().map(|(_, m2)| *m2).sum();
            println!(
                "service areas  {total:.0} m² of {:.0} m² free",
                area.free_m2
            );
            for (zone, m2) in &areas {
                println!("                 {:<30} {:>7.0} m²", zone.label(), m2);
            }
        }
        for (kind, count, cost) in econ_breakdown.iter().take(5) {
            println!("                 {:<12} x{:<5} {:>7.0} M₽", kind.label(), count, cost);
        }
    }

    if let Some(path) = &args.csv {
        if samples.len() < 2 {
            samples.push(take_csv_sample(&world));
        }
        let (op_path, g_path) = write_csv_reports(&samples, path)
            .map_err(|e| format!("write CSV {}: {e}", path.display()))?;
        if !args.quiet && !args.json {
            println!();
            println!(
                "csv            per-operation → {}\n               global        → {}",
                op_path.display(),
                g_path.display()
            );
        }
    }

    Ok(())
}
