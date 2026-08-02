//! Headless discrete-event simulation — no Bevy types in the hot path.

mod calendar;
mod item_gen;
mod params;
mod snapshot;
mod world;

#[cfg(test)]
mod tests;

pub use calendar::{CalendarDuration, SimCalendar};
/// Parcel geometry class — the UI needs it to build a libobj preview body.
pub use item_gen::ShapeKind;
pub use params::{SimParams, ANALYTICS_KTYA_OPEN_PER_HOUR};
pub use snapshot::{HistorySample, SnapCache, TruckKind};
pub use world::{SimCommand, SimWorld, Speed};
// The GUI reads metrics off `SimWorld`; only the bench report needs the type by
// name, to hold snapshots between progress ticks.
#[cfg(not(target_arch = "wasm32"))]
pub use world::SimMetrics;
// The GUI's preview mode reads face turns off `SimWorld` directly; the
// re-export exists for the tests that construct one.
#[cfg(test)]
pub use world::FaceTurn;
// Per-operation aggregates exist for the bench report's bottleneck table, which
// the browser build has no way to print.
#[cfg(not(target_arch = "wasm32"))]
pub use world::OpAgg;

use bevy::prelude::Resource;

/// Bevy resource wrapper — keeps [`SimWorld`] free of Bevy derives.
#[derive(Resource, Default)]
pub struct SimRes(pub SimWorld);
