//! ozonboxsort — sorting-center constructor + headless DES simulator.

mod assets;
mod build;
/// Headless bench + argument parsing. Native only: the browser build is the GUI
/// and has neither argv nor a filesystem to write CSV/JSON reports to.
#[cfg(not(target_arch = "wasm32"))]
mod cli;
mod map;
mod sim;
mod ui;
mod view;

use bevy::prelude::*;
use build::{EditorState, MapRes, ParamsRes};
use map::demo_map;
use sim::{SimParams, SimRes, SnapCache};
use view::RebuildMap;

#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum AppMode {
    #[default]
    Build,
    Run,
}

fn main() {
    // WASM has no argv and no headless bench to run: the browser build is the GUI,
    // full stop. Going through `parse_args` there would work only by accident (an
    // empty argv happens to mean "gui"), so say it outright.
    #[cfg(target_arch = "wasm32")]
    {
        run_gui();
        return;
    }

    #[cfg(not(target_arch = "wasm32"))]
    run_native();
}

#[cfg(not(target_arch = "wasm32"))]
fn run_native() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let action = match cli::parse_args(&raw) {
        Ok(a) => a,
        Err(e) if e == "__help__" => {
            cli::print_help();
            return;
        }
        Err(e) => {
            eprintln!("error: {e}");
            eprintln!();
            cli::print_help();
            std::process::exit(2);
        }
    };

    match action {
        cli::CliAction::Help => cli::print_help(),
        cli::CliAction::Bench(args) => {
            if let Err(e) = cli::run_bench(args) {
                eprintln!("bench failed: {e}");
                std::process::exit(1);
            }
        }
        cli::CliAction::Gui => run_gui(),
    }
}

fn run_gui() {
    let asset_path = assets::assets_path();
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "ozonboxsort — sorting center".into(),
                        // Native: a fixed starting window. Browser: bind to the
                        // canvas the page already lays out, and track its size —
                        // otherwise Bevy appends a canvas of its own at the end of
                        // <body>, unstyled and stuck at the hardcoded resolution.
                        #[cfg(not(target_arch = "wasm32"))]
                        resolution: (1520, 920).into(),
                        #[cfg(target_arch = "wasm32")]
                        canvas: Some("#ozonboxsort-canvas".into()),
                        #[cfg(target_arch = "wasm32")]
                        fit_canvas_to_parent: true,
                        // Let the browser keep its own shortcuts (F5, Ctrl+W…)
                        // instead of swallowing them into the app.
                        #[cfg(target_arch = "wasm32")]
                        prevent_default_event_handling: false,
                        ..default()
                    }),
                    ..default()
                })
                .set(AssetPlugin {
                    file_path: asset_path,
                    ..default()
                }),
        )
        // In-window 3D preview of a picked parcel. Deliberately an overlay on its
        // own render layer, not a second OS window: under WASM the app is a single
        // canvas and a second window cannot exist.
        .add_plugins(libobj::PreviewOverlayPlugin)
        .insert_resource(ClearColor(ui::theme::BG_APP))
        .insert_resource(ui::PreviewRequest::default())
        // Registered with the other app resources, not inside the UI plugin:
        // `camera_pan_zoom` reads it and runs whether or not the HUD has been
        // built, so a resource created only by the UI panicked on the first
        // frame with "Resource does not exist".
        .insert_resource(view::ViewState::default())
        .insert_resource(AppMode::Build)
        .insert_resource(ui::Lang::Ru)
        .insert_resource(EditorState::default())
        .insert_resource(MapRes(demo_map()))
        .insert_resource(ParamsRes(SimParams::default()))
        .insert_resource(SimRes::default())
        .insert_resource(SnapCache::default())
        .insert_resource(RebuildMap {
            needed: true,
            highlight_errors: Vec::new(),
        })
        .insert_resource(assets::GameAssets::default())
        .insert_resource(ui::UiBuilt::default())
        .add_systems(
            Startup,
            (
                assets::load_assets,
                setup_camera,
                view::spawn_floor,
                save_demo_map_if_missing,
            ),
        )
        .add_systems(
            Update,
            (
                ui::setup_ui_when_font_ready,
                build::track_ui_hover,
                build::editor_keyboard,
                build::editor_pointer,
                build::update_ghost,
                build::camera_pan_zoom,
                ui::palette_clicks,
                ui::hand_clicks,
                ui::action_clicks,
                ui::speed_clicks,
                ui::style_buttons,
                ui::refresh_palette_selection,
                ui::refresh_speed_selection,
                ui::refresh_mode_chrome,
                ui::refresh_localized,
                ui::tweak_params,
            ),
        )
        // Must sit in PreviewSpawnSet: the plugin's systems fit the camera
        // viewport and tag render layers of what this one spawns, and they are
        // ordered strictly after this set.
        .add_systems(
            Update,
            (
                ui::apply_preview_request.after(ui::action_clicks),
                // Must follow `sim_tick`: that is what fills `face_turns`, and
                // reading before it would always see last frame's queue.
                ui::show_face_turns
                    .after(ui::apply_preview_request)
                    .after(sim_tick),
            )
                .in_set(libobj::PreviewSpawnSet),
        )
        .add_systems(
            Update,
            (
                sim_tick,
                (
                    ui::update_hud,
                    view::rebuild_map_visuals,
                    view::animate_belts,
                    view::sync_items,
                    view::sync_jam_overlays,
                    view::sync_trucks,
                    view::sync_cargo_bars,
                )
                    .after(sim_tick),
            ),
        )
        .run();
}

