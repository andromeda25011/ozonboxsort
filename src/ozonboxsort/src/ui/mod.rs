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

/// Toggle before Start: libobj op logging + no acceleration.
#[derive(Resource, Default, Clone, Copy)]
pub struct ObjectTraceMode(pub bool);

#[derive(Component)]
pub struct ObjectTraceToggle;

#[derive(Component)]
pub struct ObjectTraceLabel;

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
                bottom: Val::Px(42.0),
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

            // Object-trace checkbox (applies on next Start).
            p.spawn((
                Button,
                ObjectTraceToggle,
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(6.0),
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    margin: UiRect::left(Val::Px(4.0)),
                    ..default()
                },
                BackgroundColor(th::BG_PANEL_SOFT),
                BorderColor::all(th::BORDER),
                th::radius(6.0),
            ))
            .with_children(|b| {
                b.spawn((
                    ObjectTraceLabel,
                    Text::new(object_trace_mark(false, lang)),
                    ui_font(assets, 12.0),
                    TextColor(th::TEXT),
                ));
            });

            // Sims-style speed cluster: ||  >  >>  >>>  >>>>
            p.spawn((
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(2.0),
                    padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    margin: UiRect::horizontal(Val::Px(4.0)),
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
                width: Val::Px(372.0),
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

fn object_trace_mark(on: bool, lang: Lang) -> String {
    let mark = if on { "[x]" } else { "[ ]" };
    format!("{mark} {}", t(lang, LocKey::ObjectTrace))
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
    let lock_accel = sim.0.object_trace;
    for (inter, btn, mut bg, mut border) in &mut q {
        let on = btn.0 == current;
        let blocked = lock_accel && !btn.0.is_realtime();
        let base = if blocked {
            th::BG_BTN.with_alpha(0.35)
        } else {
            th::BG_BTN
        };
        let (c, b) = tool_colors(on, *inter, base);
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
        if sim.0.object_trace && !btn.0.is_realtime() {
            editor.status = i18n::status_speed_locked(*lang);
            continue;
        }
        sim.0
            .apply(crate::sim::SimCommand::SetSpeed(btn.0));
        editor.status = i18n::status_speed(*lang, btn.0.label());
    }
}

pub fn object_trace_clicks(
    mode: Res<AppMode>,
    lang: Res<Lang>,
    mut editor: ResMut<EditorState>,
    mut object_trace: ResMut<ObjectTraceMode>,
    interaction: Query<&Interaction, (Changed<Interaction>, With<ObjectTraceToggle>)>,
    mut label: Query<&mut Text, With<ObjectTraceLabel>>,
) {
    for inter in &interaction {
        if *inter != Interaction::Pressed {
            continue;
        }
        if *mode != AppMode::Build {
            editor.status = match *lang {
                Lang::Ru => "Трассировку можно менять только до Старта".into(),
                Lang::En => "Toggle object trace before Start".into(),
            };
            continue;
        }
        object_trace.0 = !object_trace.0;
        editor.status = i18n::status_object_trace_toggle(*lang, object_trace.0);
        if let Ok(mut t) = label.single_mut() {
            *t = Text::new(object_trace_mark(object_trace.0, *lang));
        }
    }
}

pub fn refresh_object_trace_label(
    lang: Res<Lang>,
    object_trace: Res<ObjectTraceMode>,
    mut label: Query<&mut Text, With<ObjectTraceLabel>>,
) {
    if !lang.is_changed() && !object_trace.is_changed() && !object_trace.is_added() {
        return;
    }
    if let Ok(mut t) = label.single_mut() {
        *t = Text::new(object_trace_mark(object_trace.0, *lang));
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
    object_trace: Res<ObjectTraceMode>,
    mut preview: ResMut<PreviewRequest>,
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
                            object_trace: object_trace.0,
                        });
                        params.0.num_directions = sim.0.params.num_directions;
                        *mode = AppMode::Run;
                        editor.status = if object_trace.0 {
                            i18n::status_object_trace_run(*lang)
                        } else {
                            i18n::status_run(*lang).into()
                        };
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
        }
    }
}

