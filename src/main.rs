#[cfg(not(feature = "dhat-heap"))]
use mimalloc::MiMalloc;
#[cfg(not(feature = "dhat-heap"))]
#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

// #![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[cfg(feature = "dhat-heap")]
#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

use std::{
    collections::{HashMap, VecDeque},
    ops::ControlFlow,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    time::Instant,
};

use l_systems::{
    l_systems::{
        l_system::render_async,
        render_context::{
            RenderContext,
            RenderMessage::{self, Bounds, Expanded, ImageChunk},
        },
    },
    models::{point::Point, request::Request, state::StateStruct},
};
use log::{debug, info, trace};
use tiny_skia::{LineCap, LineJoin, Paint, PathBuilder, Stroke, Transform};

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    #[cfg(feature = "dhat-heap")]
    let _profiler = dhat::Profiler::new_heap();

    log4rs::init_file("log4rs/log4rs.yaml", Default::default()).unwrap();
    info!("Start application L-Systems");

    unsafe { std::env::set_var("SLINT_BACKEND", "femtovg-wgpu") }; //"software") }; //"winit-software") };//"femtovg-wgpu") };
    let ui = AppWindow::new()?;

    ui_logic(&ui);

    let update_request_time = Instant::now();
    ui.invoke_update_request();
    let update_request_time_elapsed = update_request_time.elapsed();
    info!("Update Request Time {update_request_time_elapsed:?}");

    ui.invoke_set_light_theme();
    // slint::BackendSelector::new().require_d3d().select()?;

    ui.run()
}

fn ui_logic(windows: &AppWindow) {
    let ui_weak = windows.as_weak();

    let request_id = Arc::new(Mutex::new(0));

    windows.on_update_request(move || {
        update_request(&ui_weak, &request_id);
    });
}

fn update_request(ui_weak: &slint::Weak<AppWindow>, request_id: &Arc<Mutex<i32>>) {
    let ui = ui_weak.unwrap();

    let rules = get_rules_from_ui(&ui);

    let request = make_request(ui, rules);

    let (current_id, ui_weak_clone, request_id_clone) = update_request_id(ui_weak, request_id);

    std::thread::spawn(move || {
        let _ = ui_control_async(request, current_id, ui_weak_clone, request_id_clone);
    });
}

fn ui_control_async(
    request: Request,
    current_id: i32,
    ui_weak_ref: slint::Weak<AppWindow>,
    request_id_ref: Arc<Mutex<i32>>,
) -> ControlFlow<()> {
    let start = Instant::now();

    let state = StateStruct::new(Point::new(0.0, 0.0), 90.0);
    let stack: VecDeque<StateStruct> = VecDeque::new();
    let builders: Vec<PathBuilder> = (0..=request.get_iterations())
        .map(|_| PathBuilder::new())
        .collect();
    let (tx, rx): (Sender<RenderMessage>, Receiver<RenderMessage>) = mpsc::channel();

    std::thread::spawn(move || {
        let mut ctx = RenderContext {
            angle: request.get_angle(),
            state,
            stack,
            builders,
            expanded: String::new(),
            sender: tx,
            min_x: f32::MAX,
            min_y: f32::MAX,
            max_x: f32::MIN,
            max_y: f32::MIN,
            max_depth: 0,
            segments_count: 0,
        };
        render_async(&request, &mut ctx);
    });

    // Create image canvas
    let start_pixel_buffer = Instant::now();
    let image_width = 2048u32;
    let image_height = 2048u32;
    let mut pixel_buffer =
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(image_width, image_height);
    let mut pixmap =
        tiny_skia::PixmapMut::from_bytes(pixel_buffer.make_mut_bytes(), image_width, image_height)
            .unwrap();
    pixmap.fill(tiny_skia::Color::TRANSPARENT);
    let ellapsed_pixel_buffer = start_pixel_buffer.elapsed();
    debug!("Pixel filling time = {ellapsed_pixel_buffer:?}");

    let mut transform = Transform::identity();
    let mut expanded = String::new();
    let mut segments_count: usize = 0;

    let path_build_time = Instant::now();
    while let Ok(message) = rx.recv() {
        // info!("Message type: {message:?}");
        match message {
            Bounds(min_x, min_y, max_x, max_y) => {
                info!(
                    "Bounds: min_x: {min_x:?}\tmin_y: {min_y:?}\tmax_x: {max_x:?}\tmax_y: {max_y:?}"
                );
                let w = (max_x - min_x).max(0.001);
                let h = (max_y - min_y).max(0.001);
                let margin = 20.0;
                let avail_w = image_width as f32 - margin * 2.0;
                let avail_h = image_height as f32 - margin * 2.0;
                let scale = (avail_w / w).min(avail_h / h);
                let cx = image_width as f32 / 2.0;
                let cy = image_height as f32 / 2.0;
                let bx = min_x + w / 2.0;
                let by = min_y + h / 2.0;
                transform =
                    Transform::from_row(scale, 0.0, 0.0, -scale, -bx * scale + cx, by * scale + cy);
                info!("Transform: {transform:?}");
            }
            ImageChunk(depth, max_depth, path) => {
                info!("Depth: {depth:?}\tPath.len: {:?}", path.len());
                let mut paint = Paint::default();
                paint.blend_mode = tiny_skia::BlendMode::Color;
                paint.set_color(segment_color(depth, max_depth));
                paint.anti_alias = true;
                paint.force_hq_pipeline = false;

                let width = segment_width(depth, max_depth);
                let stroke = Stroke {
                    width,
                    line_cap: LineCap::Round, // Скругляем концы для красоты
                    line_join: LineJoin::Round, // Скругляем изломы
                    ..Default::default()
                };

                pixmap.stroke_path(&path, &paint, &stroke, transform, None);
                path.clear();
            }
            Expanded(exp_str, seg_cnt) => {
                expanded = exp_str;
                segments_count = seg_cnt;
                break;
            }
        }
    }
    let path_builder_time_ellapsed = path_build_time.elapsed();
    debug!("Path Build time = {path_builder_time_ellapsed:?}");

    let ui_stream_time = Instant::now();
    let _ = slint::invoke_from_event_loop(move || {
        let id_guard = request_id_ref.lock().unwrap();
        if *id_guard != current_id {
            // ControlFlow::Break(-1);
            return;
        }
        drop(id_guard);

        if let Some(ui) = ui_weak_ref.upgrade() {
            let image = slint::Image::from_rgba8(pixel_buffer);
            ui.set_canvas_image(image);
            ui.set_expanded_text(expanded.clone().into());
        }
    });
    let ui_stream_time_ellapsed = ui_stream_time.elapsed();
    debug!("UI Stream Time = {ui_stream_time_ellapsed:?}");

    let elapsed = start.elapsed();
    info!("Prepare for draw {segments_count:?} segmenst by {elapsed:?}");

    ControlFlow::Continue(())
}

