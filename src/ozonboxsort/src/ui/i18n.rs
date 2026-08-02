//! UI language: Russian by default, toggle to English.

use bevy::prelude::*;

#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Lang {
    #[default]
    Ru,
    En,
}

impl Lang {
    pub fn toggle(self) -> Self {
        match self {
            Lang::Ru => Lang::En,
            Lang::En => Lang::Ru,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::Ru => "RU",
            Lang::En => "EN",
        }
    }

    pub fn button_label(self) -> String {
        match self {
            Lang::Ru => format!("Язык {}", self.code()),
            Lang::En => format!("Lang {}", self.code()),
        }
    }
}

/// Static UI labels keyed for palette / toolbar refresh.
#[derive(Component, Clone, Copy)]
pub enum LocKey {
    PaletteTitle,
    PaletteHint,
    Hand,
    HudTitle,
    SectionStatus,
    SectionFlow,
    SectionCharts,
    SectionInspect,
    ActionValidate,
    ActionStart,
    ActionStop,
    ActionRotate,
    ActionDirDown,
    ActionDirUp,
    ActionLang,
    ActionPreview,
    ActionZones,
    ActionFloor,
    FooterHint,
}

pub fn t(lang: Lang, key: LocKey) -> &'static str {
    match (lang, key) {
        (Lang::Ru, LocKey::PaletteTitle) => "ПАЛИТРА",
        (Lang::En, LocKey::PaletteTitle) => "PALETTE",
        (Lang::Ru, LocKey::PaletteHint) => "1–0 кисть · Esc курсор",
        (Lang::En, LocKey::PaletteHint) => "1–0 brush · Esc hand",
        (Lang::Ru, LocKey::Hand) => "Курсор",
        (Lang::En, LocKey::Hand) => "Hand",
        (Lang::Ru, LocKey::HudTitle) => "Сортировочный центр",
        (Lang::En, LocKey::HudTitle) => "Sorting center",
        (Lang::Ru, LocKey::SectionStatus) => "СТАТУС",
        (Lang::En, LocKey::SectionStatus) => "STATUS",
        (Lang::Ru, LocKey::SectionFlow) => "ПОТОК",
        (Lang::En, LocKey::SectionFlow) => "FLOW",
        (Lang::Ru, LocKey::SectionCharts) => "ГРАФИКИ",
        (Lang::En, LocKey::SectionCharts) => "CHARTS",
        (Lang::Ru, LocKey::SectionInspect) => "ОСМОТР",
        (Lang::En, LocKey::SectionInspect) => "INSPECT",
        (Lang::Ru, LocKey::ActionValidate) => "Проверка",
        (Lang::En, LocKey::ActionValidate) => "Validate",
        (Lang::Ru, LocKey::ActionStart) => "Старт",
        (Lang::En, LocKey::ActionStart) => "Start",
        (Lang::Ru, LocKey::ActionStop) => "Стоп",
        (Lang::En, LocKey::ActionStop) => "Stop",
        (Lang::Ru, LocKey::ActionRotate) => "Поворот",
        (Lang::En, LocKey::ActionRotate) => "Rotate",
        (Lang::Ru, LocKey::ActionDirDown) => "Напр −",
        (Lang::En, LocKey::ActionDirDown) => "Dir −",
        (Lang::Ru, LocKey::ActionDirUp) => "Напр +",
        (Lang::En, LocKey::ActionDirUp) => "Dir +",
        (Lang::Ru, LocKey::ActionLang) => "Язык",
        (Lang::En, LocKey::ActionLang) => "Lang",
        (Lang::Ru, LocKey::ActionFloor) => "Этаж",
        (Lang::En, LocKey::ActionFloor) => "Floor",
        (Lang::Ru, LocKey::ActionZones) => "Зоны",
        (Lang::En, LocKey::ActionZones) => "Zones",
        (Lang::Ru, LocKey::ActionPreview) => "3D товар",
        (Lang::En, LocKey::ActionPreview) => "3D item",
        (Lang::Ru, LocKey::FooterHint) => {
            "ЛКМ поставить · ПКМ стереть · R поворот · [ ] направл. · Колёсико зум · F вся карта · F1 приёмка F2 сортировка F3 ворота · WASD/стрелки панорама · Пробел пауза · Tab скорость · , . спавн · − = направления"
        }
        (Lang::En, LocKey::FooterHint) => {
            "LMB place · RMB erase · R rotate · [ ] dir · Wheel zoom · F fit map · F1 intake F2 sorting F3 gates · WASD/arrows pan · Space pause · Tab speed · , . spawn · − = directions"
        }
    }
}

