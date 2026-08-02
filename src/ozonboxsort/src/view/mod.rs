//! Map and item visualization from Map + SimSnapshot (render ≠ sim).

use bevy::prelude::*;
use crate::assets::{
    conveyor_image, conveyor_rotation, conveyor_sprite_kind, conveyor_tee_image,
    placeholder_color, tee_sprite_variant, GameAssets, KIND_TEE,
};
use crate::build::MapRes;
use crate::map::{NodeId, TileKind, TileSize, TILE_PX};
use crate::sim::SnapCache;
use crate::ui::i18n::{self, Lang};
use crate::AppMode;

#[derive(Resource, Default)]
pub struct RebuildMap {
    pub needed: bool,
    pub highlight_errors: Vec<NodeId>,
}

#[derive(Component)]
pub struct MapTileVisual;

#[derive(Component)]
pub struct ItemVisual {
    pub id: u64,
}

#[derive(Component)]
pub struct JamOverlay {
    pub _node: NodeId,
}

#[derive(Component)]
pub struct FloorRoot;

/// Which storeys the plan is showing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FloorView {
    /// Every storey at once, upper ones fading back.
    ///
    /// The default, because a single floor hides the fact that there is another
    /// one: the mezzanine holds all four hundred chutes, and a plan showing only
    /// the ground floor looks like a hall with no sorting in it. Fading rather
    /// than stacking flat keeps the levels apart — the eye reads the solid one
    /// as "here" and the pale one as "above".
    #[default]
    All,
    /// One storey, everything else hidden.
    Single(i8),
}

impl FloorView {
    /// Opacity for `level` in this view, 0 when it should not be drawn.
    ///
    /// Each storey up loses 45% of the one below it, so a two-level hall reads
    /// as solid over pale and a third level would still be visible rather than
    /// invisible.
    pub fn alpha(self, level: i8) -> f32 {
        match self {
            FloorView::All => 0.55_f32.powi(level.max(0) as i32),
            FloorView::Single(l) if l == level => 1.0,
            FloorView::Single(_) => 0.0,
        }
    }
}

/// Next view in the cycle: overview, then each storey, then back.
pub fn next_floor_view(current: FloorView, top: i8) -> FloorView {
    match current {
        FloorView::All => FloorView::Single(0),
        FloorView::Single(l) if l < top => FloorView::Single(l + 1),
        FloorView::Single(_) => FloorView::All,
    }
}

/// What the plan is currently showing.
#[derive(Resource, Default)]
pub struct ViewState {
    /// Storeys on screen. The Floor button and PageUp/PageDown cycle through
    /// the overview and each level in turn.
    pub floors: FloorView,
    /// Tint every tile by its functional zone instead of drawing its sprite.
    ///
    /// Answers "what is this part of the hall for" directly, which a grid of
    /// belt sprites does not — the zones are otherwise only a number in a
    /// status line.
    pub zones: bool,
}

#[derive(Component)]
pub struct AnimFrame {
    /// 0 = straight, 1 = turn, 2 = tee family.
    pub kind: usize,
    /// For tees: 0 = merge, 1 = split. Unused for straight/turn.
    pub tee_variant: usize,
    pub size: TileSize,
    pub t: f32,
}

pub fn spawn_floor(mut commands: Commands, map: Res<MapRes>) {
    spawn_or_replace_floor(&mut commands, &map, None);
}

fn spawn_or_replace_floor(
    commands: &mut Commands,
    map: &MapRes,
    existing: Option<Entity>,
) {
    if let Some(e) = existing {
        commands.entity(e).despawn();
    }
    let (w, h) = map.0.bounds.world_size();
    commands.spawn((
        FloorRoot,
        Sprite {
            color: Color::srgb(0.28, 0.30, 0.34),
            custom_size: Some(Vec2::new(w, h)),
            ..default()
        },
        Transform::from_xyz(w * 0.5, h * 0.5, -10.0),
        GlobalTransform::default(),
        Visibility::default(),
    ));
}

