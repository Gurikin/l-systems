use std::collections::HashMap;

#[derive(Debug)]
pub struct Request {
    axiom: String,
    rules: HashMap<char, String>,
    iterations: i32,
    angle: f32,
}

impl Request {
    pub fn new(axiom: String, rules: HashMap<char, String>, iterations: i32, angle: f32) -> Self {
        Self {
            axiom,
            rules,
            iterations,
            angle,
        }
    }

    pub fn get_rules(&self) -> HashMap<char, String> {
        self.rules.clone()
    }

    pub fn get_axiom(&self) -> String {
        self.axiom.clone()
    }

    pub fn get_iterations(&self) -> i32 {
        self.iterations
    }

    pub fn get_angle(&self) -> f32 {
        self.angle
    }
}