pub fn mode_label(lang: Lang, build: bool) -> &'static str {
    match (lang, build) {
        (Lang::Ru, true) => "Сборка",
        (Lang::Ru, false) => "Симуляция",
        (Lang::En, true) => "Build",
        (Lang::En, false) => "Run",
    }
}

pub fn brush_empty(lang: Lang) -> &'static str {
    match lang {
        Lang::Ru => "курсор",
        Lang::En => "hand",
    }
}

pub fn status_hand(lang: Lang) -> String {
    match lang {
        Lang::Ru => "Курсор пустой. Выберите кисть в палитре или цифрой 1–0.".into(),
        Lang::En => "Empty cursor. Pick a brush from the palette or keys 1–0.".into(),
    }
}

pub fn status_brush(lang: Lang, label: &str, size: &str) -> String {
    match lang {
        Lang::Ru => format!("кисть {label} ({size})"),
        Lang::En => format!("brush {label} ({size})"),
    }
}

pub fn status_placed(lang: Lang, label: &str, x: i32, y: i32) -> String {
    match lang {
        Lang::Ru => format!("поставлено {label} в ({x},{y})"),
        Lang::En => format!("placed {label} at ({x},{y})"),
    }
}

pub fn status_erased(lang: Lang, x: i32, y: i32) -> String {
    match lang {
        Lang::Ru => format!("стёрто ({x},{y})"),
        Lang::En => format!("erased ({x},{y})"),
    }
}

pub fn status_place_failed(lang: Lang, err: &str) -> String {
    match lang {
        Lang::Ru => format!("не удалось: {err}"),
        Lang::En => format!("place failed: {err}"),
    }
}

pub fn status_ok(lang: Lang, warnings: usize) -> String {
    match lang {
        Lang::Ru => format!("ОК ({warnings} предупр.)"),
        Lang::En => format!("OK ({warnings} warnings)"),
    }
}

pub fn status_cannot_start(lang: Lang, errors: &str) -> String {
    match lang {
        Lang::Ru => format!("Нельзя запустить: {errors}"),
        Lang::En => format!("Cannot start: {errors}"),
    }
}

pub fn status_run(lang: Lang) -> &'static str {
    match lang {
        Lang::Ru => "СИМ — грузовики и посылки идут",
        Lang::En => "RUN — trucks + parcels flowing",
    }
}

pub fn status_build(lang: Lang) -> &'static str {
    match lang {
        Lang::Ru => "Режим сборки",
        Lang::En => "Build mode",
    }
}

pub fn status_speed(lang: Lang, speed: &str) -> String {
    match lang {
        Lang::Ru => format!("скорость {speed}"),
        Lang::En => format!("speed {speed}"),
    }
}

/// Preview mode armed: every §2.6 face turn will be shown, pausing the run.
pub fn status_preview_on(lang: Lang) -> String {
    match lang {
        Lang::Ru => {
            "3D-режим включён: на каждом перевороте для пересканирования сим встаёт на паузу"
                .into()
        }
        Lang::En => "3D mode on: the run pauses at every rescan face turn".into(),
    }
}

