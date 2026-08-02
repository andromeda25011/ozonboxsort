//! Shared UI colors and panel helpers for a consistent warehouse-console look.

use bevy::prelude::*;

pub const BG_APP: Color = Color::srgb(0.11, 0.13, 0.16);
pub const BG_PANEL: Color = Color::srgba(0.09, 0.11, 0.14, 0.94);
pub const BG_PANEL_SOFT: Color = Color::srgba(0.12, 0.14, 0.18, 0.92);
pub const BG_BTN: Color = Color::srgb(0.18, 0.22, 0.28);
pub const BG_BTN_HOVER: Color = Color::srgb(0.24, 0.30, 0.38);
pub const BG_BTN_PRESS: Color = Color::srgb(0.14, 0.18, 0.22);
pub const BG_BTN_PRIMARY: Color = Color::srgb(0.16, 0.42, 0.32);
pub const BG_BTN_PRIMARY_HOVER: Color = Color::srgb(0.20, 0.52, 0.40);
pub const BG_BTN_PRIMARY_PRESS: Color = Color::srgb(0.12, 0.34, 0.26);
pub const BG_BTN_DANGER: Color = Color::srgb(0.48, 0.22, 0.22);
pub const BG_BTN_DANGER_HOVER: Color = Color::srgb(0.58, 0.28, 0.28);
pub const BG_BTN_DANGER_PRESS: Color = Color::srgb(0.38, 0.16, 0.16);
pub const BG_SELECTED: Color = Color::srgb(0.28, 0.36, 0.22);
pub const BORDER: Color = Color::srgb(0.28, 0.32, 0.38);
pub const BORDER_ACCENT: Color = Color::srgb(0.35, 0.55, 0.45);
pub const TEXT: Color = Color::srgb(0.92, 0.93, 0.95);
pub const TEXT_DIM: Color = Color::srgb(0.62, 0.66, 0.72);
pub const TEXT_ACCENT: Color = Color::srgb(0.75, 0.88, 0.55);
pub const TEXT_TITLE: Color = Color::srgb(0.95, 0.92, 0.78);
pub const TEXT_OK: Color = Color::srgb(0.55, 0.85, 0.65);
pub const TEXT_INFO: Color = Color::srgb(0.65, 0.78, 0.95);
pub const MODE_BUILD: Color = Color::srgb(0.55, 0.72, 0.95);
pub const MODE_RUN: Color = Color::srgb(0.45, 0.85, 0.58);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BtnKind {
    Normal,
    Primary,
    Danger,
    Palette,
}

impl BtnKind {
    pub fn idle(self) -> Color {
        match self {
            Self::Normal | Self::Palette => BG_BTN,
            Self::Primary => BG_BTN_PRIMARY,
            Self::Danger => BG_BTN_DANGER,
        }
    }

    pub fn hover(self) -> Color {
        match self {
            Self::Normal | Self::Palette => BG_BTN_HOVER,
            Self::Primary => BG_BTN_PRIMARY_HOVER,
            Self::Danger => BG_BTN_DANGER_HOVER,
        }
    }

    pub fn press(self) -> Color {
        match self {
            Self::Normal | Self::Palette => BG_BTN_PRESS,
            Self::Primary => BG_BTN_PRIMARY_PRESS,
            Self::Danger => BG_BTN_DANGER_PRESS,
        }
    }
}

pub fn toolbar_node() -> Node {
    Node {
        position_type: PositionType::Absolute,
        top: Val::Px(10.0),
        // Clear of the palette on the left and the HUD on the right, both of
        // which are fixed-width.
        left: Val::Px(188.0),
        right: Val::Px(392.0),
        // Wrap onto further rows instead of running off the edge. The contents
        // need about 640 px in one line, which a window narrower than ~1220 px
        // cannot give between the two side panels; the row used to scroll
        // horizontally instead, and Bevy only scrolls that on a wheel event, so
        // the clock and the right-hand buttons were simply unreachable.
        flex_wrap: FlexWrap::Wrap,
        // Height follows the number of rows rather than clipping them.
        min_height: Val::Px(48.0),
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        align_content: AlignContent::FlexStart,
        column_gap: Val::Px(6.0),
        row_gap: Val::Px(6.0),
        padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
        border: UiRect::all(Val::Px(1.0)),
        ..default()
    }
}

pub fn btn_node(pad_x: f32, pad_y: f32) -> Node {
    Node {
        padding: UiRect::axes(Val::Px(pad_x), Val::Px(pad_y)),
        border: UiRect::all(Val::Px(1.0)),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        min_height: Val::Px(30.0),
        // Never squeeze a button to nothing. Flex shrinks children by default,
        // so on a narrow window the last buttons in the toolbar collapsed to
        // zero width — present in the tree, invisible on screen and impossible
        // to click. The row scrolls instead, which is what the overflow is for.
        flex_shrink: 0.0,
        ..default()
    }
}

pub fn radius(r: f32) -> BorderRadius {
    BorderRadius::all(Val::Px(r))
}
