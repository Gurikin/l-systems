// #![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    collections::HashMap, ops::ControlFlow, sync::{Arc, Mutex}, time::Instant,
};

use l_systems::{l_systems::l_system::render, models::request::Request};
use log::{debug, info, trace};

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    log4rs::init_file("log4rs/log4rs.yaml", Default::default()).unwrap();
    info!("Start application L-Systems");
    let ui = AppWindow::new()?;

    ui_logic(&ui);

    let update_request_time = Instant::now();
    ui.invoke_update_request();
    let update_request_time_elapsed = update_request_time.elapsed();
    info!("Update Request Time {update_request_time_elapsed:?}");

    ui.invoke_set_light_theme();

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
        if let ControlFlow::Break(_) = ui_control(request, current_id, ui_weak_clone, request_id_clone) {
            return;
        }
    });
}

fn ui_control(request: Request, current_id: i32, ui_weak_clone: slint::Weak<AppWindow>, request_id_clone: Arc<Mutex<i32>>) -> ControlFlow<()> {
    let start = Instant::now();
    let response = render(&request);
    if response.is_err() {
        return ControlFlow::Break(());
    }
    let response = response.unwrap();
    trace!("Response = {:?}", response);
    info!("Response.segments count = {}", response.segments.len());

    // Create image canvas
    let start_pixel_buffer = Instant::now();
    let width = 2000u32;
    let height = 2000u32;
    let mut pixel_buffer =
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(width, height);
    let mut pixmap =
        tiny_skia::PixmapMut::from_bytes(pixel_buffer.make_mut_bytes(), width, height)
            .unwrap();
    pixmap.fill(tiny_skia::Color::TRANSPARENT);
    let ellapsed_pixel_buffer = start_pixel_buffer.elapsed();
    debug!("Pixel filling time = {ellapsed_pixel_buffer:?}");
    
    // Calc scale for image
    let scale_calc_time = Instant::now();
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;
    for s in response.segments.iter() {
        let x1 = s.from.x as f32;
        let y1 = s.from.y as f32;
        let x2 = s.to.x as f32;
        let y2 = s.to.y as f32;

        min_x = min_x.min(x1).min(x2);
        min_y = min_y.min(y1).min(y2);
        max_x = max_x.max(x1).max(x2);
        max_y = max_y.max(y1).max(y2);
    }
    let w = (max_x - min_x).max(0.001);
    let h = (max_y - min_y).max(0.001);
    let margin = 20.0;
    let avail_w = width as f32 - margin * 2.0;
    let avail_h = height as f32 - margin * 2.0;
    let scale = (avail_w / w).min(avail_h / h);
    let cx = width as f32 / 2.0;
    let cy = height as f32 / 2.0;
    let bx = min_x + w / 2.0;
    let by = min_y + h / 2.0;
    let transform = tiny_skia::Transform::from_row(
        scale,
        0.0,
        0.0,
        -scale,
        -bx * scale + cx,
        by * scale + cy,
    );
    let scale_calc_time_ellapsed = scale_calc_time.elapsed();
    debug!("Scale calc time = {scale_calc_time_ellapsed:?}");

    // Build path for image
    let path_build_time = Instant::now();
    let max_depth = response.segments.iter().map(|s| s.depth).max().unwrap_or(0);
    let mut path_builders: Vec<tiny_skia::PathBuilder> = (0..=max_depth)
        .map(|_| tiny_skia::PathBuilder::new())
        .collect();
    for s in response.segments.iter() {
        // Проверка на всякий случай, чтобы не выйти за границы массива
        if s.depth >= 0 && s.depth <= max_depth {
            let pb = &mut path_builders[s.depth as usize];
            pb.move_to(s.from.x as f32, s.from.y as f32);
            pb.line_to(s.to.x as f32, s.to.y as f32);
        }
    }
    for (depth, pb) in path_builders.into_iter().enumerate() {
        if let Some(path) = pb.finish() {
            let mut paint = tiny_skia::Paint::default();
            paint.set_color(segment_color(depth as i32, max_depth));

            // Для толстых линий сглаживание работает отлично
            // Для очень тонких (width < 1.0) его можно отключить для экономии времени
            paint.anti_alias = true;

            let width = segment_width(depth as i32, max_depth);
            let stroke = tiny_skia::Stroke {
                width,
                line_cap: tiny_skia::LineCap::Round, // Скругляем концы для красоты
                line_join: tiny_skia::LineJoin::Round, // Скругляем изломы
                ..Default::default()
            };

            pixmap.stroke_path(&path, &paint, &stroke, transform, None);
        }
    }
    let path_builder_time_ellapsed = path_build_time.elapsed();
    debug!("Path Build time = {path_builder_time_ellapsed:?}");
    let ui_stream_time = Instant::now();
    let expanded = response.expanded;
    let _ = slint::invoke_from_event_loop(move || {
        let id_guard = request_id_clone.lock().unwrap();
        if *id_guard != current_id {
            // ControlFlow::Break(-1);
            return;
        }
        drop(id_guard);

        if let Some(ui) = ui_weak_clone.upgrade() {
            let image = slint::Image::from_rgba8(pixel_buffer);
            ui.set_canvas_image(image);
            ui.set_expanded_text(expanded.into());
        }
    });
    let ui_stream_time_ellapsed = ui_stream_time.elapsed();
    debug!("UI Stream Time = {ui_stream_time_ellapsed:?}");
    let elapsed = start.elapsed();
    info!("Prepare for draw by {elapsed:?}");


    // --- СОЗДАНИЕ ИЗОБРАЖЕНИЯ ---



    // 1. Вычисляем Bounding Box (границы рисунка) за один проход


    // Защита от деления на ноль (если нарисована только одна точка)

    // 2. Вычисляем масштаб и смещение (с отступами)

    // Находим коэффициент масштабирования, чтобы рисунок поместился целиком
    // let scale = 1.0;


    // Создаем матрицу трансформации (масштабирование + центрирование + инверсия оси Y)
    // В L-системах ось Y обычно идет вверх, а в картинках — вниз, поэтому sy = -scale

    // 3. Отрисовка (Один PathBuilder для всех линий!)


    // 2. Создаем отдельный PathBuilder для каждого уровня глубины

    // 3. Группируем сегменты по глубине

    // 4. Отрисовываем каждый уровень с его цветом и толщиной


    // 4. Передача в UI-поток


    ControlFlow::Continue(())
}

