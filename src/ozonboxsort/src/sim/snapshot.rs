//! Snapshot API for the renderer (query-only).

use crate::map::NodeId;
use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemView {
    pub id: u64,
    pub x: f32,
    pub y: f32,
    pub direction: u16,
    pub shape_label: String,
    pub node: NodeId,
    pub progress: f32,
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeView {
    pub id: NodeId,
    pub queue_len: u32,
    pub capacity: u32,
    pub jammed: bool,
    pub down: bool,
    pub fill: f32,
    pub throughput: u64,
    pub blocked_time: f32,
    /// Cargo waiting at outbound dock / sink buffer.
    pub cargo: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TruckKind {
    Inbound,
    Outbound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TruckPhase {
    Approaching,
    Working,
    Departing,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TruckView {
    pub id: u64,
    pub kind: TruckKind,
    pub phase: TruckPhase,
    pub dock: NodeId,
    pub x: f32,
    pub y: f32,
    pub progress: f32,
    pub cargo: u32,
    pub capacity: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistorySample {
    pub time: f32,
    pub throughput: f32,
    pub live_items: u32,
    pub truck_queue: u32,
    pub gate_util: f32,
    pub inbound_trucks: u32,
    pub outbound_trucks: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SimSnapshot {
    pub time: f32,
    pub items: Vec<ItemView>,
    pub nodes: Vec<NodeView>,
    pub trucks: Vec<TruckView>,
    pub history: Vec<HistorySample>,
    pub spawned: u64,
    pub delivered: u64,
    pub dropped: u64,
    pub jammed_nodes: u32,
    pub trucks_in_done: u64,
    pub trucks_out_done: u64,
    pub truck_queue: u32,
    pub gate_busy: u32,
    pub gate_total: u32,
    /// Live items in the DES (may exceed rendered `items.len()`).
    pub live_items: u32,
}

/// One snapshot per frame — view/UI must not rebuild DES views repeatedly.
#[derive(Resource, Clone, Default)]
pub struct SnapCache(pub SimSnapshot);