pub fn rebuild_map_visuals(
    mut commands: Commands,
    mut rebuild: ResMut<RebuildMap>,
    map: Res<MapRes>,
    assets: Res<GameAssets>,
    asset_server: Res<AssetServer>,
    lang: Res<Lang>,
    existing: Query<Entity, With<MapTileVisual>>,
    floor_q: Query<Entity, With<FloorRoot>>,
    mode: Res<AppMode>,
    view: Res<ViewState>,
) {
    if !rebuild.needed && !map.is_changed() && !lang.is_changed() && !view.is_changed() {
        return;
    }
    // Cyrillic captions (e.g. «Тройник») need the UI font; spawning Text2d before
    // the asset is ready left tees permanently blank until the next rebuild.
    if !asset_server.is_loaded(&assets.font) {
        rebuild.needed = true;
        return;
    }
    rebuild.needed = false;

    let view = &*view;
    let floor = floor_q.iter().next();
    spawn_or_replace_floor(&mut commands, &map, floor);

    for e in &existing {
        commands.entity(e).despawn();
    }

    let highlights: std::collections::HashSet<_> =
        rebuild.highlight_errors.iter().copied().collect();
    let lang = *lang;

    // One storey at a time, in the building's own coordinates.
    //
    // Two wrong answers were tried before this one. Drawing every storey in the
    // same place put the mezzanine's chutes on top of the ground floor's belts —
    // 275 cells of the demo map hold tiles on two floors — and read as conveyors
    // passing through each other. Offsetting the storeys sideways fixed the
    // overlap but pushed the mezzanine outside the building's own walls, which
    // reads as the chute zone having escaped the map. A floor plan shows one
    // floor; `view.floors` selects which, and the Floor button cycles them.
    for tile in map.0.tiles() {
        let alpha = view.floors.alpha(tile.pos.level);
        if alpha <= 0.0 {
            continue;
        }
        let (fw, fh) = tile.size.footprint();
        let (cx, cy) = tile.pos.world_center();
        let wx = cx + (fw as f32 - 1.0) * TILE_PX * 0.5;
        let wy = cy + (fh as f32 - 1.0) * TILE_PX * 0.5;
        let size = Vec2::new(fw as f32 * TILE_PX, fh as f32 * TILE_PX);
        let err = highlights.contains(&tile.node_id());

        // Zone view replaces the sprites outright rather than tinting them.
        // Belt art is detailed and reads as "a conveyor"; what the zone overlay
        // has to answer is "what is this part of the hall for", and flat blocks
        // of colour say that at a glance where a shaded sprite does not.
        if view.zones {
            let zone = crate::map::area::zone_of(tile.kind);
            let [r, g, b] = zone_colour(zone);
            commands.spawn((
                MapTileVisual,
                Sprite {
                    color: Color::srgba(r, g, b, alpha),
                    custom_size: Some(size * 0.96),
                    ..default()
                },
                Transform::from_xyz(wx, wy, 0.0),
            ));
            continue;
        }

        if let Some(sprite_kind) = conveyor_sprite_kind(tile.kind) {
            let rot = conveyor_rotation(tile.rot);
            let sprite_size = conveyor_draw_size(tile.size, sprite_kind);
            if let Some(handle) = conveyor_image(&assets, tile.size, sprite_kind, 0) {
                commands.spawn((
                    MapTileVisual,
                    Sprite {
                        image: handle.clone(),
                        custom_size: Some(sprite_size),
                        color: if err {
                            Color::srgba(1.0, 0.4, 0.4, alpha)
                        } else {
                            Color::srgba(1.0, 1.0, 1.0, alpha)
                        },
                        ..default()
                    },
                    Transform::from_xyz(wx, wy, 0.0)
                        .with_rotation(Quat::from_rotation_z(rot)),
                    AnimFrame {
                        kind: sprite_kind,
                        tee_variant: 0,
                        size: tile.size,
                        t: 0.0,
                    },
                ));
                continue;
            }
        }

        if let Some(variant) = tee_sprite_variant(tile.kind) {
            let rot = conveyor_rotation(tile.rot);
            let sprite_size = conveyor_draw_size(tile.size, KIND_TEE);
            if let Some(handle) = conveyor_tee_image(&assets, variant, 0) {
                commands.spawn((
                    MapTileVisual,
                    Sprite {
                        image: handle.clone(),
                        custom_size: Some(sprite_size),
                        color: if err {
                            Color::srgba(1.0, 0.4, 0.4, alpha)
                        } else {
                            Color::srgba(1.0, 1.0, 1.0, alpha)
                        },
                        ..default()
                    },
                    Transform::from_xyz(wx, wy, 0.0)
                        .with_rotation(Quat::from_rotation_z(rot)),
                    AnimFrame {
                        kind: KIND_TEE,
                        tee_variant: variant,
                        size: tile.size,
                        t: 0.0,
                    },
                ));
                continue;
            }
        }

        // Missing art → colored placeholder; machines get a caption (divert tees too).
        let mut color = placeholder_color(tile.kind);
        if err {
            color = Color::srgb(1.0, 0.2, 0.2);
        }
        color = color.with_alpha(alpha);
        let label = map_tile_caption(lang, tile);

        commands.spawn((
            MapTileVisual,
            Sprite {
                color,
                custom_size: Some(size * 0.92),
                ..default()
            },
            Transform::from_xyz(wx, wy, 0.0),
        ));
        // Label as a sibling (not a Sprite child): Bevy 0.17 Text2d under Sprite
        // often fails to show, which left tees unlabeled on the map.
        if let Some(caption) = label {
            let font_size = if matches!(
                tile.kind,
                TileKind::ConveyorTee | TileKind::ConveyorTeeMerge | TileKind::ConveyorTeeSplit
            ) {
                11.0
            } else {
                12.0
            };
            commands.spawn((
                MapTileVisual,
                Text2d::new(caption),
                crate::assets::ui_font(&assets, font_size),
                // Captions fade with their storey too, or the mezzanine's
                // labels would sit at full strength over a floor they do not
                // belong to.
                TextColor(Color::srgba(1.0, 1.0, 0.95, alpha)),
                TextLayout::new_with_justify(Justify::Center),
                Transform::from_xyz(wx, wy, 1.5),
            ));
        }
    }

    let _ = mode;
}

