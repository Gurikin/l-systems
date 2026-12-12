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
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    time::{Duration, Instant},
};

use l_systems::{
    l_systems::{
        l_system::render_async,
        render_context::{
            RenderContext, RenderStats,
            RenderMessage::{self, Bounds, Expanded, PathChunk, Stats},
            plan_lod,
        },
    },
    models::{
        path_chunk::PathChunk as VectorPathChunk, point::Point, request::Request,
        request::ViewParams, state::StateStruct,
    },
};
use log::{debug, info, trace};

slint::include_modules!();

/// Задержка после последнего события зума/пана, по истечении которой
/// выполняется перегенерация уровня детализации.
const VIEW_DEBOUNCE: Duration = Duration::from_millis(250);

/// Задержка перед построением сцены. Выбор пресета меняет несколько
/// свойств сразу (axiom, rules, angle, iterations), и без объединения
/// событий запускалось бы по одному построению на каждое свойство.
const UPDATE_DEBOUNCE: Duration = Duration::from_millis(200);

fn main() -> Result<(), slint::PlatformError> {
    #[cfg(feature = "dhat-heap")]
    let _profiler = dhat::Profiler::new_heap();

    log4rs::init_file("log4rs/log4rs.yaml", Default::default()).unwrap();
    info!("Start application L-Systems");

    unsafe { std::env::set_var("SLINT_BACKEND", "renderer-winit-software") }; //"software") }; //"winit-software") };//"femtovg-wgpu") };
    let ui = AppWindow::new()?;

    ui_logic(&ui);

    // Первый запрос запускаем после того, как Slint выполнит layout:
    // до этого canvas-w/h равны нулю и LOD нельзя посчитать корректно.
    let ui_weak = ui.as_weak();
    slint::Timer::single_shot(Duration::from_millis(50), move || {
        if let Some(ui) = ui_weak.upgrade() {
            let update_request_time = Instant::now();
            ui.invoke_update_request();
            let update_request_time_elapsed = update_request_time.elapsed();
            info!("Update Request Time {update_request_time_elapsed:?}");
        }
    });

    ui.invoke_set_light_theme();
    // slint::BackendSelector::new().require_d3d().select()?;

    ui.run()
}

fn ui_logic(windows: &AppWindow) {
    let ui_weak = windows.as_weak();
    let request_id = Arc::new(Mutex::new(0));
    // Сводка последней построенной сцены. `None` — рисунок ещё не построен
    // или параметры L-system изменились.
    let stats: Arc<Mutex<Option<RenderStats>>> = Arc::new(Mutex::new(None));

    // --- Debounce перестроения по изменению параметров L-system ---
    let (update_tx, update_rx) = mpsc::channel::<()>();
    {
        let stats = stats.clone();
        windows.on_update_request(move || {
            // Параметры изменились: прежние bounds/stride недействительны.
            *stats.lock().unwrap() = None;
            let _ = update_tx.send(());
        });
    }

    {
        let ui_weak = ui_weak.clone();
        let request_id = request_id.clone();
        let stats = stats.clone();
        std::thread::spawn(move || {
            while update_rx.recv().is_ok() {
                if !debounce(&update_rx, UPDATE_DEBOUNCE) {
                    return;
                }

                let ui_weak = ui_weak.clone();
                let request_id = request_id.clone();
                let stats = stats.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = ui_weak.upgrade() {
                        start_request(&ui, &request_id, &stats, false);
                    }
                });
            }
        });
    }

    // --- Debounce перегенерации по зуму/пану ---
    let (view_tx, view_rx) = mpsc::channel::<()>();
    windows.on_view_changed(move || {
        info!("view-changed event");
        let _ = view_tx.send(());
    });

    std::thread::spawn(move || {
        while view_rx.recv().is_ok() {
            if !debounce(&view_rx, VIEW_DEBOUNCE) {
                return;
            }
            info!("view debounce elapsed, scheduling regenerate");

            let ui_weak = ui_weak.clone();
            let request_id = request_id.clone();
            let stats = stats.clone();
            let res = slint::invoke_from_event_loop(move || {
                if let Some(ui) = ui_weak.upgrade() {
                    maybe_regenerate_for_view(&ui, &request_id, &stats);
                }
            });
            if let Err(e) = res {
                info!("invoke_from_event_loop failed: {e}");
            }
        }
    });
}