/// Pending user request to flip the 3D preview, consumed by
/// [`apply_preview_request`].
#[derive(Resource, Default)]
pub struct PreviewRequest {
    pub toggle_requested: bool,
    /// Item currently on the podium, so a second click on the same parcel closes
    /// it while clicking a different one swaps the subject.
    pub shown_item: Option<u64>,
    /// Recirculation count of `shown_item` as of the last rebuild. §2.6 turns the
    /// parcel onto a fresh face between scans, and that is exactly what the
    /// preview should show — so a bump here re-spawns the podium with the parcel
    /// rotated by one face.
    pub shown_retries: u8,
}

/// Opens/closes the libobj preview overlay for the selected parcel.
///
/// The overlay renders inside the existing window on its own render layer
/// (`libobj::PREVIEW_LAYER`) rather than opening an OS window: a second window
/// has no meaning under WASM, where the whole app is one canvas.
pub fn apply_preview_request(
    mut commands: Commands,
    mut request: ResMut<PreviewRequest>,
    mut editor: ResMut<EditorState>,
    lang: Res<Lang>,
    sim: Res<crate::sim::SimRes>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    open: Query<Entity, With<libobj::PreviewOverlay>>,
) {
    if !request.toggle_requested {
        return;
    }
    request.toggle_requested = false;

    let selected = sim
        .0
        .selected_log()
        .map(|(id, attrs, _)| (id, attrs.shape, attrs.retry_count));
    let was_open = libobj::despawn_preview_overlay(&mut commands, &open);

    let Some((id, shape, retries)) = selected else {
        // Nothing picked: closing an open preview is still a sensible outcome.
        editor.status = if was_open {
            i18n::status_preview_closed(*lang)
        } else {
            i18n::status_preview_no_item(*lang)
        };
        request.shown_item = None;
        return;
    };

    // Same parcel already on the podium → the click means "close".
    if was_open && request.shown_item == Some(id) {
        request.shown_item = None;
        editor.status = i18n::status_preview_closed(*lang);
        return;
    }

    spawn_parcel_preview(
        shape,
        retries,
        &mut commands,
        &mut meshes,
        &mut materials,
    );
    request.shown_item = Some(id);
    request.shown_retries = retries;
    editor.status = i18n::status_preview_open(*lang, id, shape.label());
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
    let mut tovar = libobj::create_tovar(shape.to_tovar_shape(), &[]);
    for _ in 0..retries {
        // Same call the sim makes at the scanner on a recirculation pass.
        tovar.manipulate(libobj::ManipulateConditions::for_face_turn(Vec3::Y, 2.0));
    }
    libobj::spawn_preview_overlay(
        tovar.as_ref(),
        Vec2::new(0.26, 0.34),
        commands,
        meshes,
        materials,
        &libobj::PreviewOptions::default(),
    );
}

