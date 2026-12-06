use crate::models::point::*;

#[derive(Debug, Clone)]
pub struct StateStruct {
    pub point: Point,
    pub heading: f64,
}

impl StateStruct {
    pub fn new(point: Point, heading: f64) -> Self {
        Self { point, heading }
    }
}
