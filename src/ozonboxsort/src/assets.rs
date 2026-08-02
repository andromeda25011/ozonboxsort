//! Conveyor sprite handles and placeholder colors.
//!
//! Asset naming: `conveyor-{s|m|l}-{kind}-{frame}.png`
//! - kind 0 = **straight** — west → east
//! - kind 1 = **turn** 90° — inbound west, outbound north (CCW)
//! - frame 0/1 = animation
//!
//! T-junctions (S only for now): `conveyor-s-2-{variant}-{frame}.png`
//! - variant 0 = **merge** — N+S in, W out
//! - variant 1 = **split** — W in, N+S out

use bevy::prelude::*;
use crate::map::{Rot, TileKind, TileSize};

const KIND_STRAIGHT: usize = 0;
const KIND_TURN: usize = 1;
/// Sprite-family index for T art (files use `2` in the name).
pub const KIND_TEE: usize = 2;
pub const TEE_MERGE: usize = 0;
pub const TEE_SPLIT: usize = 1;

#[derive(Resource, Default)]
pub struct GameAssets {
    /// [kind 0|1][frame] — straight / turn.
    pub conveyor_s: [[Handle<Image>; 2]; 2],
    pub conveyor_m: [[Handle<Image>; 2]; 2],
    pub conveyor_l: [[Handle<Image>; 2]; 2],
    /// S T-junctions: [variant 0=merge|1=split][frame].
    pub conveyor_s_tee: [[Handle<Image>; 2]; 2],
    /// DejaVu Sans Mono — covers Latin + Cyrillic (Bevy default lacks RU glyphs).
    pub font: Handle<Font>,
    pub loaded: bool,
}

pub fn load_assets(mut assets: ResMut<GameAssets>, asset_server: Res<AssetServer>) {
    for kind in 0..2 {
        for frame in 0..2 {
            let s = format!("conveyor-s-{kind}-{frame}.png");
            let m = format!("conveyor-m-{kind}-{frame}.png");
            let l = format!("conveyor-l-{kind}-{frame}.png");
            assets.conveyor_s[kind][frame] = asset_server.load(s);
            assets.conveyor_m[kind][frame] = asset_server.load(m);
            assets.conveyor_l[kind][frame] = asset_server.load(l);
        }
    }
    for variant in 0..2 {
        for frame in 0..2 {
            let path = format!("conveyor-s-2-{variant}-{frame}.png");
            assets.conveyor_s_tee[variant][frame] = asset_server.load(path);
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

/// Straight/turn sheet lookup. For T-junctions use [`conveyor_tee_image`].
pub fn conveyor_image<'a>(
    assets: &'a GameAssets,
    size: TileSize,
    kind: usize,
    frame: usize,
) -> Option<&'a Handle<Image>> {
    let frame = frame & 1;
    let kind = kind & 1;
    match size {
        TileSize::S => Some(&assets.conveyor_s[kind][frame]),
        TileSize::M => Some(&assets.conveyor_m[kind][frame]),
        TileSize::L => Some(&assets.conveyor_l[kind][frame]),
    }
}

pub fn conveyor_tee_image<'a>(
    assets: &'a GameAssets,
    variant: usize,
    frame: usize,
) -> Option<&'a Handle<Image>> {
    let variant = variant & 1;
    let frame = frame & 1;
    Some(&assets.conveyor_s_tee[variant][frame])
}

/// Sprite sheet selector for non-tee belts. Tees go through [`tee_sprite_variant`].
pub fn conveyor_sprite_kind(kind: TileKind) -> Option<usize> {
    match kind {
        TileKind::ConveyorStraight => Some(KIND_STRAIGHT),
        TileKind::ConveyorTurn => Some(KIND_TURN),
        // No clockwise corner art exists. Reusing the CCW sheet — flipped or not
        // — drew the belt bending the wrong way, which reads as a mistake on the
        // map. Falling through to the placeholder colour is honest: the tile is
        // real and carries flow, the picture for it simply has not been drawn.
        TileKind::ConveyorTurnCw => None,
        _ => None,
    }
}

/// `Some(TEE_MERGE|TEE_SPLIT)` when this tile has T art.
pub fn tee_sprite_variant(kind: TileKind) -> Option<usize> {
    match kind {
        TileKind::ConveyorTeeMerge => Some(TEE_MERGE),
        TileKind::ConveyorTeeSplit => Some(TEE_SPLIT),
        // Divert tee has no dedicated sheet yet — leave as placeholder.
        _ => None,
    }
}

/// Z rotation for base art (straight faces E; turn/merge/split bases as documented).
pub fn conveyor_rotation(rot: Rot) -> f32 {
    rot.as_radians()
}

pub fn placeholder_color(kind: TileKind) -> Color {
    match kind {
        TileKind::Floor => Color::srgb(0.45, 0.45, 0.48),
        TileKind::Wall => Color::srgb(0.22, 0.22, 0.25),
        // Vertical link between storeys — distinct from any belt colour.
        TileKind::Lift => Color::srgb(0.55, 0.40, 0.85),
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
        TileKind::ConveyorTurnCw => Color::srgb(0.5, 0.55, 0.4),
        TileKind::ConveyorTee => Color::srgb(0.42, 0.58, 0.52),
        TileKind::ConveyorTeeMerge => Color::srgb(0.35, 0.55, 0.48),
        TileKind::ConveyorTeeSplit => Color::srgb(0.48, 0.55, 0.35),
    }
}

/// Where Bevy should look for assets.
///
/// Native: an absolute path into the source tree, so `cargo run` works from any
/// working directory. WASM: a URL path relative to the page — the browser fetches
/// assets over HTTP and an absolute host path would 404.
pub fn assets_path() -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.pop(); // src/
        path.push("assets");
        path.to_string_lossy().into_owned()
    }
    #[cfg(target_arch = "wasm32")]
    {
        "assets".to_string()
    }
}
