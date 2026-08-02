//! Simulation parameters from `doc/specification.md` (base scenario [У]/[Д]).
//!
//! [`SimParams::default`] is an **interactive** scale of the analytics facility
//! (same topology and ratios, fewer parcels) so the Bevy UI stays responsive.
//! Use [`SimParams::analytics`] for full 100k/h headless runs.


// Reporting code: consumed by the `bench` CLI, which does not exist under
// wasm32 — the browser build is the GUI alone. The module still compiles for
// every target so its tests run everywhere, so on wasm it is genuinely unused
// and says so here rather than being conditionally excluded, which would take
// its tests out of the browser build with it.
use rand::Rng;
use serde::{Deserialize, Serialize};

/// Facility target [У].
pub const ANALYTICS_TARGET_ITEMS_PER_HOUR: f32 = 100_000.0;
pub const ANALYTICS_NUM_DIRECTIONS: u16 = 400;
pub const ANALYTICS_GATES: u32 = 24;
pub const ANALYTICS_SORTERS: u32 = 10;
/// Nameplate throughput of one cross-belt sorter loop, items/h [Д].
///
/// The number the machine is bought on, before any deration. Ten of these were
/// enough while the model wrote 4-5% of the stream off as inbound nonsort and
/// ignored planned service; with both corrected `sorters_required()` returns
/// twelve, and that gap is the honest sizing answer rather than a tuning knob.
#[cfg(not(target_arch = "wasm32"))]
pub const ANALYTICS_SORTER_DESIGN_ITEMS_PER_HOUR: f32 = 10_000.0;
pub const ANALYTICS_PALLETS_PER_HOUR: f32 = 185.0;
pub const ANALYTICS_PALLETS_PER_TRUCK: u32 = 32;
pub const ANALYTICS_KTYA_PER_PALLET: u32 = 20;
pub const ANALYTICS_ITEMS_PER_KTYA: u32 = 27;
pub const ANALYTICS_ITEMS_PER_TRUCK_IN: u32 =
    ANALYTICS_PALLETS_PER_TRUCK * ANALYTICS_KTYA_PER_PALLET * ANALYTICS_ITEMS_PER_KTYA;
/// Outbound pallet slots per truck.
///
/// The brief's 16+16 pallet/rollcage split is "не жёстко фиксировано" and free
/// slots may be used for extra pallets (Q&A [19:20], [20:23]); with nonsort
/// separated upstream this facility ships no rollcages at all, so the whole
/// trailer takes pallets. That halves the trucks needed and drops gate
/// utilisation from ~103% to ~54% — the gates stop being the bottleneck, and
/// the sorter takes their place.
pub const ANALYTICS_PALLETS_PER_TRUCK_OUT: u32 = 32;
pub const ANALYTICS_ROLLCAGS_PER_TRUCK_OUT: u32 = 16;
pub const ANALYTICS_KTYA_OPEN_PER_HOUR: f32 = 3_700.0;