/// Ждёт, пока события в канале перестанут приходить.
///
/// Возвращает `false`, если канал закрыт (приложение завершается).
fn debounce(rx: &Receiver<()>, timeout: Duration) -> bool {
    loop {
        match rx.recv_timeout(timeout) {
            Ok(()) => continue,
            Err(RecvTimeoutError::Timeout) => return true,
            Err(RecvTimeoutError::Disconnected) => return false,
        }
    }
}

/// Запускает построение сцены.
///
/// `keep_view = false` — параметры L-system изменились, рисунок вписывается
/// в окно заново. `keep_view = true` — перегенерация только из-за изменения
/// уровня детализации: текущий зум/пан сохраняется.
fn start_request(
    ui: &AppWindow,
    request_id: &Arc<Mutex<i32>>,
    stats: &Arc<Mutex<Option<RenderStats>>>,
    keep_view: bool,
) {
    let rules = get_rules_from_ui(ui);
    let request = make_request(ui, rules);

    let ui_weak = ui.as_weak();
    let (current_id, ui_weak_clone, request_id_clone) = update_request_id(&ui_weak, request_id);

    if !keep_view {
        // Новый рисунок вписываем в окно заново.
        ui.set_auto_fit(true);
    }

    let stats_clone = stats.clone();
    std::thread::spawn(move || {
        let _ = ui_control_async(
            request,
            current_id,
            ui_weak_clone,
            request_id_clone,
            stats_clone,
        );
    });
}

/// Перегенерация по изменившемуся зуму/пану.
///
/// Если шаг прореживания не изменился, ничего не делает: уже отрисованный
/// вектор просто масштабируется силами Slint и остаётся чётким.
fn maybe_regenerate_for_view(
    ui: &AppWindow,
    request_id: &Arc<Mutex<i32>>,
    stats: &Arc<Mutex<Option<RenderStats>>>,
) {
    let snapshot_opt = *stats.lock().unwrap();
    let Some(snapshot) = snapshot_opt else {
        return;
    };

    // Рисунок без LOD просто масштабируется — перегенерация не нужна.
    if !snapshot.lod_active {
        return;
    }

    let view = read_view_params(ui);
    let plan = plan_lod(
        snapshot.total_segments,
        snapshot.bounds_w,
        snapshot.bounds_h,
        snapshot.norm_scale,
        &view,
    );

    // Перегенерация нужна, если изменился шаг прореживания либо видимая
    // область ушла за пределы уже нарисованной (culling).
    let stride_changed = plan.stride != snapshot.stride;
    let view_moved = if plan.view_rect.is_some() {
        let dx = (view.view_x1 - snapshot.view_x1).abs();
        let dy = (view.view_y1 - snapshot.view_y1).abs();
        dx > view.view_w * 0.4 || dy > view.view_h * 0.4
    } else {
        false
    };

    if !stride_changed && !view_moved {
        return;
    }

    info!(
        "View LOD: stride {} -> {} ({} segments), regenerate: stride_changed={stride_changed}, view_moved={view_moved}",
        snapshot.stride, plan.stride, snapshot.total_segments
    );
    start_request(ui, request_id, stats, true);
}