/// Service / welfare floor the layout needs, against the free space it has.
pub fn status_zones(
    lang: Lang,
    needed_m2: f32,
    free_m2: f32,
    breakdown: &[(crate::map::area::ServiceArea, f32)],
) -> String {
    // Name the areas rather than only their total: "1707 m²" says nothing about
    // whether the staff rooms were counted, and these are exactly the zones the
    // organisers listed one by one.
    let detail = breakdown
        .iter()
        .map(|(z, m2)| format!("{} {m2:.0}", service_area_label(lang, *z)))
        .collect::<Vec<_>>()
        .join(", ");
    let _ = &detail;
    let fits = needed_m2 <= free_m2;
    match lang {
        Lang::Ru if fits => format!(
            "Служебные зоны: {needed_m2:.0} м² из {free_m2:.0} м² свободных — {detail}"
        ),
        Lang::Ru => format!(
            "Служебные зоны: {needed_m2:.0} м² не помещаются в {free_m2:.0} м² свободных — залу не хватает площади"
        ),
        Lang::En if fits => format!(
            "Service areas: {needed_m2:.0} m² of {free_m2:.0} m² free — {detail}"
        ),
        Lang::En => format!(
            "Service areas: {needed_m2:.0} m² do not fit in {free_m2:.0} m² free — the hall is short of floor"
        ),
    }
}

/// Short name of a service area, for the status line.
pub fn service_area_label(lang: Lang, area: crate::map::area::ServiceArea) -> &'static str {
    use crate::map::area::ServiceArea as A;
    match (lang, area) {
        (Lang::Ru, A::EquipmentService) => "обслуживание",
        (Lang::Ru, A::StaffRooms) => "персонал",
        (Lang::Ru, A::Staging) => "промхранение",
        (Lang::Ru, A::ScrapBaling) => "пресс",
        (Lang::Ru, A::TareStore) => "склад тары",
        (Lang::En, A::EquipmentService) => "service",
        (Lang::En, A::StaffRooms) => "staff",
        (Lang::En, A::Staging) => "staging",
        (Lang::En, A::ScrapBaling) => "baling",
        (Lang::En, A::TareStore) => "tare",
    }
}

/// Save/load attempted in the browser, which has no filesystem.
#[cfg(target_arch = "wasm32")]
pub fn status_no_filesystem(lang: Lang) -> String {
    match lang {
        Lang::Ru => "Сохранение и загрузка недоступны в браузере — карта строится кодом".into(),
        Lang::En => "Save and load need a filesystem; in the browser the map is built in code".into(),
    }
}

/// Storey switched, with the keyboard shortcut named so it is discoverable.
pub fn status_floor(lang: Lang, floors: crate::view::FloorView) -> String {
    use crate::view::FloorView;
    match (lang, floors) {
        (Lang::Ru, FloorView::All) => {
            "Все этажи: верхние показаны полупрозрачными. «Этаж» или PageUp — по одному".into()
        }
        (Lang::Ru, f) => format!(
            "Показан {} — «Этаж» или PageUp для следующего",
            floor_label(lang, f)
        ),
        (Lang::En, FloorView::All) => {
            "All floors, upper ones faded. Floor or PageUp steps through them one at a time".into()
        }
        (Lang::En, f) => format!(
            "Showing {} — Floor or PageUp for the next",
            floor_label(lang, f)
        ),
    }
}

/// Which storey the plan is showing.
pub fn floor_label(lang: Lang, floors: crate::view::FloorView) -> String {
    use crate::view::FloorView;
    match (lang, floors) {
        (Lang::Ru, FloorView::All) => "все этажи".into(),
        (Lang::Ru, FloorView::Single(0)) => "1 этаж".into(),
        (Lang::Ru, FloorView::Single(1)) => "мезонин".into(),
        (Lang::Ru, FloorView::Single(n)) => format!("уровень {n}"),
        (Lang::En, FloorView::All) => "all floors".into(),
        (Lang::En, FloorView::Single(0)) => "ground".into(),
        (Lang::En, FloorView::Single(1)) => "mezzanine".into(),
        (Lang::En, FloorView::Single(n)) => format!("level {n}"),
    }
}

/// Zone overlay switched off.
pub fn status_zones_off(lang: Lang) -> String {
    match lang {
        Lang::Ru => "Зоны выключены — обычный вид компоновки".into(),
        Lang::En => "Zone overlay off — normal layout view".into(),
    }
}

pub fn status_preview_off(lang: Lang) -> String {
    match lang {
        Lang::Ru => "3D-режим выключен".into(),
        Lang::En => "3D mode off".into(),
    }
}

