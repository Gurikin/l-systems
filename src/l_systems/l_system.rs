use std::{collections::VecDeque, io};

use crate::models::{point::*, request::Request, response::Response, segment::Segment, state::*};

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
    let expanded = expand(request);
    match interpret(&expanded, request.get_angle()) {
        Ok(res) => Ok(Response::new(expanded, res)),
        Err(res) => Err(res),
    }
}

fn interpret(path: &str, angle: f64) -> Result<Vec<Segment>, Vec<io::Error>> {
    let mut segments: Vec<Segment> = vec![];
    let mut stack: VecDeque<StateStruct> = VecDeque::new();
    let mut state = StateStruct::new(Point::new(0.0, 0.0), 90.0);
    let mut err: Vec<io::Error> = vec![];
    path.chars().for_each(|ch| match ch {
        'F' | 'G' => {
            let next = state.forward();
            segments.push(Segment::new(
                state.point(),
                next.point(),
                stack.len() as i32,
            ));
        }
        '+' => state = state.turn(angle),
        '-' => state = state.turn(-angle),
        '[' => stack.push_back(state.clone()),
        ']' if stack.is_empty() => {
            err.push(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Unbalanced ']': no matching '['",
            ));
        }
        _ => {}
    });
    if err.is_empty() {
        Ok(segments)
    } else {
        Err(err)
    }
}
