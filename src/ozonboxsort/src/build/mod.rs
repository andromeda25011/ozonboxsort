//! Editor: brush, ghost preview, placement, camera.

use bevy::prelude::*;
use crate::assets::placeholder_color;
use crate::map::{CellPos, Map, Rot, Tile, TileKind, TileSize, TILE_PX, PALETTE};
use crate::sim::{SimCommand, SimParams, SimRes};
use crate::AppMode;

#[derive(Resource)]
pub struct EditorState {
    /// `None` = empty hand / select cursor (no ghost, LMB does not place).
    pub brush: Option<TileKind>,
    pub rot: Rot,
    pub size: TileSize,
    pub sink_dir: u16,
    pub status: String,
    pub cursor_cell: Option<CellPos>,
    /// True while pointer is over UI — skip world placement.
    pub pointer_on_ui: bool,
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            brush: None,
            rot: Rot(0),
            size: TileSize::M,
            sink_dir: 0,
            status: crate::ui::i18n::default_status(crate::ui::i18n::Lang::Ru),
            cursor_cell: None,
            pointer_on_ui: false,
        }
    }
}

#[derive(Resource)]
pub struct MapRes(pub Map);

#[derive(Resource)]
pub struct ParamsRes(pub SimParams);

#[derive(Component)]
pub struct GhostPreview;