/// A parcel was just turned onto a fresh face for a rescan (§2.6).
pub fn status_preview_turn(lang: Lang, item: u64, shape: &str, retry: u8) -> String {
    match lang {
        Lang::Ru => format!(
            "Переворот на новую грань: товар #{item} ({shape}), попытка {retry} · пауза, жмите скорость"
        ),
        Lang::En => format!(
            "Face turn for rescan: item #{item} ({shape}), retry {retry} · paused, press a speed"
        ),
    }
}

pub fn status_rot(lang: Lang, rot: u8) -> String {
    match lang {
        Lang::Ru => format!("поворот={rot}"),
        Lang::En => format!("rot={rot}"),
    }
}

pub fn default_status(lang: Lang) -> String {
    match lang {
        Lang::Ru => "Esc — пустой курсор. Палитра — кисть. ЛКМ/ПКМ — поставить/стереть.".into(),
        Lang::En => "Esc — empty cursor. Palette — brush. LMB/RMB — place/erase.".into(),
    }
}

pub fn tile_label(lang: Lang, kind: crate::map::TileKind) -> &'static str {
    use crate::map::TileKind::*;
    match (lang, kind) {
        (_, Floor) => "Floor",
        (Lang::Ru, Wall) => "Стена",
        (Lang::En, Wall) => "Wall",
        (Lang::Ru, Lift) => "Подъёмник",
        (Lang::En, Lift) => "Lift",
        (Lang::Ru, ConveyorStraight) => "Конв",
        (Lang::En, ConveyorStraight) => "Conv",
        (Lang::Ru, ConveyorTurn) => "Поворот",
        (Lang::En, ConveyorTurn) => "Turn",
        (Lang::Ru, ConveyorTurnCw) => "Поворот CW",
        (Lang::En, ConveyorTurnCw) => "Turn CW",
        (Lang::Ru, ConveyorTee) => "Тройник",
        (Lang::En, ConveyorTee) => "Tee",
        (Lang::Ru, ConveyorTeeMerge) => "T-слияние",
        (Lang::En, ConveyorTeeMerge) => "T-merge",
        (Lang::Ru, ConveyorTeeSplit) => "T-развилка",
        (Lang::En, ConveyorTeeSplit) => "T-split",
        (Lang::Ru, DockIn) => "ДокВх",
        (Lang::En, DockIn) => "DockIN",
        (Lang::Ru, Depalletizer) => "Депал",
        (Lang::En, Depalletizer) => "Depal",
        (Lang::Ru, Singulator) => "Сингул",
        (Lang::En, Singulator) => "Singul",
        (Lang::Ru, Source) => "Источник",
        (Lang::En, Source) => "Source",
        (Lang::Ru, Sink) => "Скат",
        (Lang::En, Sink) => "Chute",
        (Lang::Ru, Scanner) => "Сканер",
        (Lang::En, Scanner) => "Scanner",
        (Lang::Ru, Sorter) => "Сортер",
        (Lang::En, Sorter) => "Sorter",
        (Lang::Ru, Buffer) => "Буфер",
        (Lang::En, Buffer) => "Buffer",
        (Lang::Ru, ShipBuffer) => "ОтгрузБф",
        (Lang::En, ShipBuffer) => "ShipBuf",
        (Lang::Ru, Seal) => "Заклейка",
        (Lang::En, Seal) => "Seal",
        (Lang::Ru, Palletizer) => "Палет",
        (Lang::En, Palletizer) => "Pallet",
        (Lang::Ru, ManualSort) => "Ручная",
        (Lang::En, ManualSort) => "Manual",
        (Lang::Ru, DockOut) => "ДокВых",
        (Lang::En, DockOut) => "DockOUT",
    }
}

