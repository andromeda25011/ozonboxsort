//! HUD: clickable palette, metrics, charts, inspect.

pub mod i18n;
pub mod theme;

pub use i18n::Lang;

use bevy::prelude::*;
use crate::assets::{placeholder_color, ui_font, GameAssets};
use crate::build::{EditorState, ParamsRes};
use crate::map::{TileSize, PALETTE};
use crate::sim::{SimRes, SnapCache};
use crate::AppMode;
use i18n::{t, LocKey};
use theme::{self as th, BtnKind};

#[derive(Component)]
pub struct HudRoot;

#[derive(Component)]
pub struct HudMetrics;

#[derive(Component)]
pub struct HudStatus;

#[derive(Component)]
pub struct HudInspect;

#[derive(Component)]
pub struct HudCharts;

#[derive(Component)]
pub struct ModeBadge;

#[derive(Component)]
pub struct ModeBadgeLabel;

#[derive(Component)]
pub struct ClockLabel;

#[derive(Component)]
pub struct RunStopLabel;

#[derive(Component)]
pub struct PaletteButton {
    pub kind: crate::map::TileKind,
    pub size: TileSize,
}

#[derive(Component)]
pub struct HandButton;

#[derive(Component)]
pub struct ActionButton(pub ActionKind);

/// Sims-style sim-speed control (pause / 1× / 10× / 100× / max).
#[derive(Component, Clone, Copy)]
pub struct SpeedButton(pub crate::sim::Speed);

#[derive(Component)]
pub struct Localized(pub LocKey);

#[derive(Component)]
pub struct PaletteLabel {
    pub kind: crate::map::TileKind,
    pub size: TileSize,
}

#[derive(Component)]
pub struct StyledButton {
    pub kind: BtnKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    Validate,
    RunStop,
    Rotate,
    SinkDirUp,
    SinkDirDown,
    Lang,
    /// Toggle the in-window libobj 3D preview of the selected parcel.
    Preview,
    /// Step to the next storey, wrapping at the top.
    ///
    /// The keyboard has PageUp/PageDown, but a plan that silently shows one of
    /// two floors needs the control visible — otherwise the mezzanine, which
    /// holds all four hundred chutes, is simply missing as far as the user can
    /// tell.
    Floor,
    /// Report the service and welfare floor the layout needs (Q&A [09:33],
    /// [47:39]). On demand rather than always on: these areas are computed
    /// against the free space, not drawn as tiles, so showing them beside the
    /// per-tile breakdown would read as if the same floor were counted twice.
    Zones,
}

/// UI is built once the Cyrillic font asset is actually in memory.
#[derive(Resource, Default)]
pub struct UiBuilt(pub bool);

pub fn setup_ui_when_font_ready(
    mut commands: Commands,
    mut built: ResMut<UiBuilt>,
    assets: Res<GameAssets>,
    asset_server: Res<AssetServer>,
    lang: Res<Lang>,
) {
    if built.0 {
        return;
    }
    if !asset_server.is_loaded(&assets.font) {
        return;
    }
    setup_ui(&mut commands, &assets, *lang);
    built.0 = true;
}

fn section_title(parent: &mut ChildSpawnerCommands, assets: &GameAssets, lang: Lang, key: LocKey) {
    parent.spawn((
        Localized(key),
        Text::new(t(lang, key)),
        ui_font(assets, 11.0),
        TextColor(th::TEXT_TITLE),
    ));
}

