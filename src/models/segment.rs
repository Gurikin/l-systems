use crate::models::point::*;

#[derive(Debug, Clone)]
pub struct Segment {
    pub from: Point,
    pub to: Point,
    pub depth: i32,
}

impl Segment {
    pub fn new(from: Point, to: Point, depth: i32) -> Self {
        Self { from, to, depth }
    }
}
