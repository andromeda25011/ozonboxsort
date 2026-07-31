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
#[cfg_attr(target_arch = "wasm32", allow(unused_imports))]
pub use world::{FaceTurn, OpAgg, SimCommand, SimMetrics, SimWorld, Speed};

use bevy::prelude::Resource;

/// Bevy resource wrapper — keeps [`SimWorld`] free of Bevy derives.
#[derive(Resource, Default)]
pub struct SimRes(pub SimWorld);