fn map_tile_caption(lang: Lang, tile: &crate::map::Tile) -> Option<String> {
    use TileKind::*;
    match tile.kind {
        // Belts with art stay sprite-only; divert tee (no sheet) keeps a short label.
        ConveyorStraight | ConveyorTurn | ConveyorTeeMerge | ConveyorTeeSplit | Floor | Wall => {
            None
        }
        ConveyorTee => Some(i18n::tile_label(lang, ConveyorTee).to_string()),
        Sink => Some(format!(
            "{}{}",
            i18n::tile_label(lang, Sink),
            tile.sink_dir
        )),
        DockOut => Some(format!(
            "{}{}",
            i18n::tile_label(lang, DockOut),
            tile.sink_dir
        )),
        other => Some(i18n::tile_label(lang, other).to_string()),
    }
}

pub fn animate_belts(
    time: Res<Time>,
    assets: Res<GameAssets>,
    mode: Res<AppMode>,
    mut q: Query<(&mut Sprite, &mut AnimFrame)>,
) {
    if *mode != AppMode::Run {
        return;
    }
    for (mut sprite, mut anim) in &mut q {
        anim.t += time.delta_secs();
        let frame = if anim.t % 0.4 < 0.2 { 0 } else { 1 };
        if anim.kind == KIND_TEE {
            if let Some(h) = conveyor_tee_image(&assets, anim.tee_variant, frame) {
                sprite.image = h.clone();
            }
        } else if let Some(h) = conveyor_image(&assets, anim.size, anim.kind, frame) {
            sprite.image = h.clone();
        }
    }
}

