//! Optional console tracing of [`crate::Tovar`] operations (`manipulate` / `noise` / `scan`).
//!
//! Enable from the host app with [`set_operation_trace`]. When on, each call prints
//! one `info!` line — used by the sorting-center GUI “object trace” mode.

use std::sync::atomic::{AtomicBool, Ordering};

static OPERATION_TRACE: AtomicBool = AtomicBool::new(false);

/// Turn operation tracing on or off (process-wide).
pub fn set_operation_trace(enabled: bool) {
    OPERATION_TRACE.store(enabled, Ordering::Relaxed);
}

/// Whether [`set_operation_trace`] is currently enabled.
pub fn operation_trace_enabled() -> bool {
    OPERATION_TRACE.load(Ordering::Relaxed)
}

pub(crate) fn trace_op(message: impl AsRef<str>) {
    if operation_trace_enabled() {
        bevy::log::info!("{}", message.as_ref());
    }
}