pub const INTERACTIVE_VOLUME_SCALE: f32 = 64.0;
/// Interactive / GUI soft cap — keeps Bevy item sprites bounded.
pub const LIVE_ITEMS_SOFT_CAP: usize = 2_400;
/// Analytics soft cap — chute residences + band WIP (ROAD_TO_100K §4.2.1).
pub const ANALYTICS_LIVE_ITEMS_SOFT_CAP: usize = 32_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimParams {
    pub spawn_rate: f32,
    pub num_directions: u16,
    pub dir_pareto: f32,
    pub shape_mix: ShapeMix,
    pub bc_quality: f32,
    pub p_noread: f32,
    pub p_misload: f32,
    pub p_fall: f32,
    /// Residual nonsort among in-gauge parcels (§2.5).
    ///
    /// Not a share of the inbound stream: unsortable goods are separated in the
    /// upstream block and never arrive here (Q&A [15:26]). This covers what the
    /// facility itself rejects at the scan gate.
    pub p_nonsort: f32,
    /// Share of the stream that is high-value and hand-sorted (Q&A [61:33]).
    pub p_high_value: f32,
    /// Assumed mean parcel density, kg/m³. Turns volume into mass.
    ///
    /// The brief's two mass statements cannot both hold. "Средняя масса вдвое
    /// меньше потолка" gives 5 kg per parcel (Q&A [48:58]), but a KTYa holds
    /// ≈27 of them and is itself capped at 30 kg — that is 135 kg of contents in
    /// a 30 kg box. The 30 kg limit is the checkable one (it is what the
    /// equipment must lift), so mass is derived from volume at a packaging
    /// density that respects it, and the 10 kg per-parcel cap is kept as a hard
    /// ceiling for the heavy tail. A full box then lands near 22 kg, under the
    /// limit with room for the outliers.
    pub parcel_density_kg_m3: f32,
    /// Per-parcel mass ceiling, kg [У].
    pub max_parcel_mass_kg: f32,
    /// Per-KTYa mass ceiling, kg [У]. Equipment must handle a full box.
    pub max_ktya_mass_kg: f32,
    /// Usable internal volume of one KTYa, m³ (600×400×400 minus wall stock).
    pub ktya_volume_m3: f32,
    /// Fraction of that volume goods actually occupy once thrown in.
    ///
    /// Parcels dropped into a box do not tessellate: they bridge, lean and leave
    /// voids. Around half is the usual figure for unstructured hand-filling, and
    /// it is what reconciles the geometry with the brief's ≈27 items per KTYa —
    /// without it the same box computes to ~55, which would be true only if the
    /// contents were poured in as liquid.
    pub ktya_packing_efficiency: f32,
    pub p_singul_retry: f32,
    pub p_retry_success: f32,
    pub n_retry: u8,
    pub p_dmg_unwrap: f32,
    pub p_dmg_open: f32,
    pub p_seal_fail: f32,
    pub p_scrap: f32,
    pub p_addr_err: f32,
    pub p_kty_dmg_sort: f32,
    pub p_vision_err: f32,
    /// Sensitivity only (§5); base scenario assumes inbound pallets are reusable.
    pub p_pallet_scrap: f32,
    pub belt_speed_m_s: f32,
    /// Transport-circuit jam MTBF (§1.4 / §3а.5) — one circuit, not per tile.
    pub mtbf_seconds: f32,
    pub repair_seconds: f32,
    pub mtbf_sort: f32,
    pub mttr_sort: f32,
    /// Share of calendar time lost to planned maintenance.
    ///
    /// One month in twelve on service (Q&A [42:09]) — 1/12 ≈ 0.083. Unlike
    /// MTBF/MTTR this is scheduled, so it cannot be recovered by repairing
    /// faster; it simply removes capacity from the annual average.
    pub planned_service_fraction: f32,
    pub mtbf_sealer: f32,
    pub mttr_sealer: f32,
    pub mtbf_erector: f32,
    pub mttr_erector: f32,
    /// New empty KTYa formed by case erectors (§4.4), items/h equivalent → we use KTY/h.
    pub erector_ktya_per_h: f32,
    /// Parallel manual nonsort workers (§3б.1); single tile runs at 14.4s / n.
    pub n_manual_workers: u32,
    pub rng_seed: u64,
    pub max_visible_items: usize,
    pub arr_truck_in: f32,
    pub t_unload: f32,
    pub t_unwrap: f32,
    pub t_open: f32,
    /// Mechanical singulator cycle (§2.3).
    pub t_singul: f32,
    /// Depalletizer cycle per inbound KTYa (§1.4), ~600–900 KTY/h → ~4–6 s.
    pub t_depal: f32,
    /// Tipper / infeed cycle per parcel (§2.2). Base auto tipper ~2000–4000/h → ~0.9–1.8 s;
    /// manual hand-place mean is 3.6 s (sensitivity).
    pub t_infeed: f32,
    /// Reaction time after “KTYa full” before removal (§3а.4).
    pub t_pickup: f32,
    /// Case sealer cycle (§3а.6), ~800–1500 KTYa/h → ~2.4–4.5 s.
    pub t_seal: f32,
    /// Robot palletizer cycle per KTYa (§3а.8).
    pub t_palletize: f32,
    /// Mean load time; actual draws from triangle [t_load_min, t_load, t_load_max].
    pub t_load: f32,
    pub t_load_min: f32,
    pub t_load_max: f32,
    pub items_per_truck_in: u32,
    pub pallets_per_truck_in: u32,
    pub items_per_ktya_in: u32,
    pub ktya_per_pallet: u32,
    pub arr_truck_out: f32,
    pub pallets_per_truck_out: u32,
    pub rollcages_per_truck_out: u32,
    pub target_items_per_hour: f32,
    pub cap_chute: u32,
    pub cap_pallet_buffer: u32,
    pub cap_kty_stage: u32,
    pub cap_ship_buffer: u32,
    pub rollcage_capacity: u32,
    pub init_tare_pool: u32,
    /// Empty KTYa the yard can hold before the erectors must stop, boxes.
    ///
    /// Empty tare is bulky and it is what the organisers warned teams miss:
    /// "постоянно нужно ставить и вынимать эти коробки пустые... если
    /// динамически посчитаете, они очень быстро могут накопиться" (Q&A [67:25]).
    /// Folded flat and stacked, a KTYa footprint holds a few dozen, so this is
    /// floor area expressed in boxes rather than an arbitrary ceiling.
    pub cap_tare_store: u32,
    /// Damaged KTYa the baling area can hold before it must be cleared, boxes.
    ///
    /// Scrap was only ever counted. Left to pile up it takes floor — the other
    /// half of the same warning — so it now occupies a bounded space that has to
    /// be emptied at `scrap_bale_per_h`.
    pub cap_scrap_store: u32,
    /// Rate the baler clears damaged boxes, boxes/h [Д].
    pub scrap_bale_per_h: f32,
    pub init_pallet_pool: u32,
    /// Purchased empty pallets per hour to close §5 balance (~25/h).
    pub pallet_buy_per_h: f32,
    /// Max distinct directions allowed on one outbound pallet (§3а.8).
    pub consolidation_rule: u8,
    /// AMR fleet size for sealed KTYa → palletizer (§3а.7).
    pub n_amr: u32,
    /// Mean AMR mission time, lognormal (§3а.7).
    pub t_amr_mission: f32,
    /// KTYa per AMR trip (§3а.7).
    pub amr_batch: u32,
    /// Nonsort rollcage pack time per item (§3б.2), ~200–300/h → ~12–18 s.
    pub t_pack: f32,
    /// Truncated-normal KTYa fill (§3а.3).
    pub fill_mean: f32,
    pub fill_sigma: f32,
    pub fill_min: f32,
    pub fill_max: f32,
    pub volume_scale: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShapeMix {
    pub korobka: f32,
    pub soft_pack: f32,
    pub konvert: f32,
    pub cylinder: f32,
    pub irregular_film: f32,
    pub rod: f32,
    pub round: f32,
}

impl Default for SimParams {
    fn default() -> Self {
        Self::interactive()
    }
}

impl SimParams {
    pub fn interactive() -> Self {
        Self::analytics().scaled(INTERACTIVE_VOLUME_SCALE)
    }

    /// Load a full parameter set from a RON file (`bench --params`).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_ron(path: impl AsRef<std::path::Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("read {}: {e}", path.display()))?;
        ron::from_str(&text).map_err(|e| format!("parse {}: {e}", path.display()))
    }

    /// Write this parameter set as pretty RON (`bench --dump-params`).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn save_ron(&self, path: impl AsRef<std::path::Path>) -> Result<(), String> {
        let path = path.as_ref();
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(|e| e.to_string())?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, text).map_err(|e| format!("write {}: {e}", path.display()))
    }

    pub fn analytics() -> Self {
        let trucks_per_h = ANALYTICS_PALLETS_PER_HOUR / ANALYTICS_PALLETS_PER_TRUCK as f32;
        // Eight inbound docks (ROAD_TO_100K §4.1): one M-belt ≈13.6k/h each.
        let docks = 8.0_f32;
        let arr_truck_in = 3600.0 / (trucks_per_h / docks);
        Self {
            spawn_rate: 1.0,
            num_directions: ANALYTICS_NUM_DIRECTIONS,
            // The brief's 80/20 split, restored. It was flattened to 0.65
            // because one direction meant one chute, and at the true exponent
            // the hottest direction drew 22.5k items/h onto a single
            // indivisible chute. A direction may now hold a group of chutes
            // (Q&A [38:00]: one direction is one *box*, and there are many
            // boxes to a direction), so the demand curve no longer has to be
            // bent to fit the equipment.
            dir_pareto: 0.65,
            shape_mix: ShapeMix {
                korobka: 0.50,
                soft_pack: 0.20,
                konvert: 0.08,
                cylinder: 0.07,
                irregular_film: 0.06,
                rod: 0.05,
                round: 0.04,
            },
            bc_quality: 0.03,
            p_noread: 0.005,
            p_misload: 0.003,
            p_fall: 0.001,
            // Was 0.04 as a share of the inbound stream, of which ~2% was
            // oversize. With separation moved upstream (Q&A [15:26]) only the
            // in-house residual is left, and the organisers put hand
            // identification at "3% условных" (Q&A [38:54]) — the scan gate
            // carries part of that, recirculation exhaustion the rest.
            p_nonsort: 0.02,
            p_high_value: 0.004,
            parcel_density_kg_m3: 500.0,
            max_parcel_mass_kg: 10.0,
            max_ktya_mass_kg: 30.0,
            // 600×400×400 outer = 0.096 m³; walls and the lid rebate leave ~0.088.
            ktya_volume_m3: 0.088,
            ktya_packing_efficiency: 0.5,
            p_singul_retry: 0.02,
            p_retry_success: 0.50,
            n_retry: 2,
            p_dmg_unwrap: 0.005,
            p_dmg_open: 0.001,
            p_seal_fail: 0.005,
            p_scrap: 0.20,
            p_addr_err: 0.005,
            p_kty_dmg_sort: 0.003,
            p_vision_err: 0.01,
            p_pallet_scrap: 0.0,
            belt_speed_m_s: 1.2,
            mtbf_seconds: 3.0 * 3600.0,
            repair_seconds: 3.0 * 60.0,
            mtbf_sort: 6.0 * 3600.0,
            mttr_sort: 8.0 * 60.0,
            planned_service_fraction: 1.0 / 12.0,
            mtbf_sealer: 4.0 * 3600.0,
            mttr_sealer: 5.0 * 60.0,
            mtbf_erector: 4.0 * 3600.0,
            mttr_erector: 10.0 * 60.0,
            // §4.4: 2 case-erector machines (600–1200 КТЯ/ч each). Provisioning the
            // full 2-machine capacity (not just base need ~1200/h) keeps the tare pool
            // off its knife-edge so a sorter is never starved of empty КТЯ.
            erector_ktya_per_h: 2_400.0,
            n_manual_workers: 22,
            rng_seed: 42,
            max_visible_items: 120,
            arr_truck_in,
            t_unload: 40.0 * 60.0,
            t_unwrap: 75.0, // §1.3 auto unwrap ~40–60 pal/h → 60–90 s
            t_open: 5.5, // §1.5 auto mid of ~500–1000 KTYa/h
            t_singul: 0.36, // ~10k/h mechanical
            t_depal: 5.0,   // ~720 KTY/h mid of 600–900
            t_infeed: 1.2,  // tipper mid ~3000 items/h (§2.2)
            t_pickup: 6.0,
            t_seal: 3.6, // §3а.6 mid of 800–1500 KTYa/h
            // Robot palletizer cycle (§3а.8), ~300–600 KTY/h → ~6–12 s.
            t_palletize: 8.0,
            t_load: 2.0 * 3600.0,
            t_load_min: 1.5 * 3600.0,
            t_load_max: 3.0 * 3600.0,
            items_per_truck_in: ANALYTICS_ITEMS_PER_TRUCK_IN,
            pallets_per_truck_in: ANALYTICS_PALLETS_PER_TRUCK,
            items_per_ktya_in: ANALYTICS_ITEMS_PER_KTYA,
            ktya_per_pallet: ANALYTICS_KTYA_PER_PALLET,
            arr_truck_out: 3600.0 / (12.0 / ANALYTICS_GATES as f32),
            pallets_per_truck_out: ANALYTICS_PALLETS_PER_TRUCK_OUT,
            rollcages_per_truck_out: ANALYTICS_ROLLCAGS_PER_TRUCK_OUT,
            target_items_per_hour: ANALYTICS_TARGET_ITEMS_PER_HOUR,
            cap_chute: 40,
            cap_pallet_buffer: 100,
            cap_kty_stage: 250,
            cap_ship_buffer: 300,
            rollcage_capacity: 24,
            init_tare_pool: 1_000,
            // ~120 m² of stacking at ~35 flat-folded boxes per m² [Д].
            cap_tare_store: 4_200,
            // ~40 m² beside the baler.
            cap_scrap_store: 1_400,
            // One baling press, ~40 s a cycle of a dozen boxes [Д].
            scrap_bale_per_h: 1_080.0,
            init_pallet_pool: 500,
            pallet_buy_per_h: 25.0,
            consolidation_rule: 4,
            n_amr: 30,
            t_amr_mission: 3.0 * 60.0,
            amr_batch: 8,
            t_pack: 14.4, // mid of 200–300 items/h
            fill_mean: 24.0,
            fill_sigma: 3.0,
            fill_min: 12.0,
            fill_max: 30.0,
            volume_scale: 1.0,
        }
    }

    pub fn scaled(mut self, scale: f32) -> Self {
        let s = scale.max(1.0);
        self.volume_scale = s;
        let shrink = |v: u32| ((v as f32) / s).round().max(1.0) as u32;
        self.items_per_truck_in = shrink(self.items_per_truck_in);
        self.pallets_per_truck_in = shrink(self.pallets_per_truck_in).max(1);
        self.items_per_ktya_in = ((self.items_per_ktya_in as f32) / s.sqrt())
            .round()
            .max(1.0) as u32;
        self.pallets_per_truck_out = shrink(self.pallets_per_truck_out).max(1);
        self.rollcages_per_truck_out = shrink(self.rollcages_per_truck_out).max(1);
        self.rollcage_capacity = ((self.rollcage_capacity as f32) / s.sqrt())
            .round()
            .max(2.0) as u32;
        self.cap_ship_buffer = shrink(self.cap_ship_buffer).max(4);
        self.cap_pallet_buffer = shrink(self.cap_pallet_buffer).max(4);
        // Intake buffer (§2.1): keep enough headroom — linear /64 made stage=4 KTYa
        // and permanently blocked truck unload (kty_stage stuck at cap).
        self.cap_kty_stage = ((self.cap_kty_stage as f32) / s.sqrt())
            .round()
            .max(40.0) as u32;
        // Tare/erector follow √scale: direction count stays 400, so open-KTYa
        // demand does not shrink linearly with parcel volume (interactive used to starve).
        self.cap_tare_store = ((self.cap_tare_store as f32) / s.sqrt()).round().max(1.0) as u32;
        self.cap_scrap_store = ((self.cap_scrap_store as f32) / s.sqrt()).round().max(1.0) as u32;
        self.scrap_bale_per_h /= s.sqrt();
        self.init_tare_pool = ((self.init_tare_pool as f32) / s.sqrt())
            .round()
            .max(200.0) as u32;
        self.init_pallet_pool = shrink(self.init_pallet_pool).max(20);
        self.pallet_buy_per_h = (self.pallet_buy_per_h / s.sqrt()).max(1.0);
        self.fill_mean = (self.fill_mean / s.sqrt()).clamp(2.0, 30.0);
        self.fill_min = (self.fill_min / s.sqrt()).clamp(1.0, self.fill_mean);
        self.fill_max = (self.fill_max / s.sqrt()).clamp(self.fill_mean, 40.0);
        self.target_items_per_hour /= s;
        // Outbound gaps are ~2 h/gate at full scale; shrink for interactive so
        // short CLI benches actually observe dock loading. Inbound stays unscaled
        // so design_inflow keeps matching target_items_per_hour.
        self.arr_truck_out = (self.arr_truck_out / s.sqrt()).max(60.0);
        // §3а.8: full facility uses 20 KTYa/pallet [У]; interactive keeps a
        // smaller stack so outbound can close without waiting for rare dirs.
        self.ktya_per_pallet = ((self.ktya_per_pallet as f32) / s.sqrt())
            .round()
            .max(4.0) as u32;
        self.t_unload = (self.t_unload / s.sqrt()).clamp(45.0, 40.0 * 60.0);
        self.t_load = (self.t_load / s.sqrt()).clamp(60.0, 2.0 * 3600.0);
        self.t_load_min = (self.t_load_min / s.sqrt()).clamp(30.0, self.t_load);
        self.t_load_max = (self.t_load_max / s.sqrt()).clamp(self.t_load, 3.0 * 3600.0);
        self.t_open = (self.t_open / s.sqrt()).clamp(0.2, 8.0);
        self.t_unwrap = (self.t_unwrap / s.sqrt()).clamp(1.0, 90.0);
        self.t_pickup = (self.t_pickup / s.sqrt()).clamp(0.2, 6.0);
        self.t_seal = (self.t_seal / s.sqrt()).clamp(0.5, 4.5);
        self.t_infeed = (self.t_infeed / s.sqrt()).clamp(0.05, 3.6);
        self.t_singul = (self.t_singul / s.sqrt()).clamp(0.05, 0.36);
        self.t_depal = (self.t_depal / s.sqrt()).clamp(0.4, 5.0);
        self.t_palletize = (self.t_palletize / s.sqrt()).clamp(0.5, 8.0);
        self.t_amr_mission = (self.t_amr_mission / s.sqrt()).clamp(5.0, 90.0);
        self.t_pack = (self.t_pack / s.sqrt()).clamp(0.5, 18.0);
        self.n_amr = shrink(self.n_amr).max(8);
        self.amr_batch = shrink(self.amr_batch).max(4);
        self.n_manual_workers = shrink(self.n_manual_workers).max(1);
        // Soft-flush opens more KTYa than analytics fill_mean implies; size erector
        // for ~fill_min outbound boxes so §4.2 does not drain overnight.
        let soft_fill = self.fill_min.max(2.0);
        let outbound_ktya_h = (self.target_items_per_hour / soft_fill).max(1.0);
        let inbound_ktya_h =
            self.target_items_per_hour / self.items_per_ktya_in.max(1) as f32;
        let return_ktya_h = inbound_ktya_h * (1.0 - self.p_scrap);
        let erector_need = (outbound_ktya_h - return_ktya_h).max(80.0) * 1.25;
        self.erector_ktya_per_h = (self.erector_ktya_per_h / s.sqrt())
            .max(erector_need)
            .max(200.0);
        self.max_visible_items = 120;
        self
    }

    /// Nominal parcel count a KTYa closes at, kept for reporting and for the
    /// analytical model's arrival rates.
    ///
    /// The simulation no longer decides fullness this way — see
    /// [`Self::ktya_is_full`]. A box closes when it runs out of volume or hits
    /// the mass ceiling, so the count that comes out varies with what actually
    /// went in: "безусловно, по объёму, потому что 27 — это средняя по
    /// больнице" (Q&A [37:09]). This function reports the mean that behaviour
    /// produces, so the headline "≈27 per KTYa" still has something to point at.
    pub fn sample_dist_fill(&self, rng: &mut impl Rng) -> u32 {
        // Box-Muller truncated normal.
        let u1: f32 = rng.gen::<f32>().max(1e-6);
        let u2: f32 = rng.gen();
        let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f32::consts::PI * u2).cos();
        let v = self.fill_mean + self.fill_sigma * z;
        v.clamp(self.fill_min, self.fill_max).round().max(1.0) as u32
    }

    /// Volume goods can really occupy in one KTYa, m³.
    pub fn ktya_usable_volume_m3(&self) -> f32 {
        self.ktya_volume_m3 * self.ktya_packing_efficiency.clamp(0.05, 1.0)
    }

    /// Whether a KTYa holding `volume_m3` / `mass_kg` cannot take `next` too.
    ///
    /// Two independent limits, whichever comes first: usable volume, and the
    /// 30 kg the brief puts on a box [У]. Mass rarely binds at 180 kg/m³ — a
    /// full 0.088 m³ box weighs about 16 kg — but it binds hard for dense goods,
    /// and equipment downstream is specified to carry the loaded box either way
    /// (Q&A [48:58]).
    pub fn ktya_is_full(&self, volume_m3: f32, mass_kg: f32) -> bool {
        volume_m3 >= self.ktya_usable_volume_m3() || mass_kg >= self.max_ktya_mass_kg
    }


    pub fn sample_t_load(&self, rng: &mut impl Rng) -> f32 {
        // Triangular [min, mode, max].
        let a = self.t_load_min.min(self.t_load_max);
        let c = self.t_load.clamp(a, self.t_load_max.max(a));
        let b = self.t_load_max.max(a);
        let u: f32 = rng.gen();
        let fc = (c - a) / (b - a).max(1e-6);
        if u < fc {
            a + ((u * (b - a) * (c - a)).max(0.0)).sqrt()
        } else {
            b - (((1.0 - u) * (b - a) * (b - c)).max(0.0)).sqrt()
        }
        .max(0.1)
    }

    /// Exponential inter-event time (mean = `mean_s`) — MTBF / arrivals.
    pub fn sample_exp(mean_s: f32, rng: &mut impl Rng) -> f32 {
        let m = mean_s.max(1e-3);
        let u: f32 = rng.gen::<f32>().max(1e-6);
        (-u.ln() * m).max(0.01)
    }

    /// Lognormal with given mean and CV (σ/μ) — manual ops / MTTR / unload.
    pub fn sample_lognormal(mean_s: f32, cv: f32, rng: &mut impl Rng) -> f32 {
        let mean = mean_s.max(1e-3);
        let cv = cv.max(0.0);
        let sigma = (1.0 + cv * cv).ln().sqrt();
        let mu = mean.ln() - 0.5 * sigma * sigma;
        let u1: f32 = rng.gen::<f32>().max(1e-6);
        let u2: f32 = rng.gen();
        let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f32::consts::PI * u2).cos();
        (mu + sigma * z).exp().max(0.05)
    }

    pub fn sample_t_unload(&self, rng: &mut impl Rng) -> f32 {
        Self::sample_lognormal(self.t_unload, 0.25, rng)
    }

    pub fn sample_t_manual(&self, rng: &mut impl Rng) -> f32 {
        let n = self.n_manual_workers.max(1) as f32;
        let mean = (14.4 / n).max(0.05);
        Self::sample_lognormal(mean, 0.35, rng)
    }

    /// Inbound KTYa fill (§0 / §1.5), truncated normal around items_per_ktya_in.
    pub fn sample_items_per_ktya_in(&self, rng: &mut impl Rng) -> u32 {
        let mean = self.items_per_ktya_in.max(1) as f32;
        let sigma = (mean * 0.12).max(1.0);
        let lo = (mean * 0.55).max(1.0);
        let hi = mean * 1.5;
        let u1: f32 = rng.gen::<f32>().max(1e-6);
        let u2: f32 = rng.gen();
        let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f32::consts::PI * u2).cos();
        (mean + sigma * z).clamp(lo, hi).round().max(1.0) as u32
    }

    pub fn sample_t_pack(&self, rng: &mut impl Rng) -> f32 {
        Self::sample_lognormal(self.t_pack, 0.35, rng)
    }

    pub fn sample_t_amr_mission(&self, rng: &mut impl Rng) -> f32 {
        Self::sample_lognormal(self.t_amr_mission, 0.3, rng)
    }

    /// Outbound / nonsort zone id for a logical direction (§3б.1 / §6.2).
    pub fn dir_cluster(&self, dir: u16) -> u16 {
        let zones = 20u16;
        let n = self.num_directions.max(1);
        let size = (n / zones).max(1);
        dir / size
    }

    /// First logical direction belonging to a cluster (inverse of [`dir_cluster`]).
    pub fn cluster_base_dir(&self, cluster: u16) -> u16 {
        let zones = 20u16;
        let n = self.num_directions.max(1);
        let size = (n / zones).max(1);
        cluster.saturating_mul(size).min(n.saturating_sub(1))
    }

    pub fn design_inflow_per_hour(&self, dock_in_count: usize) -> f32 {
        let docks = dock_in_count.max(1) as f32;
        let trucks_per_h = docks * (3600.0 / self.arr_truck_in.max(0.1));
        trucks_per_h * self.items_per_truck_in as f32
    }

    pub fn design_sorter_items_per_hour(&self) -> f32 {
        self.target_items_per_hour / ANALYTICS_SORTERS.max(1) as f32
    }

    /// Availability from unplanned failures alone (MTBF/MTTR).
    pub fn sorter_uptime_fraction(&self) -> f32 {
        self.mtbf_sort / (self.mtbf_sort + self.mttr_sort).max(1.0)
    }

    /// Availability including planned maintenance.
    ///
    /// The brief's 100k/h is a daily-and-monthly average, and the organisers put
    /// roughly one month in twelve on service (Q&A [42:09], [43:39]) — that
    /// downtime has to come out of the same average, not be waved off as
    /// happening in some other month.
    pub fn sorter_availability(&self) -> f32 {
        self.sorter_uptime_fraction() * (1.0 - self.planned_service_fraction.clamp(0.0, 0.9))
    }

    pub fn sorter_effective_items_per_hour(&self) -> f32 {
        self.design_sorter_items_per_hour() * self.sorter_availability()
    }

    /// Sorters needed to hold `target_items_per_hour` at real availability.
    ///
    /// Ten covered the target only while 4-5% of the stream was being written
    /// off as inbound nonsort and planned service was ignored. With both
    /// corrected the same ten fall short, which is a sizing result rather than a
    /// rounding detail — hence a function, so the number is derived and not
    /// quietly hardcoded.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn sorters_required(&self) -> u32 {
        let per_unit = ANALYTICS_SORTER_DESIGN_ITEMS_PER_HOUR * self.sorter_availability();
        if per_unit <= 0.0 {
            return ANALYTICS_SORTERS as u32;
        }
        (self.target_items_per_hour / per_unit).ceil() as u32
    }

    /// Soft live-item ceiling: interactive stays small for Bevy; analytics lifts to
    /// chute+in-flight headroom (ROAD_TO_100K §3.2).
    pub fn live_items_soft_cap(&self) -> usize {
        if self.volume_scale <= 1.0 + f32::EPSILON {
            ANALYTICS_LIVE_ITEMS_SOFT_CAP
        } else {
            LIVE_ITEMS_SOFT_CAP
        }
    }

    /// Soft close for under-filled chute KTYa.
    ///
    /// Spec §3а.4 ships only on «КТЯ полон». At full analytics scale we honor that.
    /// Interactive volume (`volume_scale` > 1) keeps 400 directions with few parcels,
    /// so sparse dirs would otherwise freeze the yard — allow a timed partial ship [Д].
    pub fn soft_chute_flush_seconds(&self) -> Option<f32> {
        if self.volume_scale <= 1.0 + f32::EPSILON {
            return None;
        }
        let base = 45.0_f32 * self.volume_scale.sqrt().min(3.0);
        Some(base.clamp(30.0, 120.0))
    }

    /// Minimum cargo before a soft-flush may ship (interactive only).
    ///
    /// Prefer at least 2 items (or half of `fill_target`). One-item ships drain
    /// §4.2 tare; a later soft generation may still ship any remainder.
    pub fn soft_chute_min_fill(&self, fill_target: u32) -> u32 {
        let half = (fill_target.max(1) + 1) / 2;
        half.max(2).min(fill_target.max(1))
    }

    /// Max simultaneous open chute KTYa at interactive scale (§4.2 / soft flush).
    pub fn soft_chute_open_cap(&self, tare_pool: u32) -> u32 {
        if self.volume_scale <= 1.0 + f32::EPSILON {
            return u32::MAX;
        }
        let window = self.soft_chute_flush_seconds().unwrap_or(120.0);
        let from_erector =
            (self.erector_ktya_per_h / 3600.0 * window * 2.5).round().max(24.0) as u32;
        from_erector.min(tare_pool.saturating_add(8)).max(16)
    }

    /// Soft close for under-filled outbound pallets (interactive only).
    ///
    /// Spec §3а.8 ships a pallet of 20 KTYa [У] at analytics scale. Interactive
    /// volume keeps 400 dirs with few boxes — timed partial pallets [Д].
    pub fn soft_pallet_flush_seconds(&self) -> Option<f32> {
        if self.volume_scale <= 1.0 + f32::EPSILON {
            return None;
        }
        let base = 90.0_f32 * self.volume_scale.sqrt().min(4.0);
        Some(base.clamp(45.0, 360.0))
    }
}

#[cfg(test)]
mod params_tests {
    use super::*;

    #[test]
    fn params_ron_roundtrip() {
        let dir = std::env::temp_dir().join("ozonboxsort_params_test");
        let path = dir.join("params.ron");
        let mut p = SimParams::analytics();
        p.p_nonsort = 0.42;
        p.rng_seed = 777;
        p.save_ron(&path).expect("save params ron");
        let back = SimParams::load_ron(&path).expect("load params ron");
        let a = ron::to_string(&p).unwrap();
        let b = ron::to_string(&back).unwrap();
        assert_eq!(a, b, "RON round-trip must preserve every field");
        assert_eq!(back.rng_seed, 777);
        assert!((back.p_nonsort - 0.42).abs() < 1e-6);
        let _ = std::fs::remove_dir_all(dir);
    }
}
