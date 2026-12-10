use crate::models::point::*;

#[derive(Debug, Clone)]
pub struct StateStruct {
    pub point: Point,
    pub heading: f32,
}

impl StateStruct {
    pub fn new(point: Point, heading: f32) -> Self {
        Self { point, heading }
    }
}
