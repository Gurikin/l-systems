use std::{collections::VecDeque, sync::mpsc::Sender};

use tiny_skia::{Path, PathBuilder};

use crate::models::state::StateStruct;

#[derive(Debug, Clone)]
pub struct RenderContext {
    pub angle: f32,
    pub state: StateStruct,
    pub stack: VecDeque<StateStruct>,
    pub builders: Vec<PathBuilder>,
    pub expanded: String,
    pub segments_count: usize,
    pub sender: Sender<RenderMessage>,

    // Bounds for image
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
    pub max_depth: i32,
}

impl RenderContext {
    // Update bounds for image
    pub fn update_bbox(&mut self, x: f32, y: f32, depth: i32) {
        self.min_x = self.min_x.min(x);
        self.min_y = self.min_y.min(y);
        self.max_x = self.max_x.max(x);
        self.max_y = self.max_y.max(y);
        self.max_depth = self.max_depth.max(depth);
    }
}

#[derive(Debug)]
pub enum RenderMessage {
    Bounds(f32, f32, f32, f32),
    ImageChunk(i32, i32, Path),
    Expanded(String, usize),
}