pub fn editor_keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    mut editor: ResMut<EditorState>,
    mut mode: ResMut<AppMode>,
    // Only Ctrl+L mutates the map, and that is native-only: the browser has no
    // file to load from.
    #[cfg(not(target_arch = "wasm32"))] mut map: ResMut<MapRes>,
    #[cfg(target_arch = "wasm32")] map: ResMut<MapRes>,
    mut sim: ResMut<SimRes>,
    mut params: ResMut<ParamsRes>,
    mut rebuild: ResMut<crate::view::RebuildMap>,
    lang: Res<crate::ui::i18n::Lang>,
) {
    if keys.just_pressed(KeyCode::Escape) && *mode == AppMode::Build {
        editor.brush = None;
        editor.status = crate::ui::i18n::status_hand(*lang);
    }

    // Number keys map into palette entries
    for (i, &(kind, size, _)) in PALETTE.iter().enumerate() {
        let code = match i {
            0 => KeyCode::Digit1,
            1 => KeyCode::Digit2,
            2 => KeyCode::Digit3,
            3 => KeyCode::Digit4,
            4 => KeyCode::Digit5,
            5 => KeyCode::Digit6,
            6 => KeyCode::Digit7,
            7 => KeyCode::Digit8,
            8 => KeyCode::Digit9,
            9 => KeyCode::Digit0,
            _ => continue,
        };
        if keys.just_pressed(code) {
            editor.brush = Some(kind);
            editor.size = size;
            editor.status = crate::ui::i18n::status_brush(
                *lang,
                crate::ui::i18n::tile_label(*lang, kind),
                &format!("{size:?}"),
            );
        }
    }

    if keys.just_pressed(KeyCode::KeyR) && *mode == AppMode::Build {
        editor.rot = editor.rot.turn_cw();
        editor.status = crate::ui::i18n::status_rot(*lang, editor.rot.0);
    }
    if keys.just_pressed(KeyCode::BracketLeft) {
        editor.sink_dir = editor.sink_dir.saturating_sub(1);
    }
    if keys.just_pressed(KeyCode::BracketRight) {
        editor.sink_dir = editor.sink_dir.saturating_add(1);
    }

    if keys.just_pressed(KeyCode::KeyV) {
        let report = crate::map::validate_map(&map.0);
        if report.ok {
            editor.status = crate::ui::i18n::status_ok(*lang, report.warnings.len());
            rebuild.highlight_errors.clear();
        } else {
            editor.status = report
                .errors
                .iter()
                .map(|e| e.message.clone())
                .collect::<Vec<_>>()
                .join("; ");
            rebuild.highlight_errors = report.errors.iter().filter_map(|e| e.node).collect();
        }
        rebuild.needed = true;
    }

    if keys.just_pressed(KeyCode::Space) {
        match *mode {
            AppMode::Build => {
                let report = crate::map::validate_map(&map.0);
                if !report.ok {
                    editor.status = crate::ui::i18n::status_cannot_start(
                        *lang,
                        &report
                            .errors
                            .iter()
                            .map(|e| e.message.as_str())
                            .collect::<Vec<_>>()
                            .join("; "),
                    );
                    rebuild.highlight_errors =
                        report.errors.iter().filter_map(|e| e.node).collect();
                    rebuild.needed = true;
                    return;
                }
                rebuild.highlight_errors.clear();
                rebuild.needed = true;
                sim.0.apply(SimCommand::Start {
                    map: map.0.clone(),
                    params: params.0.clone(),
                });
                params.0.num_directions = sim.0.params.num_directions;
                *mode = AppMode::Run;
                editor.status = crate::ui::i18n::status_run(*lang).into();
            }
            AppMode::Run => {
                sim.0.apply(SimCommand::Stop);
                *mode = AppMode::Build;
                editor.status = crate::ui::i18n::status_build(*lang).into();
                rebuild.needed = true;
            }
        }
    }

    if keys.just_pressed(KeyCode::Tab) && *mode == AppMode::Run {
        let next = sim.0.speed.cycle();
        sim.0.apply(SimCommand::SetSpeed(next));
        editor.status = crate::ui::i18n::status_speed(*lang, next.label());
    }

    if keys.just_pressed(KeyCode::Space) && *mode == AppMode::Run {
        let next = sim.0.speed.toggle_pause();
        sim.0.apply(SimCommand::SetSpeed(next));
        editor.status = crate::ui::i18n::status_speed(*lang, next.label());
    }

    // Save/load touch the filesystem, which the browser build does not have:
    // `maps_dir()` is the build machine's path and means nothing there. Saying
    // so beats a confusing "load err: No such file".
    #[cfg(target_arch = "wasm32")]
    if keys.pressed(KeyCode::ControlLeft)
        && (keys.just_pressed(KeyCode::KeyS) || keys.just_pressed(KeyCode::KeyL))
    {
        editor.status = crate::ui::i18n::status_no_filesystem(*lang);
    }

    #[cfg(not(target_arch = "wasm32"))]
    if keys.just_pressed(KeyCode::KeyS) && keys.pressed(KeyCode::ControlLeft) {
        let path = maps_dir().join("autosave.ron");
        match map.0.to_document().save_ron(&path) {
            Ok(()) => editor.status = format!("saved {}", path.display()),
            Err(e) => editor.status = format!("save err: {e}"),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    if keys.just_pressed(KeyCode::KeyL) && keys.pressed(KeyCode::ControlLeft) {
        let path = maps_dir().join("demo.ron");
        match crate::map::MapDocument::load_ron(&path) {
            Ok(doc) => {
                map.0 = Map::from_document(doc);
                rebuild.needed = true;
                editor.status = "loaded demo.ron".into();
            }
            Err(e) => editor.status = format!("load err: {e}"),
        }
    }
}

pub fn track_ui_hover(
    mut editor: ResMut<EditorState>,
    windows: Query<&Window>,
) {
    // Block world placement when cursor is over the fixed UI chrome
    // (palette left / action bar top / metrics right) — plain Node
    // panels are not Buttons, so Interaction alone is not enough.
    let Ok(window) = windows.single() else {
        editor.pointer_on_ui = false;
        return;
    };
    let Some(pos) = window.cursor_position() else {
        editor.pointer_on_ui = false;
        return;
    };
    let w = window.width();
    let on_palette = pos.x < 160.0;
    let on_actions = pos.y < 44.0 && pos.x > 160.0 && pos.x < 720.0;
    let on_hud = pos.x > w - 380.0;
    editor.pointer_on_ui = on_palette || on_actions || on_hud;
}

pub fn editor_pointer(
    buttons: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    camera_q: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    mut map: ResMut<MapRes>,
    mut editor: ResMut<EditorState>,
    mode: Res<AppMode>,
    mut rebuild: ResMut<crate::view::RebuildMap>,
    mut sim: ResMut<SimRes>,
    lang: Res<crate::ui::i18n::Lang>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let Some(cursor) = window.cursor_position() else {
        editor.cursor_cell = None;
        return;
    };
    let Ok((camera, cam_tf)) = camera_q.single() else {
        return;
    };
    let Ok(world) = camera.viewport_to_world_2d(cam_tf, cursor) else {
        return;
    };

    if *mode == AppMode::Run {
        if buttons.just_pressed(MouseButton::Left) && !editor.pointer_on_ui {
            sim.0.select_item_at(world.x, world.y, TILE_PX * 0.6);
        }
        editor.cursor_cell = None;
        return;
    }

    let cell = CellPos::new(
        (world.x / TILE_PX).floor() as i32,
        (world.y / TILE_PX).floor() as i32,
    );
    if map.0.bounds.contains(cell) {
        editor.cursor_cell = Some(cell);
    } else {
        editor.cursor_cell = None;
        return;
    }

    if editor.pointer_on_ui {
        return;
    }

    if buttons.just_pressed(MouseButton::Left) {
        let Some(brush) = editor.brush else {
            return;
        };
        // Honour the size picked in the palette. Taking `max(default, picked)`
        // made the S entries unplaceable — a belt's default is M, so "Conv S"
        // silently became M — while `update_ghost` used the picked size directly,
        // so the ghost promised S and the map got M.
        //
        // Machines that are inherently multi-tile stay L regardless: their art
        // and port geometry assume a 2×2 footprint.
        let size = if matches!(
            brush,
            TileKind::Sorter | TileKind::DockIn | TileKind::DockOut | TileKind::ShipBuffer
        ) {
            TileSize::L
        } else {
            editor.size
        };
        let mut tile = Tile::new(cell, brush);
        tile.rot = editor.rot;
        tile.size = size;
        tile.sink_dir = editor.sink_dir;
        map.0.clear_cell(cell);
        match map.0.place(tile) {
            Ok(_) => {
                rebuild.needed = true;
                editor.status = crate::ui::i18n::status_placed(
                    *lang,
                    crate::ui::i18n::tile_label(*lang, brush),
                    cell.x,
                    cell.y,
                );
            }
            Err(e) => {
                editor.status = crate::ui::i18n::status_place_failed(*lang, &e.to_string());
            }
        }
    }
    if buttons.just_pressed(MouseButton::Right) {
        map.0.clear_cell(cell);
        rebuild.needed = true;
        editor.status = crate::ui::i18n::status_erased(*lang, cell.x, cell.y);
    }
}

pub fn update_ghost(
    mut commands: Commands,
    editor: Res<EditorState>,
    mode: Res<AppMode>,
    assets: Res<crate::assets::GameAssets>,
    lang: Res<crate::ui::i18n::Lang>,
    mut existing: Query<(Entity, &mut Transform, &mut Sprite, Option<&Children>), With<GhostPreview>>,
    mut text_q: Query<(&mut Text2d, &mut Transform), Without<GhostPreview>>,
) {
    let Some(brush) = editor.brush else {
        for (e, _, _, _) in &existing {
            commands.entity(e).despawn();
        }
        return;
    };
    if *mode != AppMode::Build || editor.cursor_cell.is_none() || editor.pointer_on_ui {
        for (e, _, _, _) in &existing {
            commands.entity(e).despawn();
        }
        return;
    }
    let cell = editor.cursor_cell.unwrap();

    let size = if matches!(
        brush,
        TileKind::Sorter | TileKind::DockIn | TileKind::DockOut | TileKind::ShipBuffer
    ) {
        TileSize::L
    } else {
        editor.size
    };
    let (fw, fh) = size.footprint();
    let (cx, cy) = cell.world_center();
    let wx = cx + (fw as f32 - 1.0) * TILE_PX * 0.5;
    let wy = cy + (fh as f32 - 1.0) * TILE_PX * 0.5;
    let dim = Vec2::new(fw as f32 * TILE_PX, fh as f32 * TILE_PX);
    let color = placeholder_color(brush).with_alpha(0.45);
    // Palette/map use short labels; ghost keeps the readable name + facing hint.
    let label = format!("{}>", crate::ui::i18n::palette_entry(*lang, brush, size));
    let rot = Quat::from_rotation_z(editor.rot.as_radians());
    let text_rot = rot.inverse();

    if let Some((e, mut tf, mut sprite, children)) = existing.iter_mut().next() {
        tf.translation.x = wx;
        tf.translation.y = wy;
        tf.rotation = rot;
        sprite.color = color;
        sprite.custom_size = Some(dim);
        if let Some(children) = children {
            for child in children.iter() {
                if let Ok((mut text, mut child_tf)) = text_q.get_mut(child) {
                    *text = Text2d::new(label.clone());
                    child_tf.rotation = text_rot;
                }
            }
        }
        let _ = e;
        return;
    }

    commands
        .spawn((
            GhostPreview,
            Sprite {
                color,
                custom_size: Some(dim),
                ..default()
            },
            Transform::from_xyz(wx, wy, 8.0).with_rotation(rot),
        ))
        .with_children(|p| {
            p.spawn((
                Text2d::new(label),
                crate::assets::ui_font(&assets, 14.0),
                TextColor(Color::WHITE),
                Transform::from_xyz(0.0, 0.0, 1.0).with_rotation(text_rot),
            ));
        });
}

/// Where maps are kept on disk. Native-only: the browser has no filesystem, and
/// the path is the build machine's anyway.
#[cfg(not(target_arch = "wasm32"))]
pub fn maps_dir() -> std::path::PathBuf {
    let mut p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.push("maps");
    p
}

pub fn camera_pan_zoom(
    keys: Res<ButtonInput<KeyCode>>,
    mut camera_q: Query<(&mut Transform, &mut Projection), With<Camera2d>>,
    time: Res<Time>,
    map: Res<MapRes>,
    windows: Query<&Window>,
    mut scroll: MessageReader<bevy::input::mouse::MouseWheel>,
    mut view: ResMut<crate::view::ViewState>,
) {
    // PageUp/PageDown walk the storeys. A plan shows one floor at a time, so
    // there has to be a way to reach the other one — and the mezzanine holds all
    // four hundred chutes, which is most of what there is to look at.
    let top = map.0.tiles().map(|t| t.pos.level).max().unwrap_or(0);
    if keys.just_pressed(KeyCode::PageUp) || keys.just_pressed(KeyCode::PageDown) {
        view.floors = crate::view::next_floor_view(view.floors, top);
    }

    let Ok((mut tf, mut projection)) = camera_q.single_mut() else {
        return;
    };

    let (map_w, map_h) = map.0.bounds.world_size();
    let (vw, vh) = windows
        .iter()
        .next()
        .map(|win| (win.width(), win.height()))
        .unwrap_or((1520.0, 920.0));
    // Zoom far enough out to hold the whole hall, with a little slack. The demo
    // map needs ~35; the old hard limit of 4 made it impossible to ever see the
    // layout end to end, so the gates simply looked absent.
    let fit = (map_w / vw.max(1.0)).max(map_h / vh.max(1.0)) * 1.06;
    let max_zoom = (fit * 1.5).max(4.0);

    // F (or Home) frames the whole floor — the fastest way back when zoomed
    // into a corner. PageUp/PageDown change which floor that is.
    if keys.just_pressed(KeyCode::KeyF) || keys.just_pressed(KeyCode::Home) {
        tf.translation.x = map_w * 0.5;
        tf.translation.y = map_h * 0.5;
        if let Projection::Orthographic(ortho) = projection.as_mut() {
            ortho.scale = fit;
        }
    }

    // Jump to a zone, readable. The hall is a 49x482 corridor: sorting occupies
    // rows 3..420 and the 24 outbound gates sit past it at 425..471, so framing
    // the whole map puts a cell at ~2 px and the gates cannot be made out at all.
    // F1/F2/F3 fly to intake, sorting and dispatch at a zoom where tiles read.
    let jump = if keys.just_pressed(KeyCode::F1) {
        Some(TileKind::DockIn)
    } else if keys.just_pressed(KeyCode::F2) {
        Some(TileKind::Sorter)
    } else if keys.just_pressed(KeyCode::F3) {
        Some(TileKind::DockOut)
    } else {
        None
    };
    if let Some(kind) = jump {
        let cells: Vec<_> = map.0.tiles().filter(|t| t.kind == kind).collect();
        if !cells.is_empty() {
            let (sx, sy) = cells.iter().fold((0.0f32, 0.0f32), |acc, t| {
                let (x, y) = t.pos.world_center();
                (acc.0 + x, acc.1 + y)
            });
            let n = cells.len() as f32;
            let span_y = {
                let ys: Vec<i32> = cells.iter().map(|t| t.pos.y).collect();
                (ys.iter().max().unwrap() - ys.iter().min().unwrap()).max(1) as f32
            };
            tf.translation.x = sx / n;
            tf.translation.y = sy / n;
            if let Projection::Orthographic(ortho) = projection.as_mut() {
                // Fit the zone's own vertical span, not the whole building.
                let want = (span_y * TILE_PX * 1.3) / vh.max(1.0);
                ortho.scale = want.clamp(0.5, max_zoom);
            }
        }
    }

    // Zoom must go through OrthographicProjection.scale — scaling the
    // camera Transform makes sprites vanish past a threshold.
    tf.scale = Vec3::ONE;
    let mut zoom = 1.0;
    if let Projection::Orthographic(ortho) = projection.as_mut() {
        for ev in scroll.read() {
            // Scroll up → zoom in (smaller scale).
            let factor = 1.0 - ev.y * 0.1;
            ortho.scale = (ortho.scale * factor).clamp(0.25, max_zoom);
        }
        zoom = ortho.scale;
    }

    let dt = time.delta_secs();
    let speed = 500.0 * dt * zoom;
    if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
        tf.translation.y += speed;
    }
    if keys.pressed(KeyCode::KeyS) && !keys.pressed(KeyCode::ControlLeft) {
        tf.translation.y -= speed;
    }
    if keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft) {
        tf.translation.x -= speed;
    }
    if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) {
        tf.translation.x += speed;
    }
}
