// #![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Instant,
};

use l_systems::{l_systems::l_system::render, models::request::Request};
use log::{debug, info, trace};

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    log4rs::init_file("log4rs/log4rs.yaml", Default::default()).unwrap();
    info!("Start application L-Systems");
    let ui = AppWindow::new()?;
    let ui_weak = ui.as_weak();

    let request_id = Arc::new(Mutex::new(0));

    ui.on_update_request(move || {
        let ui = ui_weak.unwrap();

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

        // 2. Формируем Request
        let request = Request::new(
            ui.get_axiom_text().to_string(),
            rules,
            ui.get_iterations() as i32,
            ui.get_angle() as f64,
        );

        // Увеличиваем ID запроса, чтобы отслеживать актуальность
        let mut id_guard = request_id.lock().unwrap();
        *id_guard += 1;
        let current_id = *id_guard;
        drop(id_guard);

        let ui_weak_clone = ui_weak.clone();
        let request_id_clone = request_id.clone();

        // 3. Запускаем тяжелую работу в фоновом потоке
        std::thread::spawn(move || {
            let start = Instant::now();
            
            let response = render(&request);
            if response.is_err() {
                return;
            }
            let response = response.unwrap();
            trace!("Response = {:?}", response);
            info!("Response.segments count = {}", response.segments.len());

            // --- СОЗДАНИЕ ИЗОБРАЖЕНИЯ ---
            let width = 1000u32;
            let height = 1000u32;
            
            let start_pixel_buffer = Instant::now();
            let mut pixel_buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(width, height);
            let mut pixmap = tiny_skia::PixmapMut::from_bytes(
                pixel_buffer.make_mut_bytes(),
                width,
                height,
            ).unwrap();

            pixmap.fill(tiny_skia::Color::TRANSPARENT);
            let ellapsed_pixel_buffer = start_pixel_buffer.elapsed();
            debug!("Pixel filling time = {ellapsed_pixel_buffer:?}");

            // 1. Вычисляем Bounding Box (границы рисунка) за один проход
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

            // Защита от деления на ноль (если нарисована только одна точка)
            let w = (max_x - min_x).max(0.001);
            let h = (max_y - min_y).max(0.001);
            
            // 2. Вычисляем масштаб и смещение (с отступами)
            let margin = 20.0;
            let avail_w = width as f32 - margin * 2.0;
            let avail_h = height as f32 - margin * 2.0;
            
            // Находим коэффициент масштабирования, чтобы рисунок поместился целиком
            let scale = (avail_w / w).min(avail_h / h);
            // let scale = 1.0;
            
            let cx = width as f32 / 2.0;
            let cy = height as f32 / 2.0;
            let bx = min_x + w / 2.0;
            let by = min_y + h / 2.0;

            // Создаем матрицу трансформации (масштабирование + центрирование + инверсия оси Y)
            // В L-системах ось Y обычно идет вверх, а в картинках — вниз, поэтому sy = -scale
            let transform = tiny_skia::Transform::from_row(
                scale, 0.0,
                0.0, -scale,
                -bx * scale + cx, 
                by * scale + cy
            );
            let scale_calc_time_ellapsed = scale_calc_time.elapsed();
            debug!("Scale calc time = {scale_calc_time_ellapsed:?}");

            // 3. Отрисовка (Один PathBuilder для всех линий!)
            let mut paint = tiny_skia::Paint::default();
            paint.set_color_rgba8(255, 255, 255, 255); 
            paint.anti_alias = true; 

            let stroke = tiny_skia::Stroke {
                width: 0.0,
                ..Default::default()
            };

            let path_build_time = Instant::now();

            let mut path_builder = tiny_skia::PathBuilder::new();
            for s in response.segments.iter() {
                // Координаты передаем как есть, трансформация сделает всё сама
                path_builder.move_to(s.from.x as f32, s.from.y as f32);
                path_builder.line_to(s.to.x as f32, s.to.y as f32);
            }

            // Рисуем все линии одной командой с применением трансформации
            if let Some(path) = path_builder.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, transform, None);
            }
            let path_builder_time_ellapsed = path_build_time.elapsed();
            debug!("Path Build time = {path_builder_time_ellapsed:?}");

            // 4. Передача в UI-поток
            let ui_stream_time = Instant::now();
            let expanded = response.expanded;

            let _ = slint::invoke_from_event_loop(move || {
                let id_guard = request_id_clone.lock().unwrap();
                if *id_guard != current_id {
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
        });
    });

    let update_request_time = Instant::now();
    ui.invoke_update_request();
    let update_request_time_elapsed = update_request_time.elapsed();
    info!("Update Request Time {update_request_time_elapsed:?}");

    ui.run()
}