/// On-screen size for conveyor art (S straight 64×32, S turn/tee 32×32).
/// Zone colours, shared with the glTF export so the plan, the 3D model and the
/// legend all read the same.
fn zone_colour(zone: crate::map::area::Zone) -> [f32; 3] {
    use crate::map::area::Zone;
    match zone {
        Zone::Intake => [0.20, 0.60, 0.35],
        Zone::Induction => [0.35, 0.70, 0.85],
        Zone::Sorting => [0.90, 0.55, 0.20],
        Zone::Chutes => [0.85, 0.35, 0.30],
        Zone::Packing => [0.65, 0.45, 0.75],
        Zone::Palletizing => [0.45, 0.40, 0.80],
        Zone::ShipBuffer => [0.30, 0.50, 0.70],
        Zone::Dispatch => [0.25, 0.45, 0.65],
        Zone::Nonsort => [0.80, 0.75, 0.25],
        Zone::Transport => [0.55, 0.55, 0.58],
        Zone::Structure => [0.30, 0.30, 0.33],
    }
}

fn conveyor_draw_size(size: TileSize, sprite_kind: usize) -> Vec2 {
    match size {
        TileSize::S if sprite_kind == 0 => Vec2::new(TILE_PX, TILE_PX * 0.5),
        TileSize::S => Vec2::splat(TILE_PX * 0.5),
        TileSize::M => Vec2::splat(TILE_PX),
        TileSize::L => Vec2::splat(TILE_PX * 2.0),
    }
}

pub fn sync_items(
    mut commands: Commands,
    snap: Res<SnapCache>,
    mode: Res<AppMode>,
    mut existing: Query<(Entity, &ItemVisual, &mut Transform, &mut Sprite)>,
    mut was_run: Local<bool>,
    view: Res<ViewState>,
) {
    let running = *mode == AppMode::Run;
    if !running {
        if *was_run {
            for (e, _, _, _) in &existing {
                commands.entity(e).despawn();
            }
        }
        *was_run = false;
        return;
    }
    *was_run = true;

    let snap = &snap.0;
    let mut by_id: std::collections::HashMap<u64, Entity> = existing
        .iter()
        .map(|(e, v, _, _)| (v.id, e))
        .collect();

    let mut seen = std::collections::HashSet::new();
    for item in &snap.items {
        // Parcels fade with the storey they are on (`NodeId`'s third field), so
        // traffic upstairs reads as upstairs rather than appearing to run
        // through the floor below.
        let alpha = view.floors.alpha(item.node.2);
        if alpha <= 0.0 {
            continue;
        }
        seen.insert(item.id);
        let color = dir_color(item.direction);
        if let Some(&e) = by_id.get(&item.id) {
            if let Ok((_, _, mut tf, mut sprite)) = existing.get_mut(e) {
                tf.translation.x = item.x;
                tf.translation.y = item.y;
                tf.translation.z = 5.0;
                sprite.color = color.with_alpha(alpha);
            }
        } else {
            let e = commands
                .spawn((
                    ItemVisual { id: item.id },
                    Sprite {
                        color: color.with_alpha(alpha),
                        custom_size: Some(Vec2::splat(14.0)),
                        ..default()
                    },
                    Transform::from_xyz(item.x, item.y, 5.0),
                ))
                .id();
            by_id.insert(item.id, e);
        }
    }

    for (e, vis, _, _) in &existing {
        if !seen.contains(&vis.id) {
            commands.entity(e).despawn();
        }
    }
}