/// Re-spawns the podium when the shown parcel gets recirculated, so the preview
/// tracks the parcel being turned over instead of freezing at its opening pose.
pub fn refresh_preview_on_recirculation(
    mut commands: Commands,
    mut request: ResMut<PreviewRequest>,
    sim: Res<crate::sim::SimRes>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    open: Query<Entity, With<libobj::PreviewOverlay>>,
) {
    let Some(shown) = request.shown_item else {
        return;
    };
    if open.is_empty() {
        return;
    }
    let Some((_, shape, retries)) = sim
        .0
        .selected_log()
        .map(|(id, attrs, _)| (id, attrs.shape, attrs.retry_count))
        .filter(|(id, _, _)| *id == shown)
    else {
        // Parcel left the floor (delivered, scrapped, dropped): drop the podium
        // with it rather than showing a stale object.
        libobj::despawn_preview_overlay(&mut commands, &open);
        request.shown_item = None;
        request.shown_retries = 0;
        return;
    };
    if retries == request.shown_retries {
        return;
    }
    libobj::despawn_preview_overlay(&mut commands, &open);
    spawn_parcel_preview(shape, retries, &mut commands, &mut meshes, &mut materials);
    request.shown_retries = retries;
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
        *t = Text::new(format!(
            "{} · {} · rot={} · size={:?} · sink={}\n{}",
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

    /// Minimal app carrying just what `apply_preview_request` touches.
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
                    refresh_preview_on_recirculation.after(apply_preview_request),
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

    /// Run the sim until at least one parcel exists, then select it.
    fn select_a_parcel(app: &mut App) -> u64 {
        let mut sim = SimRes::default();
        let mut params = SimParams::default();
        params.arr_truck_in = 2.0;
        params.t_unload = 1.0;
        params.items_per_truck_in = 40;
        params.rng_seed = 5;
        sim.0.apply(SimCommand::Start {
            map: demo_map(),
            params,
            object_trace: false,
        });
        sim.0.apply(SimCommand::SetSpeed(Speed::Max));
        sim.0.step_until(120.0);
        // Pick whatever parcel sits closest to the first live item.
        let snap = sim.0.snapshot();
        let item = snap
            .items
            .first()
            .expect("expected a live parcel after 120 s");
        let id = sim
            .0
            .select_item_at(item.x, item.y, crate::map::TILE_PX * 2.0)
            .expect("click near a live item must select it");
        app.insert_resource(sim);
        id
    }

    #[test]
    fn preview_button_spawns_and_clears_the_overlay() {
        // Guards the wiring that was missing: the button used to raise a flag
        // nobody consumed, so nothing ever appeared on screen.
        let mut app = test_app();
        let id = select_a_parcel(&mut app);

        app.world_mut().resource_mut::<PreviewRequest>().toggle_requested = true;
        app.update();

        let overlay = app
            .world_mut()
            .query_filtered::<Entity, With<libobj::PreviewOverlay>>()
            .iter(app.world())
            .count();
        assert!(
            overlay > 0,
            "preview request must spawn overlay entities (camera, lights, podium, subject)"
        );
        assert_eq!(
            app.world().resource::<PreviewRequest>().shown_item,
            Some(id),
            "the overlay must remember which parcel it shows"
        );

        // Second click on the same parcel closes it.
        app.world_mut().resource_mut::<PreviewRequest>().toggle_requested = true;
        app.update();
        let overlay_after = app
            .world_mut()
            .query_filtered::<Entity, With<libobj::PreviewOverlay>>()
            .iter(app.world())
            .count();
        assert_eq!(overlay_after, 0, "second click must despawn the overlay");
        assert_eq!(app.world().resource::<PreviewRequest>().shown_item, None);
    }

    #[test]
    fn preview_follows_recirculation_turns() {
        // §2.6 turns the parcel onto a new face between scans. The podium must
        // follow that instead of freezing at the pose it opened with.
        let mut app = test_app();
        let id = select_a_parcel(&mut app);

        app.world_mut().resource_mut::<PreviewRequest>().toggle_requested = true;
        app.update();
        assert!(overlay_count(&mut app) > 0, "preview should be open");
        let opened_at = app.world().resource::<PreviewRequest>().shown_retries;

        // Idle frame: nothing recirculated, so the podium must be left alone.
        app.update();
        assert_eq!(
            app.world().resource::<PreviewRequest>().shown_retries,
            opened_at,
            "a quiet frame must not rebuild the podium"
        );

        // Force a recirculation on the shown parcel and let the system react.
        let bumped = app
            .world_mut()
            .resource_mut::<SimRes>()
            .0
            .bump_retry_count_for_test(id);
        assert!(bumped, "test parcel {id} should still be on the floor");
        app.update();

        assert!(overlay_count(&mut app) > 0, "podium must stay on screen");
        assert_eq!(
            app.world().resource::<PreviewRequest>().shown_retries,
            opened_at + 1,
            "podium must be rebuilt with the parcel turned one more face"
        );
    }

    #[test]
    fn preview_without_selection_reports_instead_of_spawning() {
        let mut app = test_app();
        app.world_mut().resource_mut::<PreviewRequest>().toggle_requested = true;
        app.update();

        let overlay = app
            .world_mut()
            .query_filtered::<Entity, With<libobj::PreviewOverlay>>()
            .iter(app.world())
            .count();
        assert_eq!(overlay, 0, "no parcel picked → nothing to show");
        assert!(
            !app.world().resource::<EditorState>().status.is_empty(),
            "the user must be told why nothing opened"
        );
    }
}