fn setup_camera(mut commands: Commands, map: Res<MapRes>, windows: Query<&Window>) {
    let (w, h) = map.0.bounds.world_size();

    // Frame the whole facility on the first frame. At scale 1 the demo map is
    // 49×482 cells ≈ 3136×30848 px against a ~1520×920 viewport — about 3% of
    // the layout, centred on the middle of the hall, so the docks at the top and
    // the 24 outbound gates at the bottom were both off-screen. Nothing was
    // missing from the map; it simply could not be seen.
    let (vw, vh) = windows
        .iter()
        .next()
        .map(|win| (win.width(), win.height()))
        .unwrap_or((1520.0, 920.0));
    // `scale` is world units per screen unit: > 1 zooms out.
    let scale = (w / vw.max(1.0)).max(h / vh.max(1.0)) * 1.06; // 6% margin

    commands.spawn((
        Camera2d,
        // Pin the HUD to this camera. Bevy routes UI to the camera carrying
        // `IsDefaultUiCamera`, or failing that to the one with the highest
        // `order` — and the 3D preview overlay spawns at `order: 1`. Without the
        // marker, arming the preview moved the entire HUD onto that camera and
        // into its small corner viewport, which is what made the controls
        // unusable the moment the button was pressed.
        bevy::ui::IsDefaultUiCamera,
        Projection::Orthographic(OrthographicProjection {
            scale,
            ..OrthographicProjection::default_2d()
        }),
        Transform::from_xyz(w * 0.5, h * 0.5, 0.0),
    ));
}

fn sim_tick(time: Res<Time>, mut sim: ResMut<SimRes>, mut snap: ResMut<SnapCache>, mode: Res<AppMode>) {
    if *mode == AppMode::Run {
        sim.0.tick(time.delta_secs());
    }
    snap.0 = sim.0.snapshot();
}

/// Writes `maps/demo.ron` if it is not there, so a fresh checkout has a map to
/// open. No-op under WASM, which has no filesystem to write to.
///
/// It used to rewrite the file on every launch despite the name, which left the
/// working tree dirty after simply running the GUI and made `git pull` refuse to
/// merge. The file is generated from `demo_map()` and kept in the repository so
/// the layout is readable without a build; `cargo test` regenerates it
/// deliberately (`write_demo_ron_file`), and that is the one place that should.
fn save_demo_map_if_missing(map: Res<MapRes>) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let dir = build::maps_dir();
        let path = dir.join("demo.ron");
        if path.exists() {
            return;
        }
        let _ = std::fs::create_dir_all(&dir);
        if let Err(e) = map.0.to_document().save_ron(&path) {
            eprintln!("demo map save: {e}");
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = map;
}