pub fn sync_jam_overlays(
    mut commands: Commands,
    snap: Res<SnapCache>,
    mode: Res<AppMode>,
    map: Res<MapRes>,
    existing: Query<Entity, With<JamOverlay>>,
    mut last: Local<Vec<NodeId>>,
) {
    if *mode != AppMode::Run {
        if !last.is_empty() {
            for e in &existing {
                commands.entity(e).despawn();
            }
            last.clear();
        }
        return;
    }
    let snap = &snap.0;
    let mut jammed: Vec<NodeId> = snap
        .nodes
        .iter()
        .filter(|n| n.jammed)
        .map(|n| n.id)
        .collect();
    jammed.sort_by_key(|n| (n.0, n.1));
    if jammed == *last && !existing.is_empty() {
        return;
    }
    *last = jammed.clone();

    for e in &existing {
        commands.entity(e).despawn();
    }
    for id in jammed {
        let Some(n) = snap.nodes.iter().find(|n| n.id == id) else {
            continue;
        };
        if let Some(tile) = map.0.get(n.id) {
            let (fw, fh) = tile.size.footprint();
            let (cx, cy) = tile.pos.world_center();
            let wx = cx + (fw as f32 - 1.0) * TILE_PX * 0.5;
            let wy = cy + (fh as f32 - 1.0) * TILE_PX * 0.5;
            let fill = n.fill.clamp(0.0, 1.0);
            commands.spawn((
                JamOverlay { _node: n.id },
                Sprite {
                    color: Color::srgba(1.0, 0.15, 0.1, 0.35 + 0.4 * fill),
                    custom_size: Some(Vec2::new(
                        fw as f32 * TILE_PX,
                        fh as f32 * TILE_PX,
                    )),
                    ..default()
                },
                Transform::from_xyz(wx, wy, 2.0),
            ));
        }
    }
}

fn dir_color(d: u16) -> Color {
    let h = (d as f32 * 0.17).fract();
    Color::hsl(h * 360.0, 0.75, 0.55)
}

#[derive(Component)]
pub struct TruckVisual {
    pub id: u64,
}

pub fn sync_trucks(
    mut commands: Commands,
    snap: Res<SnapCache>,
    mode: Res<AppMode>,
    assets: Res<GameAssets>,
    mut existing: Query<(Entity, &TruckVisual, &mut Transform, &mut Sprite)>,
    children_q: Query<&Children>,
    mut text_q: Query<&mut Text2d>,
) {
    if *mode != AppMode::Run {
        for (e, _, _, _) in &existing {
            commands.entity(e).despawn();
        }
        return;
    }

    let snap = &snap.0;
    let mut by_id: std::collections::HashMap<u64, Entity> = existing
        .iter()
        .map(|(e, v, _, _)| (v.id, e))
        .collect();
    let mut seen = std::collections::HashSet::new();

    for tr in &snap.trucks {
        seen.insert(tr.id);
        let color = match tr.kind {
            crate::sim::TruckKind::Inbound => Color::srgb(0.2, 0.85, 0.45),
            crate::sim::TruckKind::Outbound => Color::srgb(0.9, 0.4, 0.25),
        };
        let label = format!(
            "TRUCK\n{:?}\n{}/{}",
            tr.phase, tr.cargo, tr.capacity
        );

        if let Some(&e) = by_id.get(&tr.id) {
            if let Ok((_, _, mut tf, mut sprite)) = existing.get_mut(e) {
                tf.translation.x = tr.x;
                tf.translation.y = tr.y;
                tf.translation.z = 6.0;
                sprite.color = color;
                if let Ok(children) = children_q.get(e) {
                    for child in children.iter() {
                        if let Ok(mut text) = text_q.get_mut(child) {
                            *text = Text2d::new(label.clone());
                        }
                    }
                }
            }
        } else {
            let e = commands
                .spawn((
                    TruckVisual { id: tr.id },
                    Sprite {
                        color,
                        custom_size: Some(Vec2::new(96.0, 48.0)),
                        ..default()
                    },
                    Transform::from_xyz(tr.x, tr.y, 6.0),
                ))
                .with_children(|p| {
                    p.spawn((
                        Text2d::new(label),
                        crate::assets::ui_font(&assets, 10.0),
                        TextColor(Color::BLACK),
                        Transform::from_xyz(0.0, 0.0, 1.0),
                    ));
                })
                .id();
            by_id.insert(tr.id, e);
        }
    }

    for (e, vis, _, _) in &existing {
        if !seen.contains(&vis.id) {
            commands.entity(e).despawn();
        }
    }
}

