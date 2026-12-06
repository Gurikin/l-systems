use std::collections::HashMap;

#[derive(Debug)]
pub struct Request {
    axiom: String,
    rules: HashMap<char, String>,
    iterations: i32,
    angle: f64,
}

impl Request {
    pub fn new(axiom: String, rules: HashMap<char, String>, iterations: i32, angle: f64) -> Self {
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

    pub fn get_angle(&self) -> f64 {
        self.angle
    }
}
