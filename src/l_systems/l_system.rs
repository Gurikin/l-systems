use std::{collections::VecDeque, io, time::Instant};

use log::trace;

use crate::models::{point::*, request::Request, response::Response, segment::Segment, state::*};

const MAX_EXPANDED_LENGTH: usize = 1000;

pub trait State {
    fn forward(&self) -> StateStruct;
    fn turn(&self, degrees: f64) -> StateStruct;
    fn point(&self) -> Point;
}

impl State for StateStruct {
    fn forward(&self) -> StateStruct {
        let radians = self.heading.to_radians();
        let x = self.point.x + radians.cos();
        let y = self.point.y + radians.sin();
        trace!("New Point: {},{}", x, y);
        StateStruct::new(Point::new(x, y), self.heading)
    }

    fn turn(&self, degrees: f64) -> StateStruct {
        StateStruct::new(
            Point::new(self.point.x, self.point.y),
            self.heading + degrees,
        )
    }

    fn point(&self) -> Point {
        Point::new(self.point.x, self.point.y)
    }
}

pub fn expand(request: &Request) -> String {
    let mut current = request.get_axiom();
    let rules = request.get_rules();
    for _ in 0..request.get_iterations() {
        let mut next = String::new();
        for c in current.chars() {
            next.push_str(rules.get(&c).unwrap_or(&c.to_string()));
        }
        current = next
    }
    current
}

pub fn render(request: &Request) -> Result<Response, Vec<io::Error>> {
    let start_render = Instant::now();

    let mut expanded = expand(request);
    let interpret = interpret(&expanded, request.get_angle());

    let ellapsed_render = start_render.elapsed();
    trace!("Render time = {ellapsed_render:?}");
    if expanded.len() > MAX_EXPANDED_LENGTH {
        expanded.truncate(MAX_EXPANDED_LENGTH);
        expanded.push_str("...trancated");
    }
    match interpret {
        Ok(res) => Ok(Response::new(expanded, res)),
        Err(res) => Err(res),
    }
}

fn interpret(path: &str, angle: f64) -> Result<Vec<Segment>, Vec<io::Error>> {
    let mut segments: Vec<Segment> = vec![];
    let mut stack: VecDeque<StateStruct> = VecDeque::new();
    let mut state = StateStruct::new(Point::new(0.0, 0.0), 90.0);
    let mut err: Vec<io::Error> = vec![];
    path.chars().for_each(|ch| {
        match ch {
            'F' | 'G' => {
                let next = state.forward();
                segments.push(Segment::new(
                    state.point(),
                    next.point(),
                    stack.len() as i32,
                ));
                state = next;
            }
            '+' => state = state.turn(angle),
            '-' => state = state.turn(-angle),
            '[' => stack.push_back(state.clone()),
            ']' => {
                if stack.is_empty() {
                    err.push(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Unbalanced ']': no matching '['",
                    ));
                }
                state = stack.pop_back().unwrap();
            }
            _ => {}
        }
        trace!("State: {:?}", state);
    });
    if !err.is_empty() {
        return Err(err);
    }
    // normalize_segments(&mut segments);
    Ok(segments)
}

/* fn normalize_segments(segments: &mut Vec<Segment>) {
    if segments.is_empty() {
        return;
    }

    let mut min_x = f64::MAX;
    let mut min_y = f64::MAX;
    let mut max_x = f64::MIN;
    let mut max_y = f64::MIN;

    for s in segments.iter() {
        min_x = min_x.min(s.from.x).min(s.to.x);
        min_y = min_y.min(s.from.y).min(s.to.y);
        max_x = max_x.max(s.from.x).max(s.to.x);
        max_y = max_y.max(s.from.y).max(s.to.y);
    }

    let w = max_x - min_x;
    let h = max_y - min_y;
    let max_dim = w.max(h).max(0.001); // Защита от деления на 0

    // Масштабируем в квадрат 900x900 (чтобы остались отступы)
    let scale = 900.0 / max_dim;

    let offset_x = (1000.0 - w * scale) / 2.0;
    let offset_y = (1000.0 - h * scale) / 2.0;

    for s in segments.iter_mut() {
        s.from.x = (s.from.x - min_x) * scale + offset_x;
        s.from.y = (s.from.y - min_y) * scale + offset_y;
        s.to.x = (s.to.x - min_x) * scale + offset_x;
        s.to.y = (s.to.y - min_y) * scale + offset_y;
    }
}
 */
