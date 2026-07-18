//! Conveyor sprite handles and placeholder colors.
//!
//! Asset naming: `conveyor-{m|l}-{kind}-{frame}.png`
//! - kind 0 = **straight** (drawn **eastbound** `>`; rotate 0/90/180/270° for E/N/W/S)
//! - kind 1 = **turn** 90° (base art: in=W, out=N; rotate for other corners)
//! - frame 0/1 = animation
//!
//! Per `doc/sprite.md`: one straight + one turn per size — orientation is a transform,
//! not a second pre-drawn axis sheet.

use bevy::prelude::*;
use crate::map::{Rot, TileKind, TileSize};

const KIND_STRAIGHT: usize = 0;
const KIND_TURN: usize = 1;

#[derive(Resource, Default)]
pub struct GameAssets {
    /// [kind][frame] — kind 0 straight, kind 1 turn.
    pub conveyor_m: [[Handle<Image>; 2]; 2],
    pub conveyor_l: [[Handle<Image>; 2]; 2],
    /// DejaVu Sans Mono — covers Latin + Cyrillic (Bevy default lacks RU glyphs).
    pub font: Handle<Font>,
    pub loaded: bool,
}

pub fn load_assets(mut assets: ResMut<GameAssets>, asset_server: Res<AssetServer>) {
    for kind in 0..2 {
        for frame in 0..2 {
            let m = format!("conveyor-m-{kind}-{frame}.png");
            let l = format!("conveyor-l-{kind}-{frame}.png");
            assets.conveyor_m[kind][frame] = asset_server.load(m);
            assets.conveyor_l[kind][frame] = asset_server.load(l);
        }
    }
    assets.font = asset_server.load("fonts/ui.ttf");
    assets.loaded = true;
}

pub fn ui_font(assets: &GameAssets, size: f32) -> TextFont {
    TextFont {
        font: assets.font.clone(),
        font_size: size,
        ..default()
    }
}

pub fn conveyor_image<'a>(
    assets: &'a GameAssets,
    size: TileSize,
    kind: usize,
    frame: usize,
) -> Option<&'a Handle<Image>> {
    let frame = frame & 1;
    let kind = kind & 1;
    match size {
        TileSize::L => Some(&assets.conveyor_l[kind][frame]),
        TileSize::M | TileSize::S => Some(&assets.conveyor_m[kind][frame]),
    }
}

/// Sprite sheet kind: 0 = straight, 1 = turn.
/// Tees use colored placeholders — straight art on a merge looks like broken overlapping belts.
pub fn conveyor_sprite_kind(kind: TileKind) -> Option<usize> {
    match kind {
        TileKind::ConveyorStraight => Some(KIND_STRAIGHT),
        TileKind::ConveyorTurn => Some(KIND_TURN),
        TileKind::ConveyorTee => None,
        _ => None,
    }
}

/// Z rotation for the base art (straight faces E; turn base is W→N).
pub fn conveyor_rotation(rot: Rot) -> f32 {
    rot.as_radians()
}

pub fn placeholder_color(kind: TileKind) -> Color {
    match kind {
        TileKind::Floor => Color::srgb(0.45, 0.45, 0.48),
        TileKind::Wall => Color::srgb(0.22, 0.22, 0.25),
        TileKind::Source => Color::srgb(0.2, 0.75, 0.35),
        TileKind::Sink => Color::srgb(0.85, 0.35, 0.25),
        TileKind::Scanner => Color::srgb(0.9, 0.8, 0.2),
        TileKind::Sorter => Color::srgb(0.35, 0.55, 0.95),
        TileKind::Buffer => Color::srgb(0.65, 0.4, 0.85),
        TileKind::ShipBuffer => Color::srgb(0.45, 0.25, 0.55),
        TileKind::DockIn => Color::srgb(0.25, 0.6, 0.45),
        TileKind::Depalletizer => Color::srgb(0.55, 0.65, 0.3),
        TileKind::Singulator => Color::srgb(0.4, 0.7, 0.55),
        TileKind::ManualSort => Color::srgb(0.95, 0.55, 0.2),
        TileKind::Seal => Color::srgb(0.7, 0.45, 0.2),
        TileKind::Palletizer => Color::srgb(0.55, 0.35, 0.2),
        TileKind::DockOut => Color::srgb(0.7, 0.3, 0.35),
        TileKind::ConveyorStraight => Color::srgb(0.5, 0.5, 0.55),
        TileKind::ConveyorTurn => Color::srgb(0.55, 0.5, 0.35),
        TileKind::ConveyorTee => Color::srgb(0.42, 0.58, 0.52), // junction; labeled on map
    }
}

pub fn assets_path() -> String {
    let mut path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.pop(); // src/
    path.push("assets");
    path.to_string_lossy().into_owned()
}