/// Cargo fill bars on docks/sinks.
pub fn sync_cargo_bars(
    mut commands: Commands,
    snap: Res<SnapCache>,
    mode: Res<AppMode>,
    map: Res<MapRes>,
    existing: Query<Entity, With<CargoBar>>,
    mut last_key: Local<u64>,
) {
    if *mode != AppMode::Run {
        if *last_key != 0 {
            for e in &existing {
                commands.entity(e).despawn();
            }
            *last_key = 0;
        }
        return;
    }
    let snap = &snap.0;
    // Cheap fingerprint so we don't respawn bars every frame.
    let key = snap
        .nodes
        .iter()
        .filter(|n| n.cargo > 0)
        .fold(0u64, |acc, n| {
            acc
                ^ ((n.id.0 as u64) << 32)
                ^ ((n.id.1 as u64) << 16)
                ^ (n.cargo as u64)
        });
    if key == *last_key && !existing.is_empty() {
        return;
    }
    *last_key = key;

    for e in &existing {
        commands.entity(e).despawn();
    }
    for n in snap.nodes.iter().filter(|n| n.cargo > 0) {
        if let Some(tile) = map.0.get(n.id) {
            if !matches!(
                tile.kind,
                crate::map::TileKind::Sink
                    | crate::map::TileKind::DockOut
                    | crate::map::TileKind::DockIn
            ) {
                continue;
            }
            let (fw, fh) = tile.size.footprint();
            let (cx, cy) = tile.pos.world_center();
            let wx = cx + (fw as f32 - 1.0) * TILE_PX * 0.5;
            let wy = cy + (fh as f32 - 1.0) * TILE_PX * 0.5
                - fh as f32 * TILE_PX * 0.35;
            let fill = (n.cargo as f32 / n.capacity.max(1) as f32).clamp(0.05, 1.0);
            let bar_w = fw as f32 * TILE_PX * 0.8 * fill;
            commands.spawn((
                CargoBar,
                Sprite {
                    color: Color::srgb(0.15, 0.9, 0.4),
                    custom_size: Some(Vec2::new(bar_w, 8.0)),
                    ..default()
                },
                Transform::from_xyz(
                    wx - (fw as f32 * TILE_PX * 0.4) + bar_w * 0.5,
                    wy,
                    3.0,
                ),
            ));
        }
    }
}

#[derive(Component)]
pub struct CargoBar;

#[cfg(test)]
mod floor_view {
    use super::*;

    /// The overview must show every storey, upper ones fainter.
    #[test]
    fn upper_storeys_fade_but_stay_visible() {
        let all = FloorView::All;
        let ground = all.alpha(0);
        let mezz = all.alpha(1);
        let third = all.alpha(2);
        assert_eq!(ground, 1.0, "the ground floor is the reference, drawn solid");
        assert!(
            mezz < ground && mezz > 0.0,
            "mezzanine should be faded, not hidden: {mezz}"
        );
        assert!(
            third < mezz && third > 0.0,
            "each storey up fades further but stays visible: {third} vs {mezz}"
        );
    }

    /// A single-storey view hides the others outright.
    #[test]
    fn single_storey_hides_the_rest() {
        let only_mezz = FloorView::Single(1);
        assert_eq!(only_mezz.alpha(1), 1.0);
        assert_eq!(only_mezz.alpha(0), 0.0, "ground floor must be hidden");
        assert_eq!(only_mezz.alpha(2), 0.0);
    }

    /// The Floor control cycles overview → each storey → overview.
    ///
    /// Without the wrap the user reaches the top floor and has no way back to
    /// the overview except restarting.
    #[test]
    fn the_cycle_returns_to_the_overview() {
        let top = 1;
        let mut v = FloorView::All;
        v = next_floor_view(v, top);
        assert_eq!(v, FloorView::Single(0));
        v = next_floor_view(v, top);
        assert_eq!(v, FloorView::Single(1));
        v = next_floor_view(v, top);
        assert_eq!(v, FloorView::All, "the cycle must come back round");
    }
}