pub fn palette_entry(lang: Lang, kind: crate::map::TileKind, size: crate::map::TileSize) -> String {
    use crate::map::{TileKind, TileSize};
    let base = match (lang, kind, size) {
        (Lang::Ru, TileKind::ConveyorStraight, TileSize::M) => "Конв M",
        (Lang::En, TileKind::ConveyorStraight, TileSize::M) => "Conv M",
        (Lang::Ru, TileKind::ConveyorTurn, _) => "Поворот",
        (Lang::En, TileKind::ConveyorTurn, _) => "Turn",
        (Lang::Ru, TileKind::ConveyorTee, _) => "Тройник",
        (Lang::En, TileKind::ConveyorTee, _) => "Tee",
        (Lang::Ru, TileKind::ConveyorTeeMerge, _) => "T-слияние",
        (Lang::En, TileKind::ConveyorTeeMerge, _) => "T-merge",
        (Lang::Ru, TileKind::ConveyorTeeSplit, _) => "T-развилка",
        (Lang::En, TileKind::ConveyorTeeSplit, _) => "T-split",
        (Lang::Ru, TileKind::ConveyorStraight, TileSize::L) => "Конв L",
        (Lang::En, TileKind::ConveyorStraight, TileSize::L) => "Conv L",
        (Lang::Ru, TileKind::DockIn, _) => "Док ВХ",
        (Lang::En, TileKind::DockIn, _) => "Dock IN",
        (Lang::Ru, TileKind::Depalletizer, _) => "Депал",
        (Lang::En, TileKind::Depalletizer, _) => "Depal",
        (Lang::Ru, TileKind::Singulator, _) => "Сингул",
        (Lang::En, TileKind::Singulator, _) => "Singul",
        (Lang::Ru, TileKind::Source, _) => "Источник",
        (Lang::En, TileKind::Source, _) => "Source",
        (Lang::Ru, TileKind::Scanner, _) => "Сканер",
        (Lang::En, TileKind::Scanner, _) => "Scanner",
        (Lang::Ru, TileKind::Sorter, _) => "Сортер",
        (Lang::En, TileKind::Sorter, _) => "Sorter",
        (Lang::Ru, TileKind::Buffer, _) => "Буфер",
        (Lang::En, TileKind::Buffer, _) => "Buffer",
        (Lang::Ru, TileKind::Seal, _) => "Заклейка",
        (Lang::En, TileKind::Seal, _) => "Seal",
        (Lang::Ru, TileKind::Palletizer, _) => "Палетизатор",
        (Lang::En, TileKind::Palletizer, _) => "Palletizer",
        (Lang::Ru, TileKind::ShipBuffer, _) => "Отгруз буф",
        (Lang::En, TileKind::ShipBuffer, _) => "Ship buf",
        (Lang::Ru, TileKind::ManualSort, _) => "Ручная",
        (Lang::En, TileKind::ManualSort, _) => "Manual",
        (Lang::Ru, TileKind::Sink, _) => "Скат",
        (Lang::En, TileKind::Sink, _) => "Chute",
        (Lang::Ru, TileKind::DockOut, _) => "Док ВЫХ",
        (Lang::En, TileKind::DockOut, _) => "Dock OUT",
        (Lang::Ru, TileKind::Wall, _) => "Стена",
        (Lang::En, TileKind::Wall, _) => "Wall",
        _ => tile_label(lang, kind),
    };
    base.into()
}

pub fn speed_label(lang: Lang, paused: bool, label: &str) -> String {
    if paused {
        match lang {
            Lang::Ru => "ПАУЗА".into(),
            Lang::En => "PAUSE".into(),
        }
    } else {
        label.into()
    }
}