fn ui_control_async(
    request: Request,
    current_id: i32,
    ui_weak_ref: slint::Weak<AppWindow>,
    request_id_ref: Arc<Mutex<i32>>,
    stats_ref: Arc<Mutex<Option<RenderStats>>>,
) -> ControlFlow<()> {
    let start = Instant::now();

    let state = StateStruct::new(Point::new(0.0, 0.0), 90.0);
    let stack: VecDeque<StateStruct> = VecDeque::new();
    let builders = (0..=request.get_iterations())
        .map(|_| l_systems::models::path_chunk::SvgPathBuilder::new())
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
            norm_center_x: 0.0,
            norm_center_y: 0.0,
            norm_scale: 1.0,
            total_segments: 0,
            stride: 1,
            view_rect: None,
            view_pad: 0.0,
            drawn_segments: 0,
            truncated: false,
        };
        render_async(&request, &mut ctx);
    });

    let mut chunks: Vec<VectorPathChunk> = Vec::new();
    let mut bounds = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let mut expanded = String::new();
    let mut segments_count: usize = 0;
    let mut render_stats: Option<RenderStats> = None;

    let path_build_time = Instant::now();
    while let Ok(message) = rx.recv() {
        match message {
            Bounds(min_x, min_y, max_x, max_y) => {
                info!(
                    "Bounds: min_x: {min_x:?}\tmin_y: {min_y:?}\tmax_x: {max_x:?}\tmax_y: {max_y:?}"
                );
                bounds = (min_x, min_y, max_x, max_y);
            }
            PathChunk(chunk) => {
                info!(
                    "Depth: {}\tCommands len: {}",
                    chunk.depth,
                    chunk.commands.len()
                );
                chunks.push(chunk);
            }
            Stats(stats) => {
                render_stats = Some(stats);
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

    let total_segments = render_stats.map(|s| s.total_segments).unwrap_or(0);
    let stride = render_stats.map(|s| s.stride).unwrap_or(1);

    let ui_stream_time = Instant::now();
    let _ = slint::invoke_from_event_loop(move || {
        let id_guard = request_id_ref.lock().unwrap();
        if *id_guard != current_id {
            // ControlFlow::Break(-1);
            return;
        }
        drop(id_guard);

        if let Some(ui) = ui_weak_ref.upgrade() {
            if let Some(stats) = render_stats {
                *stats_ref.lock().unwrap() = Some(stats);
            }

            let layers: Vec<PathLayer> = chunks
                .into_iter()
                .map(|chunk| {
                    let (r, g, b, a) = segment_color(chunk.depth, chunk.max_depth);
                    PathLayer {
                        commands: chunk.commands.into(),
                        color: slint::Color::from_argb_u8(a, r, g, b),
                        stroke_width: segment_width(chunk.depth, chunk.max_depth),
                    }
                })
                .collect();

            let model = std::rc::Rc::new(slint::VecModel::from(layers));
            ui.set_layers(model.into());

            let (min_x, min_y, max_x, max_y) = bounds;
            ui.set_bounds_x(min_x);
            ui.set_bounds_y(min_y);
            ui.set_bounds_w((max_x - min_x).max(0.0001));
            ui.set_bounds_h((max_y - min_y).max(0.0001));
            ui.set_expanded_text(expanded.clone().into());

            if ui.get_auto_fit() {
                ui.invoke_fit_view();
            }
        }
    });
    let ui_stream_time_ellapsed = ui_stream_time.elapsed();
    debug!("UI Stream Time = {ui_stream_time_ellapsed:?}");

    let elapsed = start.elapsed();
    info!(
        "Prepare for draw {segments_count} of {total_segments} segments (stride {stride}) by {elapsed:?}"
    );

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

fn read_view_params(ui: &AppWindow) -> ViewParams {
    ViewParams {
        view_scale: ui.get_zoom_scale(),
        canvas_w: ui.get_canvas_w(),
        canvas_h: ui.get_canvas_h(),
        auto_fit: ui.get_auto_fit(),
        rotation_deg: ui.get_view_rotation_deg(),
        view_x1: ui.get_view_x1(),
        view_y1: ui.get_view_y1(),
        view_w: ui.get_view_w(),
        view_h: ui.get_view_h(),
    }
}

fn make_request(ui: &AppWindow, rules: HashMap<char, String>) -> Request {
    Request::new(
        ui.get_axiom_text().to_string(),
        rules,
        ui.get_iterations() as i32,
        ui.get_angle(),
        read_view_params(ui),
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

/// Вычисляет цвет в зависимости от глубины (от темно-зеленого к светло-зеленому).
/// Возвращает (r, g, b, a).
fn segment_color(depth: i32, max_depth: i32) -> (u8, u8, u8, u8) {
    if max_depth == 0 {
        return (20, 83, 45, 255);
    }
    let t = depth as f32 / max_depth as f32;

    let mix = |a: f32, b: f32| (a + (b - a) * t).round() as u8;
    let alpha = mix(200.0, 255.0);
    trace!("Depth = {depth:?};\tMaxDepth = {max_depth:?};\tAlpha = {alpha:?}");

    (
        mix(20.0, 74.0),  // red
        mix(83.0, 222.0), // green
        mix(45.0, 128.0), // blue
        alpha,            // alpha
    )
}

/// Вычисляет толщину линии в пикселях в зависимости от глубины.
/// Толщина задаётся в экранных пикселях и не зависит от зума,
/// поэтому линии остаются чёткими при любом приближении.
fn segment_width(depth: i32, max_depth: i32) -> f32 {
    if max_depth == 0 {
        return 4.8;
    }
    let t = depth as f32 / max_depth as f32;
    4.8 - 3.3 * t
}
