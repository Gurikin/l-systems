use std::collections::VecDeque;

use tiny_skia::PathBuilder;

use crate::models::state::StateStruct;

#[derive(Debug, Clone)]
pub struct RenderContext {
    pub angle: f64,
    pub state: StateStruct,
    pub stack: VecDeque<StateStruct>,
    pub builders: Vec<PathBuilder>,
    pub expanded: String,
    pub segments_count: usize,

    // Bounds for image
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
    pub max_depth: i32,
}

impl RenderContext {
    // Update bounds for image
    pub fn update_bbox(&mut self, x: f64, y: f64, depth: i32) {
        self.min_x = self.min_x.min(x);
        self.min_y = self.min_y.min(y);
        self.max_x = self.max_x.max(x);
        self.max_y = self.max_y.max(y);
        self.max_depth = self.max_depth.max(depth);
    }
}