pub fn metrics_text(
    lang: Lang,
    calendar: &str,
    elapsed: &str,
    speed: &str,
    dirs: u16,
    live: u32,
    vis_max: u32,
    spawned: u64,
    sorted: u64,
    delivered: u64,
    dropped: u64,
    rate_h: f32,
    util: f32,
    target_k: f32,
    design: f32,
    line_rate: f32,
    ktya_open: f32,
    trucks_in: u64,
    trucks_out: u64,
    truck_q: u32,
    gate_busy: u32,
    gate_total: u32,
    jammed: u32,
    noread: u64,
    misload: u64,
    fall: u64,
    nonsort: u64,
    scrap: u64,
    tare_empty: u64,
) -> String {
    match lang {
        Lang::Ru => format!(
            "{calendar}\n\
             прошло {elapsed}  {speed}  напр={dirs}\n\
             живых {live}  (вид≤{vis_max})\n\
             \n\
             вх {spawned}  сорт. {sorted}  вых {delivered}\n\
             пад {dropped}  лом {scrap}  тара {tare_empty}\n\
             темп ~{rate_h:.0}/ч  ({util:.0}% от {target_k:.0}к)\n\
             \n\
             проект ~{design:.0}/ч  линия ~{line_rate:.0}/ч\n\
             КТЯ ~{ktya_open:.0}/ч\n\
             груз ВХ {trucks_in}  ВЫХ {trucks_out}\n\
             оч {truck_q}  ворота {gate_busy}/{gate_total}\n\
             \n\
             затор {jammed}  noread {noread}\n\
             misload {misload}  fall {fall}  nonsort {nonsort}"
        ),
        Lang::En => format!(
            "{calendar}\n\
             elapsed {elapsed}  {speed}  dirs={dirs}\n\
             live {live}  (vis≤{vis_max})\n\
             \n\
             in {spawned}  sorted {sorted}  out {delivered}\n\
             drop {dropped}  scrap {scrap}  tare {tare_empty}\n\
             rate ~{rate_h:.0}/h  ({util:.0}% of {target_k:.0}k)\n\
             \n\
             design ~{design:.0}/h  line ~{line_rate:.0}/h\n\
             KTYa ~{ktya_open:.0}/h\n\
             trucks IN {trucks_in}  OUT {trucks_out}\n\
             q {truck_q}  gates {gate_busy}/{gate_total}\n\
             \n\
             jammed {jammed}  noread {noread}\n\
             misload {misload}  fall {fall}  nonsort {nonsort}"
        ),
    }
}

pub fn charts_empty(lang: Lang) -> String {
    match lang {
        Lang::Ru => "запустите сим, чтобы увидеть графики\nпропускная  #\nочередь груз #\nзагрузка вор #".into(),
        Lang::En => "start sim to see charts\nthroughput #\ntruck queue #\ngate util  #".into(),
    }
}

pub fn charts_header(lang: Lang, n: usize) -> String {
    match lang {
        Lang::Ru => format!("последние {n} точек"),
        Lang::En => format!("last {n} samples"),
    }
}

pub fn charts_body(
    lang: Lang,
    header: &str,
    thr: &str,
    tq: &str,
    gu: &str,
    live: &str,
) -> String {
    match lang {
        Lang::Ru => format!(
            "{header}\n\
             пропускная/с  {thr}\n\
             очередь груз  {tq}\n\
             загрузка вор% {gu}\n\
             живых посылок {live}"
        ),
        Lang::En => format!(
            "{header}\n\
             throughput/s  {thr}\n\
             truck queue   {tq}\n\
             gate util %   {gu}\n\
             live items    {live}"
        ),
    }
}

pub fn inspect_item(
    lang: Lang,
    id: u64,
    shape: &str,
    dir: u16,
    mm: f32,
    nonsort: bool,
    log: &str,
) -> String {
    match lang {
        Lang::Ru => {
            format!("Посылка #{id}  {shape}  напр={dir}  {mm:.0}мм  nonsort={nonsort}\n{log}")
        }
        Lang::En => {
            format!("Item #{id}  {shape}  dir={dir}  {mm:.0}mm  nonsort={nonsort}\n{log}")
        }
    }
}

pub fn inspect_no_trucks(lang: Lang) -> &'static str {
    match lang {
        Lang::Ru => "Нет грузовиков — нажмите Старт.\nКлик по посылке — осмотр.",
        Lang::En => "No active trucks — press Start.\nClick a parcel to inspect.",
    }
}

pub fn inspect_trucks(lang: Lang, list: &str) -> String {
    match lang {
        Lang::Ru => format!("Активные грузовики:\n{list}"),
        Lang::En => format!("Active trucks:\n{list}"),
    }
}

pub fn inspect_placeholder(lang: Lang) -> &'static str {
    match lang {
        Lang::Ru => "Клик по посылке или смотрите грузовики",
        Lang::En => "Click a parcel or watch trucks",
    }
}