fn update_request_id(
    ui_weak: &slint::Weak<AppWindow>,
    request_id: &Arc<Mutex<i32>>,
) -> (i32, slint::Weak<AppWindow>, Arc<Mutex<i32>>) {
    let mut id_guard = request_id.lock().unwrap();
    *id_guard += 1;
    let current_id = *id_guard;
    drop(id_guard);

    let ui_weak_clone = ui_weak.clone();
    let request_id_clone = request_id.clone();
    (current_id, ui_weak_clone, request_id_clone)
}

fn make_request(ui: AppWindow, rules: HashMap<char, String>) -> Request {
    Request::new(
        ui.get_axiom_text().to_string(),
        rules,
        ui.get_iterations() as i32,
        ui.get_angle(),
    )
}

fn get_rules_from_ui(ui: &AppWindow) -> HashMap<char, String> {
    let mut rules = HashMap::new();
    let r1f = ui.get_rule1_from().to_string();
    if !r1f.is_empty() {
        rules.insert(r1f.chars().next().unwrap(), ui.get_rule1_to().to_string());
    }

    let r2f = ui.get_rule2_from().to_string();
    if !r2f.is_empty() {
        rules.insert(r2f.chars().next().unwrap(), ui.get_rule2_to().to_string());
    }

    let r3f = ui.get_rule3_from().to_string();
    if !r3f.is_empty() {
        rules.insert(r3f.chars().next().unwrap(), ui.get_rule3_to().to_string());
    }
    rules
}

/// Вычисляет цвет в зависимости от глубины (от темно-зеленого к светло-зеленому)
fn segment_color(depth: i32, max_depth: i32) -> tiny_skia::Color {
    if max_depth == 0 {
        return tiny_skia::Color::from_rgba8(20, 83, 45, 255);
    }
    let t = depth as f32 / max_depth as f32;

    let mix = |a: f32, b: f32| (a + (b - a) * t).round() as u8;
    let alpha = mix(200.0, 255.0);
    trace!("Depth = {depth:?};\tMaxDepth = {max_depth:?};\tAlpha = {alpha:?}");

    tiny_skia::Color::from_rgba8(
        mix(20.0, 74.0),  //red
        mix(83.0, 222.0), //green
        mix(45.0, 128.0), //blue
        alpha,            //alpha
    )
}

/// Вычисляет толщину линии в зависимости от глубины (от 0.1 до 0.45)
fn segment_width(depth: i32, max_depth: i32) -> f32 {
    if max_depth == 0 {
        return 0.0;
    }
    let t = depth as f32 / max_depth as f32;
    0.6 - 0.3 * t
}
/* fn segment_width(depth: i32, max_depth: i32) -> f32 {
    if max_depth == 0 {
        return 0.1;
    }
    let t = depth as f32 / max_depth as f32;
    0.45 - 0.37125 * t
}
 */
