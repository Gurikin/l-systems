use crate::models::segment::*;

#[derive(Debug)]
pub struct Response {
    pub expanded: String,
    pub segments: Vec<Segment>,
}

impl Response {
    pub fn new(expanded: String, segments: Vec<Segment>) -> Self {
        Self { expanded, segments }
    }
}
