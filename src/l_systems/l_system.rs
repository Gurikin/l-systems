use std::{collections::HashMap, io, time::Instant};

use log::trace;

use crate::{
    l_systems::render_context::RenderContext,
    models::{point::*, request::Request, state::*},
};

const MAX_EXPAND_LENGTH: usize = 1000;

pub trait State {
    fn forward(&self) -> StateStruct;
    fn turn(&self, degrees: f32) -> StateStruct;
    fn point(&self) -> Point;
}

impl State for StateStruct {
    fn forward(&self) -> StateStruct {
        let radians = self.heading.to_radians();
        let x = self.point.x + radians.cos() as f32;
        let y = self.point.y + radians.sin() as f32;
        trace!("New Point: {},{}", x, y);
        StateStruct::new(Point::new(x, y), self.heading)
    }

    fn turn(&self, degrees: f32) -> StateStruct {
        StateStruct::new(
            Point::new(self.point.x, self.point.y),
            self.heading + degrees,
        )
    }

    fn point(&self) -> Point {
        Point::new(self.point.x, self.point.y)
    }
}

pub fn render_with_context(request: &Request, ctx: &mut RenderContext) {
    let start_render = Instant::now();

    let _ = expand_with_context(request, ctx);

    let ellapsed_render = start_render.elapsed();
    trace!("Render time = {ellapsed_render:?}");
}

fn expand_with_context(request: &Request, ctx: &mut RenderContext) -> Result<(), Vec<io::Error>> {
    let axiom = request.get_axiom();
    let rules = request.get_rules();
    let max_iter = request.get_iterations() as usize;
    let curr_iter = 0;
    let mut errors: Vec<io::Error> = vec![];
    for c in axiom.chars() {
        if let Err(mut res) = interpret_with_context(&c, curr_iter, max_iter, &rules, ctx) {
            errors.append(&mut res);
        }
    }
    for (depth, pb) in ctx.builders.iter_mut().enumerate() {
        if let Some(path) = pb.clone().finish() {
            ctx.paths[depth].push(path);
            pb.clear();
        }
    }
    if !errors.is_empty() {
        Err(errors)
    } else {
        Ok(())
    }
}

fn interpret_with_context(
    curr_ch: &char,
    curr_iteration: usize,
    max_iterations: usize,
    rules: &HashMap<char, String>,
    ctx: &mut RenderContext,
) -> Result<(), Vec<io::Error>> {
    let mut errors: Vec<io::Error> = vec![];
    if curr_iteration == max_iterations {
        if ctx.expanded.len() < MAX_EXPAND_LENGTH {
            ctx.expanded.push(*curr_ch);
        }

        match curr_ch {
            'F' | 'G' => {
                let next = ctx.state.forward();
                let depth = ctx.stack.len();
                for _ in ctx.builders.len()..=depth {
                    ctx.builders.push(tiny_skia::PathBuilder::new());
                    ctx.paths.push(vec![]);
                }
                ctx.update_bbox(ctx.state.point.x, ctx.state.point.y, ctx.stack.len() as i32);
                ctx.update_bbox(next.point.x, next.point.y, ctx.stack.len() as i32);
                let pb = &mut ctx.builders[depth];
                pb.move_to(ctx.state.point.x as f32, ctx.state.point.y as f32);
                pb.line_to(next.point.x as f32, next.point.y as f32);
                ctx.segments_count += 1;
                ctx.state = next;
                if pb.len() >= 200000 {
                    if let Some(path) = pb.clone().finish() {
                        ctx.paths[depth].push(path);
                    }
                    pb.clear();
                }
            }
            '+' => ctx.state = ctx.state.turn(ctx.angle),
            '-' => ctx.state = ctx.state.turn(-ctx.angle),
            '[' => ctx.stack.push_back(ctx.state.clone()),
            ']' => {
                if ctx.stack.is_empty() {
                    errors.push(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Unbalanced ']': no matching '['",
                    ));
                }
                ctx.state = ctx.stack.pop_back().unwrap();
            }
            _ => {}
        }
        trace!("State: {:?}", ctx.state);
    } else {
        if let Some(path) = rules.get(curr_ch) {
            for req_ch in path.chars() {
                let _ =
                    interpret_with_context(&req_ch, curr_iteration + 1, max_iterations, rules, ctx);
            }
        } else {
            let _ = interpret_with_context(curr_ch, curr_iteration + 1, max_iterations, rules, ctx);
        };
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}