fn update_request_id(ui_weak: &slint::Weak<AppWindow>, request_id: &Arc<Mutex<i32>>) -> (i32, slint::Weak<AppWindow>, Arc<Mutex<i32>>) {
    // Увеличиваем ID запроса, чтобы отслеживать актуальность
    let mut id_guard = request_id.lock().unwrap();
    *id_guard += 1;
    let current_id = *id_guard;
    drop(id_guard);

    let ui_weak_clone = ui_weak.clone();
    let request_id_clone = request_id.clone();
    (current_id, ui_weak_clone, request_id_clone)
}

fn make_request(ui: AppWindow, rules: HashMap<char, String>) -> Request {
    // 2. Формируем Request
    let request = Request::new(
        ui.get_axiom_text().to_string(),
        rules,
        ui.get_iterations() as i32,
        ui.get_angle() as f64,
    );
    request
}

fn get_rules_from_ui(ui: &AppWindow) -> HashMap<char, String> {
    // 1. Собираем правила из текстовых полей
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
    let alpha = mix(255.0, 100.0);
    trace!("Depth = {depth:?};\tMaxDepth = {max_depth:?};\tAlpha = {alpha:?}");

    tiny_skia::Color::from_rgba8(
        mix(20.0, 74.0), //red
        mix(83.0, 222.0), //green
        mix(45.0, 128.0), //blue
        alpha, //alpha
    )
}

/// Вычисляет толщину линии в зависимости от глубины (от 0.3 до 0.05)
fn segment_width(depth: i32, max_depth: i32) -> f32 {
    if max_depth == 0 {
        return 0.1;
    }
    let t = depth as f32 / max_depth as f32;
    0.45 - 0.37125 * t
}
