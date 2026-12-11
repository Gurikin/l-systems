use std::{collections::HashMap, io, time::Instant};

use log::trace;

use crate::{
    l_systems::render_context::{
        RenderContext,
        RenderMessage::{Bounds, Expanded, PathChunk as PathChunkMessage},
    },
    models::{
        path_chunk::{PathChunk, SvgPathBuilder},
        point::*,
        request::Request,
        state::*,
    },
};

const MAX_EXPAND_LENGTH: usize = 1000;
const PATH_CHUNK_SIZE: usize = 500_000;

pub trait State {
    fn forward(&self) -> StateStruct;
    fn turn(&self, degrees: f32) -> StateStruct;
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

pub fn render_async(request: &Request, ctx: &mut RenderContext) {
    let start_render = Instant::now();

    let axiom = request.get_axiom();
    let curr_iter = 0;
    let max_iter = request.get_iterations() as usize;
    let rules = request.get_rules();
    for c in axiom.chars() {
        expand_async(c, curr_iter, max_iter, &rules, ctx);
    }

    ctx.setup_normalization();

    // После инверсии Y нормализованные min/max могут поменяться местами.
    let (x1, y1) = ctx.normalize(&Point::new(ctx.min_x, ctx.min_y));
    let (x2, y2) = ctx.normalize(&Point::new(ctx.max_x, ctx.max_y));
    let _ = ctx
        .sender
        .send(Bounds(x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)));

    ctx.state = StateStruct::new(Point::new(0.0, 0.0), 90.0);
    ctx.stack.clear();

    for c in axiom.chars() {
        let _ = interpret_async(c, curr_iter, max_iter, &rules, ctx);
    }

    for (depth, pb) in ctx.builders.iter_mut().enumerate() {
        if let Some(commands) = pb.finish() {
            let _ = ctx
                .sender
                .send(PathChunkMessage(PathChunk::new(
                    depth as i32,
                    ctx.max_depth,
                    commands,
                )));
        }
    }

    let _ = ctx
        .sender
        .send(Expanded(ctx.expanded.clone(), ctx.segments_count));

    let ellapsed_render = start_render.elapsed();
    trace!("Render time = {ellapsed_render:?}");
}

fn expand_async(
    c: char,
    curr_iteration: usize,
    max_iterations: usize,
    rules: &HashMap<char, String>,
    ctx: &mut RenderContext,
) {
    if curr_iteration == max_iterations {
        if ctx.expanded.len() < MAX_EXPAND_LENGTH {
            ctx.expanded.push(c);
        }

        match c {
            'F' | 'G' => {
                let next = ctx.state.forward();
                let depth = ctx.stack.len();
                // Обновляем границы
                ctx.update_bbox(ctx.state.point.x, ctx.state.point.y, depth as i32);
                ctx.update_bbox(next.point.x, next.point.y, depth as i32);

                ctx.state = next;
            }
            '+' => ctx.state = ctx.state.turn(ctx.angle),
            '-' => ctx.state = ctx.state.turn(-ctx.angle),
            '[' => ctx.stack.push_back(ctx.state.clone()),
            ']' => {
                if let Some(s) = ctx.stack.pop_back() {
                    ctx.state = s;
                }
            }
            _ => {}
        }
        trace!("State: {:?}", ctx.state);
    } else {
        if let Some(path) = rules.get(&c) {
            for req_ch in path.chars() {
                expand_async(req_ch, curr_iteration + 1, max_iterations, rules, ctx);
            }
        } else {
            expand_async(c, curr_iteration + 1, max_iterations, rules, ctx);
        };
    }
}

fn interpret_async(
    curr_ch: char,
    curr_iteration: usize,
    max_iterations: usize,
    rules: &HashMap<char, String>,
    ctx: &mut RenderContext,
) -> Result<(), Vec<io::Error>> {
    let mut errors: Vec<io::Error> = vec![];
    if curr_iteration == max_iterations {
        match curr_ch {
            'F' | 'G' => {
                let next = ctx.state.forward();
                let depth = ctx.stack.len();
                for _ in ctx.builders.len()..=depth {
                    ctx.builders.push(SvgPathBuilder::new());
                }

                let (x0, y0) = ctx.normalize(&ctx.state.point);
                let (x1, y1) = ctx.normalize(&next.point);

                let chunk = {
                    let pb = &mut ctx.builders[depth];
                    pb.move_to(x0, y0);
                    pb.line_to(x1, y1);
                    if pb.len() >= PATH_CHUNK_SIZE {
                        pb.finish()
                    } else {
                        None
                    }
                };

                if let Some(commands) = chunk {
                    let _ = ctx
                        .sender
                        .send(PathChunkMessage(PathChunk::new(
                            depth as i32,
                            ctx.max_depth,
                            commands,
                        )));
                }

                ctx.segments_count += 1;
                ctx.state = next;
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
        if let Some(path) = rules.get(&curr_ch) {
            for req_ch in path.chars() {
                let _ = interpret_async(req_ch, curr_iteration + 1, max_iterations, rules, ctx);
            }
        } else {
            let _ = interpret_async(curr_ch, curr_iteration + 1, max_iterations, rules, ctx);
        };
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}