fn setup_ui(commands: &mut Commands, assets: &GameAssets, lang: Lang) {
    // Left palette
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(10.0),
                left: Val::Px(10.0),
                // Leaves the bottom-left strip free for the 3D preview overlay,
                // which draws opaque and on top of everything: whatever it covers
                // stops being clickable. The palette scrolls, so losing height
                // costs nothing.
                //
                // As a share of the window, not a fixed 268 px, because the
                // overlay is itself sized in shares (0.21 of height plus a 0.05
                // margin). The fixed value held up to about 900 px tall and then
                // fell behind: at 1080 the overlay reached twelve pixels into the
                // palette, and those rows stopped responding to clicks.
                bottom: Val::Percent(28.0),
                width: Val::Px(168.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(8.0),
                padding: UiRect::all(Val::Px(12.0)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(th::BG_PANEL),
            BorderColor::all(th::BORDER),
            th::radius(8.0),
        ))
        .with_children(|p| {
            p.spawn((
                Localized(LocKey::PaletteTitle),
                Text::new(t(lang, LocKey::PaletteTitle)),
                ui_font(assets, 15.0),
                TextColor(th::TEXT_ACCENT),
            ));
            p.spawn((
                Node {
                    width: Val::Percent(100.0),
                    flex_grow: 1.0,
                    // A flex item's floor is its content unless told otherwise,
                    // so this box grew past the panel and the last brush hung
                    // outside it — visible, unclickable, and there however much
                    // room the window had. Zero lets it be smaller than what it
                    // holds, which is what makes the scrolling actually engage.
                    min_height: Val::Px(0.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(4.0),
                    overflow: Overflow::scroll_y(),
                    ..default()
                },
            ))
            .with_children(|scroll| {
                spawn_tool_btn(scroll, assets, lang, true, None, None);
                for &(kind, size, _) in PALETTE {
                    spawn_tool_btn(scroll, assets, lang, false, Some(kind), Some(size));
                }
            });
            p.spawn((
                Localized(LocKey::PaletteHint),
                Text::new(t(lang, LocKey::PaletteHint)),
                ui_font(assets, 10.0),
                TextColor(th::TEXT_DIM),
            ));
        });

    // Top toolbar
    commands
        .spawn((
            th::toolbar_node(),
            BackgroundColor(th::BG_PANEL),
            BorderColor::all(th::BORDER),
            th::radius(8.0),
        ))
        .with_children(|p| {
            p.spawn((
                ModeBadge,
                Node {
                    min_width: Val::Px(88.0),
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border: UiRect::all(Val::Px(1.0)),
                    margin: UiRect::right(Val::Px(6.0)),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(th::BG_PANEL_SOFT),
                BorderColor::all(th::BORDER_ACCENT),
                th::radius(6.0),
            ))
            .with_children(|b| {
                b.spawn((
                    ModeBadgeLabel,
                    Text::new(i18n::mode_label(lang, true)),
                    ui_font(assets, 13.0),
                    TextColor(th::MODE_BUILD),
                ));
            });

            p.spawn((
                Node {
                    min_width: Val::Px(148.0),
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border: UiRect::all(Val::Px(1.0)),
                    margin: UiRect::right(Val::Px(6.0)),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(th::BG_PANEL_SOFT),
                BorderColor::all(th::BORDER),
                th::radius(6.0),
            ))
            .with_children(|b| {
                b.spawn((
                    ClockLabel,
                    Text::new(crate::sim::SimCalendar::from_seconds(0.0).format_long(true)),
                    ui_font(assets, 13.0),
                    TextColor(th::TEXT_TITLE),
                ));
            });

            for (kind, key, btn_kind) in [
                (ActionKind::Validate, LocKey::ActionValidate, BtnKind::Normal),
                (ActionKind::RunStop, LocKey::ActionStart, BtnKind::Primary),
                (ActionKind::Preview, LocKey::ActionPreview, BtnKind::Normal),
                (ActionKind::Zones, LocKey::ActionZones, BtnKind::Normal),
                (ActionKind::Floor, LocKey::ActionFloor, BtnKind::Normal),
            ] {
                let label = t(lang, key).to_string();
                let mut entity = p.spawn((
                    Button,
                    ActionButton(kind),
                    StyledButton { kind: btn_kind },
                    th::btn_node(12.0, 6.0),
                    BackgroundColor(btn_kind.idle()),
                    BorderColor::all(th::BORDER),
                    th::radius(6.0),
                ));
                entity.with_children(|b| {
                    if kind == ActionKind::RunStop {
                        b.spawn((
                            RunStopLabel,
                            Localized(key),
                            Text::new(label),
                            ui_font(assets, 13.0),
                            TextColor(th::TEXT),
                        ));
                    } else {
                        b.spawn((
                            Localized(key),
                            Text::new(label),
                            ui_font(assets, 13.0),
                            TextColor(th::TEXT),
                        ));
                    }
                });
            }

            // Sims-style speed cluster: ||  >  >>  >>>  >>>>
            p.spawn((
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(2.0),
                    padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    margin: UiRect::horizontal(Val::Px(4.0)),
                    // Like the buttons: shrink to nothing and the speed controls
                    // are on screen but unclickable.
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(th::BG_PANEL_SOFT),
                BorderColor::all(th::BORDER),
                th::radius(6.0),
            ))
            .with_children(|cluster| {
                for speed in crate::sim::Speed::ALL {
                    cluster
                        .spawn((
                            Button,
                            SpeedButton(speed),
                            StyledButton {
                                kind: BtnKind::Normal,
                            },
                            Node {
                                min_width: Val::Px(36.0),
                                padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                                border: UiRect::all(Val::Px(1.0)),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                min_height: Val::Px(28.0),
                                ..default()
                            },
                            BackgroundColor(th::BG_BTN),
                            BorderColor::all(th::BORDER),
                            th::radius(4.0),
                        ))
                        .with_children(|b| {
                            b.spawn((
                                Text::new(speed.button_label()),
                                ui_font(assets, 13.0),
                                TextColor(th::TEXT),
                            ));
                        });
                }
            });

            for (kind, key, btn_kind) in [
                (ActionKind::Rotate, LocKey::ActionRotate, BtnKind::Normal),
                (ActionKind::SinkDirDown, LocKey::ActionDirDown, BtnKind::Normal),
                (ActionKind::SinkDirUp, LocKey::ActionDirUp, BtnKind::Normal),
                (ActionKind::Lang, LocKey::ActionLang, BtnKind::Normal),
            ] {
                let label = match key {
                    LocKey::ActionLang => lang.button_label(),
                    other => t(lang, other).to_string(),
                };
                p.spawn((
                    Button,
                    ActionButton(kind),
                    StyledButton { kind: btn_kind },
                    th::btn_node(12.0, 6.0),
                    BackgroundColor(btn_kind.idle()),
                    BorderColor::all(th::BORDER),
                    th::radius(6.0),
                ))
                .with_children(|b| {
                    b.spawn((
                        Localized(key),
                        Text::new(label),
                        ui_font(assets, 13.0),
                        TextColor(th::TEXT),
                    ));
                });
            }
        });

    // Right HUD
    commands
        .spawn((
            HudRoot,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(10.0),
                right: Val::Px(10.0),
                bottom: Val::Px(42.0),
                // Fixed width keeps the metrics readable, but it must not eat a
                // narrow window: capped at a third of it, below which the panel
                // would leave the toolbar and canvas no room at all.
                width: Val::Px(372.0),
                max_width: Val::Percent(33.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(8.0),
                padding: UiRect::all(Val::Px(12.0)),
                border: UiRect::all(Val::Px(1.0)),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            BackgroundColor(th::BG_PANEL),
            BorderColor::all(th::BORDER),
            th::radius(8.0),
        ))
        .with_children(|p| {
            p.spawn((
                Localized(LocKey::HudTitle),
                Text::new(t(lang, LocKey::HudTitle)),
                ui_font(assets, 17.0),
                TextColor(th::TEXT_ACCENT),
            ));

            spawn_card(p, assets, lang, LocKey::SectionStatus, |c, assets, _lang| {
                c.spawn((
                    HudStatus,
                    Text::new("..."),
                    ui_font(assets, 12.0),
                    TextColor(th::TEXT),
                ));
            });
            spawn_card(p, assets, lang, LocKey::SectionFlow, |c, assets, _lang| {
                c.spawn((
                    HudMetrics,
                    Text::new("metrics"),
                    ui_font(assets, 12.0),
                    TextColor(th::TEXT_OK),
                ));
            });
            spawn_card(p, assets, lang, LocKey::SectionCharts, |c, assets, _lang| {
                c.spawn((
                    HudCharts,
                    Text::new("charts"),
                    ui_font(assets, 11.0),
                    TextColor(th::TEXT_INFO),
                ));
            });
            spawn_card(p, assets, lang, LocKey::SectionInspect, |c, assets, lang| {
                c.spawn((
                    HudInspect,
                    Text::new(i18n::inspect_placeholder(lang)),
                    ui_font(assets, 11.0),
                    TextColor(th::TEXT),
                ));
            });
        });

    // Footer
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(10.0),
                right: Val::Px(10.0),
                bottom: Val::Px(8.0),
                height: Val::Px(28.0),
                padding: UiRect::axes(Val::Px(12.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                justify_content: JustifyContent::FlexStart,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(th::BG_PANEL),
            BorderColor::all(th::BORDER),
            th::radius(6.0),
        ))
        .with_children(|p| {
            p.spawn((
                Localized(LocKey::FooterHint),
                Text::new(t(lang, LocKey::FooterHint)),
                ui_font(assets, 11.0),
                TextColor(th::TEXT_DIM),
            ));
        });
}

fn spawn_card(
    parent: &mut ChildSpawnerCommands,
    assets: &GameAssets,
    lang: Lang,
    title: LocKey,
    body: impl FnOnce(&mut ChildSpawnerCommands, &GameAssets, Lang),
) {
    parent
        .spawn((
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                padding: UiRect::all(Val::Px(10.0)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(th::BG_PANEL_SOFT),
            BorderColor::all(th::BORDER),
            th::radius(6.0),
        ))
        .with_children(|c| {
            section_title(c, assets, lang, title);
            body(c, assets, lang);
        });
}

fn spawn_tool_btn(
    parent: &mut ChildSpawnerCommands,
    assets: &GameAssets,
    lang: Lang,
    is_hand: bool,
    kind: Option<crate::map::TileKind>,
    size: Option<TileSize>,
) {
    let (bg, label) = if is_hand {
        (th::BG_BTN, t(lang, LocKey::Hand).to_string())
    } else {
        let k = kind.unwrap();
        let s = size.unwrap();
        (placeholder_color(k).with_alpha(0.88), i18n::palette_entry(lang, k, s))
    };
    let mut e = parent.spawn((
        Button,
        Node {
            width: Val::Percent(100.0),
            min_height: Val::Px(30.0),
            padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
            border: UiRect::all(Val::Px(1.0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            // Twenty-odd brushes in a column: without this they compress
            // together until the labels are unreadable rather than scrolling.
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(bg),
        BorderColor::all(th::BORDER),
        th::radius(5.0),
        StyledButton {
            kind: BtnKind::Palette,
        },
    ));
    if is_hand {
        e.insert(HandButton);
    } else {
        e.insert(PaletteButton {
            kind: kind.unwrap(),
            size: size.unwrap(),
        });
    }
    e.with_children(|b| {
        if is_hand {
            b.spawn((
                Localized(LocKey::Hand),
                Text::new(label),
                ui_font(assets, 12.0),
                TextColor(th::TEXT),
            ));
        } else {
            b.spawn((
                PaletteLabel {
                    kind: kind.unwrap(),
                    size: size.unwrap(),
                },
                Text::new(label),
                ui_font(assets, 12.0),
                TextColor(th::TEXT),
            ));
        }
    });
}

pub fn refresh_localized(
    lang: Res<Lang>,
    mode: Res<AppMode>,
    mut q: Query<(&Localized, &mut Text), Without<RunStopLabel>>,
    mut run_stop: Query<(&mut Localized, &mut Text), With<RunStopLabel>>,
    mut palette: Query<(&PaletteLabel, &mut Text), (Without<Localized>, Without<RunStopLabel>)>,
) {
    if !lang.is_changed() && !lang.is_added() && !mode.is_changed() {
        return;
    }
    let lang = *lang;
    for (key, mut text) in &mut q {
        *text = Text::new(match key.0 {
            LocKey::ActionLang => lang.button_label(),
            other => t(lang, other).to_string(),
        });
    }
    for (mut key, mut text) in &mut run_stop {
        let loc = if *mode == AppMode::Build {
            LocKey::ActionStart
        } else {
            LocKey::ActionStop
        };
        key.0 = loc;
        *text = Text::new(t(lang, loc));
    }
    for (pl, mut text) in &mut palette {
        *text = Text::new(i18n::palette_entry(lang, pl.kind, pl.size));
    }
}

pub fn style_buttons(
    mode: Res<AppMode>,
    mut q: Query<
        (
            &Interaction,
            &StyledButton,
            &mut BackgroundColor,
            &mut BorderColor,
            Option<&ActionButton>,
        ),
        (
            Changed<Interaction>,
            Without<HandButton>,
            Without<PaletteButton>,
            Without<SpeedButton>,
        ),
    >,
) {
    for (inter, style, mut bg, mut border, action) in &mut q {
        let kind = if matches!(action.map(|a| a.0), Some(ActionKind::RunStop)) {
            if *mode == AppMode::Build {
                BtnKind::Primary
            } else {
                BtnKind::Danger
            }
        } else {
            style.kind
        };
        match *inter {
            Interaction::Pressed => {
                *bg = BackgroundColor(kind.press());
                *border = BorderColor::all(th::BORDER_ACCENT);
            }
            Interaction::Hovered => {
                *bg = BackgroundColor(kind.hover());
                *border = BorderColor::all(th::BORDER_ACCENT);
            }
            Interaction::None => {
                *bg = BackgroundColor(kind.idle());
                *border = BorderColor::all(th::BORDER);
            }
        }
    }
}

fn tool_colors(selected: bool, inter: Interaction, base: Color) -> (Color, Color) {
    let bg = match (inter, selected) {
        (Interaction::Pressed, _) => th::BG_BTN_PRESS,
        (Interaction::Hovered, true) => th::BG_BTN_PRIMARY_HOVER,
        (Interaction::Hovered, false) => th::BG_BTN_HOVER,
        (Interaction::None, true) => th::BG_SELECTED,
        (Interaction::None, false) => base,
    };
    let border = if selected || inter != Interaction::None {
        th::TEXT_ACCENT
    } else {
        th::BORDER
    };
    (bg, border)
}

pub fn refresh_palette_selection(
    editor: Res<EditorState>,
    mut hand: Query<
        (&Interaction, &mut BackgroundColor, &mut BorderColor),
        (With<HandButton>, Without<PaletteButton>),
    >,
    mut palette: Query<
        (&Interaction, &PaletteButton, &mut BackgroundColor, &mut BorderColor),
        Without<HandButton>,
    >,
) {
    let selected = editor.brush;
    if let Ok((inter, mut bg, mut border)) = hand.single_mut() {
        let on = selected.is_none();
        let (c, b) = tool_colors(on, *inter, th::BG_BTN);
        *bg = BackgroundColor(c);
        *border = BorderColor::all(b);
    }
    for (inter, btn, mut bg, mut border) in &mut palette {
        let on = selected == Some(btn.kind) && editor.size == btn.size;
        let base = placeholder_color(btn.kind).with_alpha(0.88);
        let (c, b) = tool_colors(on, *inter, base);
        *bg = BackgroundColor(c);
        *border = BorderColor::all(b);
    }
}

pub fn refresh_speed_selection(
    mode: Res<AppMode>,
    sim: Res<crate::sim::SimRes>,
    mut q: Query<(&Interaction, &SpeedButton, &mut BackgroundColor, &mut BorderColor)>,
) {
    let current = if *mode == AppMode::Run {
        sim.0.speed
    } else {
        // In build mode nothing is "playing" — show pause as the resting state.
        crate::sim::Speed::Paused
    };
    for (inter, btn, mut bg, mut border) in &mut q {
        let on = btn.0 == current;
        let (c, b) = tool_colors(on, *inter, th::BG_BTN);
        *bg = BackgroundColor(c);
        *border = BorderColor::all(b);
    }
}

pub fn speed_clicks(
    mode: Res<AppMode>,
    lang: Res<Lang>,
    mut editor: ResMut<EditorState>,
    mut sim: ResMut<crate::sim::SimRes>,
    interaction: Query<(&Interaction, &SpeedButton), Changed<Interaction>>,
) {
    for (inter, btn) in &interaction {
        if *inter != Interaction::Pressed {
            continue;
        }
        if *mode != AppMode::Run {
            editor.status = match *lang {
                Lang::Ru => "Сначала Старт — потом скорость".into(),
                Lang::En => "Press Start before changing speed".into(),
            };
            continue;
        }
        sim.0
            .apply(crate::sim::SimCommand::SetSpeed(btn.0));
        editor.status = i18n::status_speed(*lang, btn.0.label());
    }
}

pub fn refresh_mode_chrome(
    mode: Res<AppMode>,
    lang: Res<Lang>,
    mut badge: Query<(&mut Text, &mut TextColor), With<ModeBadgeLabel>>,
    mut run_btn: Query<(&mut StyledButton, &mut BackgroundColor), With<ActionButton>>,
    actions: Query<(Entity, &ActionButton)>,
) {
    if !mode.is_changed() && !mode.is_added() && !lang.is_changed() {
        return;
    }
    let build = *mode == AppMode::Build;
    if let Ok((mut t, mut color)) = badge.single_mut() {
        *t = Text::new(i18n::mode_label(*lang, build));
        *color = TextColor(if build { th::MODE_BUILD } else { th::MODE_RUN });
    }
    for (e, action) in &actions {
        if action.0 != ActionKind::RunStop {
            continue;
        }
        if let Ok((mut style, mut bg)) = run_btn.get_mut(e) {
            style.kind = if build {
                BtnKind::Primary
            } else {
                BtnKind::Danger
            };
            *bg = BackgroundColor(style.kind.idle());
        }
    }
}

pub fn hand_clicks(
    mut editor: ResMut<EditorState>,
    lang: Res<Lang>,
    interaction: Query<&Interaction, (Changed<Interaction>, With<HandButton>)>,
) {
    for inter in &interaction {
        if *inter == Interaction::Pressed {
            editor.brush = None;
            editor.status = i18n::status_hand(*lang);
        }
    }
}

pub fn palette_clicks(
    mut editor: ResMut<EditorState>,
    lang: Res<Lang>,
    interaction: Query<(&Interaction, &PaletteButton), Changed<Interaction>>,
) {
    for (inter, btn) in &interaction {
        if *inter == Interaction::Pressed {
            editor.brush = Some(btn.kind);
            editor.size = btn.size;
            editor.status = i18n::status_brush(
                *lang,
                i18n::tile_label(*lang, btn.kind),
                &format!("{:?}", btn.size),
            );
        }
    }
}

pub fn action_clicks(
    mut editor: ResMut<EditorState>,
    mut mode: ResMut<AppMode>,
    map: ResMut<crate::build::MapRes>,
    mut sim: ResMut<crate::sim::SimRes>,
    mut params: ResMut<ParamsRes>,
    mut rebuild: ResMut<crate::view::RebuildMap>,
    mut lang: ResMut<Lang>,
    mut preview: ResMut<PreviewRequest>,
    mut view: ResMut<crate::view::ViewState>,
    interaction: Query<(&Interaction, &ActionButton), Changed<Interaction>>,
) {
    for (inter, btn) in &interaction {
        if *inter != Interaction::Pressed {
            continue;
        }
        match btn.0 {
            ActionKind::Lang => {
                let next = lang.toggle();
                *lang = next;
                editor.status = i18n::default_status(next);
                rebuild.needed = true;
            }
            ActionKind::Rotate => {
                editor.rot = editor.rot.turn_cw();
                editor.status = i18n::status_rot(*lang, editor.rot.0);
            }
            ActionKind::SinkDirUp => {
                editor.sink_dir = editor.sink_dir.saturating_add(1);
            }
            ActionKind::SinkDirDown => {
                editor.sink_dir = editor.sink_dir.saturating_sub(1);
            }
            ActionKind::Validate => {
                let report = crate::map::validate_map(&map.0);
                if report.ok {
                    editor.status = i18n::status_ok(*lang, report.warnings.len());
                    rebuild.highlight_errors.clear();
                } else {
                    editor.status = report
                        .errors
                        .iter()
                        .map(|e| e.message.clone())
                        .collect::<Vec<_>>()
                        .join("; ");
                    rebuild.highlight_errors =
                        report.errors.iter().filter_map(|e| e.node).collect();
                }
                rebuild.needed = true;
            }
            ActionKind::RunStop => {
                match *mode {
                    AppMode::Build => {
                        let report = crate::map::validate_map(&map.0);
                        if !report.ok {
                            editor.status = i18n::status_cannot_start(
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
                            continue;
                        }
                        rebuild.highlight_errors.clear();
                        rebuild.needed = true;
                        sim.0.apply(crate::sim::SimCommand::Start {
                            map: map.0.clone(),
                            params: params.0.clone(),
                        });
                        params.0.num_directions = sim.0.params.num_directions;
                        *mode = AppMode::Run;
                        editor.status = i18n::status_run(*lang).into();
                    }
                    AppMode::Run => {
                        sim.0.apply(crate::sim::SimCommand::Stop);
                        *mode = AppMode::Build;
                        editor.status = i18n::status_build(*lang).into();
                        rebuild.needed = true;
                    }
                }
            }
            // Spawning the preview needs Commands plus the mesh/material asset
            // stores, so it lives in `apply_preview_request`; here we only raise
            // the request flag.
            ActionKind::Preview => preview.toggle_requested = true,
            ActionKind::Floor => {
                let top = map.0.tiles().map(|t| t.pos.level).max().unwrap_or(0);
                view.floors = crate::view::next_floor_view(view.floors, top);
                editor.status = i18n::status_floor(*lang, view.floors);
                rebuild.needed = true;
            }
            ActionKind::Zones => {
                use crate::map::area::{free_floor_m2, service_areas};
                view.zones = !view.zones;
                let free_m2 = free_floor_m2(&map.0);
                let machines = map.0.tiles().filter(|t| t.kind.is_machine()).count();
                let areas = service_areas(
                    machines,
                    params.0.n_manual_workers + 20,
                    params.0.cap_tare_store,
                    params.0.cap_scrap_store,
                );
                let total: f32 = areas.iter().map(|(_, m2)| *m2).sum();
                // The overlay answers "what is this part of the hall"; the line
                // answers "and how much floor do the service areas need", which
                // the map cannot show because they are not tiles.
                editor.status = if view.zones {
                    i18n::status_zones(*lang, total, free_m2, &areas)
                } else {
                    i18n::status_zones_off(*lang)
                };
                rebuild.needed = true;
            }
        }
    }
}

/// State of the 3D preview mode, driven by the "3D товар" toggle.
///
/// This is a *mode*, not a one-shot viewer: while it is on, every parcel the
/// simulation sends round the §2.6 recirculation loop is put on the podium at
/// the moment it gets turned onto a fresh face, and the run is paused so the
/// turn can actually be looked at. That is the whole point — a rescan is over
/// in a fraction of a simulated second and would otherwise never be visible.
#[derive(Resource, Default)]
pub struct PreviewRequest {
    /// Raised by the button, consumed by [`apply_preview_request`].
    pub toggle_requested: bool,
    /// Whether the mode is armed.
    pub enabled: bool,
    /// Parcel currently on the podium, if any.
    pub shown_item: Option<u64>,
    /// Face turns of `shown_item` already replayed onto the podium body.
    pub shown_retries: u8,
    /// Shape on the podium, kept so the corner view can be rebuilt after an
    /// animation without going back to the sim for a parcel that may by then
    /// have been sorted and dropped.
    pub shown_shape: crate::sim::ShapeKind,
    /// Seconds left of the turn currently being animated, if one is playing.
    ///
    /// The turn is what the mode exists to show, so it is played out over real
    /// time instead of being applied instantly: §2.6 rescans resolve in a
    /// fraction of a simulated second, and a parcel that snaps to its new face
    /// between two frames shows nothing at all.
    pub anim_left: Option<f32>,
    /// Speed the run was going at when the animation started.
    ///
    /// Pausing is only half the job — the clock has to go back to what the user
    /// had set, otherwise every turn silently leaves the run stopped and the
    /// mode looks like it broke the simulation.
    pub resume_speed: Option<crate::sim::Speed>,
}

/// Turns the preview mode on and off.
///
/// The overlay renders inside the existing window on its own render layer
/// (`libobj::PREVIEW_LAYER`) rather than opening an OS window: a second window
/// has no meaning under WASM, where the whole app is one canvas.
pub fn apply_preview_request(
    mut commands: Commands,
    mut request: ResMut<PreviewRequest>,
    mut editor: ResMut<EditorState>,
    lang: Res<Lang>,
    mut sim: ResMut<crate::sim::SimRes>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    open: Query<Entity, With<libobj::PreviewOverlay>>,
) {
    if !request.toggle_requested {
        return;
    }
    request.toggle_requested = false;
    request.enabled = !request.enabled;
    sim.0.show_face_turns = request.enabled;

    if !request.enabled {
        libobj::despawn_preview_overlay(&mut commands, &open);
        sim.0.face_turns.clear();
        request.shown_item = None;
        request.shown_retries = 0;
        // Switching the mode off mid-animation must not leave the run stopped:
        // the pause belongs to the preview, so it goes out with it.
        request.anim_left = None;
        if let Some(speed) = request.resume_speed.take() {
            sim.0.apply(crate::sim::SimCommand::SetSpeed(speed));
        }
        editor.status = i18n::status_preview_off(*lang);
        return;
    }

    // Arming the mode shows something straight away rather than waiting for the
    // first rescan, which may be a while: prefer a parcel the user has clicked,
    // else any live one, else a plain box as a stand-in.
    let subject = sim
        .0
        .selected_log()
        .map(|(id, attrs, _)| (Some(id), attrs.shape, attrs.retry_count))
        .or_else(|| {
            sim.0
                .any_live_parcel()
                .map(|(id, shape, retries)| (Some(id), shape, retries))
        })
        .unwrap_or((None, crate::sim::ShapeKind::Korobka, 0));

    let (id, shape, retries) = subject;
    libobj::despawn_preview_overlay(&mut commands, &open);
    spawn_parcel_preview(shape, retries, &mut commands, &mut meshes, &mut materials);
    request.shown_item = id;
    request.shown_retries = retries;
    request.shown_shape = shape;
    editor.status = i18n::status_preview_on(*lang);
}

/// Puts the parcel on the podium, turned onto the face §2.6 recirculation has
/// brought up.
///
/// `retries` is the parcel's recirculation count: each pass turns it by
/// [`libobj::FACE_TURN_ANGLE`] to present the scanner a new face, so replaying
/// that rotation is what makes the preview show the parcel as the simulation
/// currently holds it rather than in its pristine pose.
fn spawn_parcel_preview(
    shape: crate::sim::ShapeKind,
    retries: u8,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    spawn_parcel_preview_at(
        shape,
        retries,
        libobj::PreviewCorner::BottomLeft,
        Vec2::new(0.16, 0.21),
        // Clears the footer hint strip along the bottom edge.
        0.05,
        None,
        commands,
        meshes,
        materials,
    );
}

/// As [`spawn_parcel_preview`], but the caller chooses where and how large.
///
/// The idle podium sits in the bottom-left corner and stays small: the preview
/// camera draws opaque and on top (`order: 1`), so whatever it covers stops
/// being clickable, and the left strip below the palette is the only area no
/// panel claims. A turn being animated is the exception — it goes to the middle
/// of the frame, because that is the thing the user switched the mode on to
/// watch, and it is gone again as soon as the animation ends.
#[allow(clippy::too_many_arguments)]
fn spawn_parcel_preview_at(
    shape: crate::sim::ShapeKind,
    retries: u8,
    corner: libobj::PreviewCorner,
    size: Vec2,
    margin: f32,
    face_turn_secs: Option<f32>,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let mut tovar = libobj::create_tovar(shape.to_tovar_shape(), &[]);
    for _ in 0..retries {
        // Same call the sim makes at the scanner on a recirculation pass.
        tovar.manipulate(libobj::ManipulateConditions::for_face_turn(Vec3::Y, 2.0));
    }
    libobj::spawn_preview_overlay(
        tovar.as_ref(),
        size,
        commands,
        meshes,
        materials,
        &libobj::PreviewOptions {
            corner,
            margin,
            face_turn_secs,
            ..default()
        },
    );
}

/// How long a face turn is played out for, in seconds of wall time.
///
/// Long enough to read as a turn rather than a jump, short enough that a busy
/// run is not held up: at high speed several parcels can be turning at once and
/// each one stops the clock.
const FACE_TURN_ANIM_SECS: f32 = 1.2;

/// While the mode is on: show each §2.6 face turn as it happens and pause.
///
/// The sim queues turns in `face_turns`; this drains the queue, rebuilds the
/// podium for the newest one and stops the clock. Pausing is the point — a
/// rescan takes a fraction of a simulated second, so without it the parcel would
/// flash past unseen. The user resumes with the speed buttons, and the next turn
/// pauses again.
pub fn show_face_turns(
    mut commands: Commands,
    mut request: ResMut<PreviewRequest>,
    mut editor: ResMut<EditorState>,
    lang: Res<Lang>,
    time: Res<Time>,
    mut sim: ResMut<crate::sim::SimRes>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    open: Query<Entity, With<libobj::PreviewOverlay>>,
) {
    if !request.enabled {
        return;
    }

    // An animation already playing owns the podium and the clock: let it finish
    // before looking at the queue, or a busy run would restart it every frame
    // and the parcel would never actually turn.
    if let Some(left) = request.anim_left {
        let left = left - time.delta_secs();
        if left > 0.0 {
            request.anim_left = Some(left);
            return;
        }
        request.anim_left = None;
        // Back to the corner, small, so the HUD is usable again between turns.
        libobj::despawn_preview_overlay(&mut commands, &open);
        spawn_parcel_preview(
            request.shown_shape,
            request.shown_retries,
            &mut commands,
            &mut meshes,
            &mut materials,
        );
        if let Some(speed) = request.resume_speed.take() {
            sim.0.apply(crate::sim::SimCommand::SetSpeed(speed));
        }
        return;
    }

    // Only the newest turn is worth showing: several can land in one frame at
    // high speed, and the podium can hold one parcel.
    let Some(turn) = sim.0.face_turns.last().copied() else {
        return;
    };
    sim.0.face_turns.clear();

    // Centre of the frame, and large: this is the moment the mode is for.
    libobj::despawn_preview_overlay(&mut commands, &open);
    spawn_parcel_preview_at(
        turn.shape,
        turn.retry_count,
        libobj::PreviewCorner::Center,
        Vec2::new(0.42, 0.52),
        0.0,
        Some(FACE_TURN_ANIM_SECS),
        &mut commands,
        &mut meshes,
        &mut materials,
    );
    request.shown_item = Some(turn.item);
    request.shown_retries = turn.retry_count;
    request.shown_shape = turn.shape;

    // Remember what the clock was doing before stopping it. Reading the speed
    // back afterwards would return `Paused` — the value we ourselves wrote.
    let current = sim.0.speed;
    if current != crate::sim::Speed::Paused {
        request.resume_speed = Some(current);
    }
    request.anim_left = Some(FACE_TURN_ANIM_SECS);
    sim.0.apply(crate::sim::SimCommand::SetSpeed(crate::sim::Speed::Paused));
    editor.status = i18n::status_preview_turn(
        *lang,
        turn.item,
        turn.shape.label(),
        turn.retry_count,
    );
}


pub fn update_hud(
    editor: Res<EditorState>,
    mode: Res<AppMode>,
    sim: Res<SimRes>,
    snap: Res<SnapCache>,
    params: Res<ParamsRes>,
    map: Res<crate::build::MapRes>,
    lang: Res<Lang>,
    mut q_status: Query<&mut Text, (With<HudStatus>, Without<HudMetrics>, Without<HudInspect>, Without<HudCharts>, Without<ModeBadgeLabel>, Without<ClockLabel>)>,
    mut q_metrics: Query<&mut Text, (With<HudMetrics>, Without<HudStatus>, Without<HudInspect>, Without<HudCharts>, Without<ModeBadgeLabel>, Without<ClockLabel>)>,
    mut q_charts: Query<&mut Text, (With<HudCharts>, Without<HudStatus>, Without<HudMetrics>, Without<HudInspect>, Without<ModeBadgeLabel>, Without<ClockLabel>)>,
    mut q_inspect: Query<&mut Text, (With<HudInspect>, Without<HudStatus>, Without<HudMetrics>, Without<HudCharts>, Without<ModeBadgeLabel>, Without<ClockLabel>)>,
    mut q_clock: Query<&mut Text, (With<ClockLabel>, Without<HudStatus>, Without<HudMetrics>, Without<HudInspect>, Without<HudCharts>, Without<ModeBadgeLabel>)>,
    view: Res<crate::view::ViewState>,
) {
    let lang = *lang;
    let ru = matches!(lang, Lang::Ru);
    if let Ok(mut t) = q_clock.single_mut() {
        let cal = crate::sim::SimCalendar::from_seconds(snap.0.time);
        *t = Text::new(cal.format_long(ru));
    }
    if let Ok(mut t) = q_status.single_mut() {
        let brush = match editor.brush {
            Some(k) => i18n::tile_label(lang, k),
            None => i18n::brush_empty(lang),
        };
        // The storey has to be on screen somewhere: with the plan showing one
        // floor at a time, an empty-looking hall is otherwise indistinguishable
        // from being on the wrong level.
        let floor = i18n::floor_label(lang, view.floors);
        *t = Text::new(format!(
            "{} · {} · rot={} · size={:?} · sink={} · {floor}\n{}",
            i18n::mode_label(lang, *mode == AppMode::Build),
            brush,
            editor.rot.0,
            editor.size,
            editor.sink_dir,
            editor.status
        ));
    }

    if let Ok(mut t) = q_metrics.single_mut() {
        let snap = &snap.0;
        let rate_h = if snap.time > 1.0 {
            snap.delivered as f32 / snap.time * 3600.0
        } else {
            0.0
        };
        let target = params.0.target_items_per_hour.max(1.0);
        let util = (rate_h / target * 100.0).min(999.0);
        let dock_ins = map
            .0
            .tiles()
            .filter(|t| t.kind == crate::map::TileKind::DockIn)
            .count()
            .max(1);
        let design = params.0.design_inflow_per_hour(dock_ins);
        let line_rate = params.0.sorter_effective_items_per_hour();
        let ktya_open = crate::sim::ANALYTICS_KTYA_OPEN_PER_HOUR / params.0.volume_scale.max(1.0);
        let speed = if matches!(sim.0.speed, crate::sim::Speed::Paused) {
            i18n::speed_label(lang, true, "")
        } else {
            sim.0.speed.label().into()
        };
        let cal = crate::sim::SimCalendar::from_seconds(snap.time);
        let elapsed = crate::sim::CalendarDuration::from_seconds(snap.time as f64);
        *t = Text::new(i18n::metrics_text(
            lang,
            &cal.format_long(ru),
            &elapsed.format(ru),
            &speed,
            params.0.num_directions,
            snap.live_items,
            params.0.max_visible_items as u32,
            snap.spawned,
            sim.0.metrics.sorted,
            snap.delivered,
            snap.dropped,
            rate_h,
            util,
            target / 1000.0,
            design,
            line_rate,
            ktya_open,
            snap.trucks_in_done,
            snap.trucks_out_done,
            snap.truck_queue,
            snap.gate_busy,
            snap.gate_total,
            snap.jammed_nodes,
            sim.0.metrics.noread,
            sim.0.metrics.misload,
            sim.0.metrics.fall,
            sim.0.metrics.nonsort,
            sim.0.metrics.scrap,
            sim.0.metrics.tare_empty,
        ));
        if let Ok(mut c) = q_charts.single_mut() {
            *c = Text::new(ascii_charts(lang, &snap.history));
        }
    } else if let Ok(mut t) = q_charts.single_mut() {
        *t = Text::new(ascii_charts(lang, &snap.0.history));
    }

    if let Ok(mut t) = q_inspect.single_mut() {
        if let Some((id, attrs, log)) = sim.0.selected_log() {
            let tail: Vec<_> = log.iter().rev().take(6).cloned().collect();
            let mut lines = tail;
            lines.reverse();
            *t = Text::new(i18n::inspect_item(
                lang,
                id,
                attrs.shape.label(),
                attrs.direction,
                attrs.max_side_mm,
                attrs.is_nonsort,
                &lines.join("\n"),
            ));
        } else {
            let trucks: Vec<_> = snap
                .0
                .trucks
                .iter()
                .map(|tr| {
                    format!(
                        "{:?} #{}/{:?} cargo={}/{}",
                        tr.kind, tr.id, tr.phase, tr.cargo, tr.capacity
                    )
                })
                .collect();
            if trucks.is_empty() {
                *t = Text::new(i18n::inspect_no_trucks(lang));
            } else {
                *t = Text::new(i18n::inspect_trucks(lang, &trucks.join("\n")));
            }
        }
    }
}

fn ascii_charts(lang: Lang, history: &[crate::sim::HistorySample]) -> String {
    if history.len() < 2 {
        return i18n::charts_empty(lang);
    }
    let thr: Vec<f32> = history.iter().map(|h| h.throughput).collect();
    let tq: Vec<f32> = history.iter().map(|h| h.truck_queue as f32).collect();
    let gu: Vec<f32> = history.iter().map(|h| h.gate_util * 100.0).collect();
    let live: Vec<f32> = history.iter().map(|h| h.live_items as f32).collect();
    i18n::charts_body(
        lang,
        &i18n::charts_header(lang, history.len()),
        &sparkline(&thr),
        &sparkline(&tq),
        &sparkline(&gu),
        &sparkline(&live),
    )
}

fn sparkline(values: &[f32]) -> String {
    const BARS: &[char] = &['.', ':', '-', '=', '+', '#', '#', '#'];
    if values.is_empty() {
        return "-".into();
    }
    let max = values.iter().cloned().fold(0.0_f32, f32::max).max(0.001);
    let start = values.len().saturating_sub(32);
    values[start..]
        .iter()
        .map(|v| {
            let i = ((*v / max) * (BARS.len() as f32 - 1.0)).round() as usize;
            BARS[i.min(BARS.len() - 1)]
        })
        .collect()
}

pub fn tweak_params(
    keys: Res<ButtonInput<KeyCode>>,
    mut params: ResMut<ParamsRes>,
    mut sim: ResMut<crate::sim::SimRes>,
    mode: Res<AppMode>,
    mut editor: ResMut<EditorState>,
) {
    let mut changed = false;
    if keys.just_pressed(KeyCode::Comma) {
        params.0.spawn_rate = (params.0.spawn_rate - 0.5).max(0.5);
        changed = true;
    }
    if keys.just_pressed(KeyCode::Period) {
        params.0.spawn_rate = (params.0.spawn_rate + 0.5).min(50.0);
        changed = true;
    }
    if keys.just_pressed(KeyCode::Minus) {
        params.0.num_directions = params.0.num_directions.saturating_sub(1).max(1);
        changed = true;
    }
    if keys.just_pressed(KeyCode::Equal) && !keys.pressed(KeyCode::ShiftLeft) {
        params.0.num_directions = (params.0.num_directions + 1).min(400);
        changed = true;
    }
    if changed {
        editor.status = format!(
            "params spawn={:.1} dirs={} truck_in={:.0}s",
            params.0.spawn_rate, params.0.num_directions, params.0.arr_truck_in
        );
        if *mode == AppMode::Run {
            sim.0
                .apply(crate::sim::SimCommand::SetParams(params.0.clone()));
        }
    }
}

#[cfg(test)]
mod preview_tests {
    use super::*;
    use crate::map::demo_map;
    use crate::sim::{SimCommand, SimParams, SimRes, Speed};

    /// Minimal app carrying just what the preview systems touch.
    fn test_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .insert_resource(Lang::Ru)
            .insert_resource(EditorState::default())
            .insert_resource(PreviewRequest::default())
            .insert_resource(SimRes::default())
            .add_systems(
                Update,
                (
                    apply_preview_request,
                    show_face_turns.after(apply_preview_request),
                ),
            );
        app
    }

    fn overlay_count(app: &mut App) -> usize {
        app.world_mut()
            .query_filtered::<Entity, With<libobj::PreviewOverlay>>()
            .iter(app.world())
            .count()
    }

    fn press_button(app: &mut App) {
        app.world_mut()
            .resource_mut::<PreviewRequest>()
            .toggle_requested = true;
        app.update();
    }

    /// A running sim with parcels on the floor.
    fn running_sim() -> SimRes {
        let mut sim = SimRes::default();
        let mut params = SimParams::default();
        params.arr_truck_in = 2.0;
        params.t_unload = 1.0;
        params.items_per_truck_in = 40;
        params.rng_seed = 5;
        sim.0.apply(SimCommand::Start {
            map: demo_map(),
            params,
        });
        sim.0.apply(SimCommand::SetSpeed(Speed::Max));
        sim.0.step_until(120.0);
        sim
    }

    #[test]
    fn toggle_arms_the_mode_and_shows_something_immediately() {
        // The button is a mode switch, not a viewer for a hand-picked parcel:
        // arming it must put a body on the podium right away, without the user
        // having to click a parcel first.
        let mut app = test_app();
        app.insert_resource(running_sim());

        press_button(&mut app);

        assert!(app.world().resource::<PreviewRequest>().enabled);
        assert!(
            app.world().resource::<SimRes>().0.show_face_turns,
            "arming the mode must ask the sim to record face turns"
        );
        assert!(
            overlay_count(&mut app) > 0,
            "arming the mode must show a parcel straight away"
        );

        press_button(&mut app);
        assert!(!app.world().resource::<PreviewRequest>().enabled);
        assert!(!app.world().resource::<SimRes>().0.show_face_turns);
        assert_eq!(overlay_count(&mut app), 0, "disarming must clear the podium");
    }

    #[test]
    fn mode_arms_even_with_no_parcels_on_the_floor() {
        // Pressed before Start there is nothing live to show, but the mode still
        // has to arm — otherwise the button looks broken.
        let mut app = test_app();
        press_button(&mut app);

        assert!(app.world().resource::<PreviewRequest>().enabled);
        assert!(
            overlay_count(&mut app) > 0,
            "with no live parcel the preview falls back to a sample body"
        );
    }

    #[test]
    fn face_turn_rebuilds_the_podium_and_pauses() {
        // The point of the mode: when the sim sends a parcel round the §2.6 loop
        // to be turned onto a fresh face, that turn is shown and the run stops so
        // it can be seen.
        let mut app = test_app();
        app.insert_resource(running_sim());
        press_button(&mut app);

        app.world_mut()
            .resource_mut::<SimRes>()
            .0
            .apply(SimCommand::SetSpeed(Speed::Max));

        // Queue a face turn exactly as `apply_machine_effects` would.
        let turn = crate::sim::FaceTurn {
            item: 4711,
            shape: crate::sim::ShapeKind::Korobka,
            retry_count: 2,

        };
        app.world_mut().resource_mut::<SimRes>().0.face_turns.push(turn);
        app.update();

        let req = app.world().resource::<PreviewRequest>();
        assert_eq!(req.shown_item, Some(4711), "podium must show the turned parcel");
        assert_eq!(req.shown_retries, 2, "and hold it at the turn it just took");
        assert!(overlay_count(&mut app) > 0);
        assert_eq!(
            app.world().resource::<SimRes>().0.speed,
            Speed::Paused,
            "a face turn must pause the run so it is visible"
        );
        assert!(
            app.world().resource::<SimRes>().0.face_turns.is_empty(),
            "the queue must be drained, or the run would re-pause every frame"
        );
    }

    #[test]
    fn face_turns_are_ignored_while_the_mode_is_off() {
        let mut app = test_app();
        app.insert_resource(running_sim());
        app.world_mut()
            .resource_mut::<SimRes>()
            .0
            .apply(SimCommand::SetSpeed(Speed::Max));
        let before = app.world().resource::<SimRes>().0.speed;

        app.world_mut().resource_mut::<SimRes>().0.face_turns.push(
            crate::sim::FaceTurn {
                item: 1,
                shape: crate::sim::ShapeKind::Korobka,
                retry_count: 1,

            },
        );
        app.update();

        assert_eq!(overlay_count(&mut app), 0, "mode off → nothing on screen");
        assert_eq!(
            app.world().resource::<SimRes>().0.speed,
            before,
            "mode off must not touch the clock"
        );
    }
}

#[cfg(test)]
mod zones_button {
    use super::*;

    /// The Zones button must produce a status line with real numbers.
    ///
    /// It reads as broken when nothing appears, and the cause is usually
    /// upstream of the text: the figure is computed but the button never gets
    /// clicked because flex shrank it to zero width in a crowded toolbar. This
    /// covers the half that can be tested headlessly — that the numbers exist
    /// and reach the string.
    #[test]
    fn reports_service_floor() {
        use crate::map::area::{free_floor_m2, service_areas};
        let map = crate::map::demo_map();
        let params = crate::sim::SimParams::analytics();
        let free_m2 = free_floor_m2(&map);
        let machines = map.tiles().filter(|t| t.kind.is_machine()).count();
        let areas = service_areas(
            machines,
            params.n_manual_workers + 20,
            params.cap_tare_store,
            params.cap_scrap_store,
        );
        let total: f32 = areas.iter().map(|(_, m2)| *m2).sum();
        let line = i18n::status_zones(Lang::Ru, total, free_m2, &areas);
        assert!(total > 0.0, "service areas computed to zero");
        assert!(
            line.contains(&format!("{total:.0}")),
            "status line is missing the figure it reports: {line}"
        );
        assert!(
            line.contains(&format!("{:.0}", free_m2)),
            "status line is missing the free-floor figure: {line}"
        );
        // English too: the button is in both languages and a missing arm would
        // show a placeholder rather than a number.
        let en = i18n::status_zones(Lang::En, total, free_m2, &areas);
        assert!(en.contains("m²"), "English status line has no figures: {en}");
    }
}
