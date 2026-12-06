use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Instant,
};

use l_systems::{l_systems::l_system::render, models::request::Request};
use log::{debug, info};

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
        drop(id_guard); // Отпускаем блокировку перед запуском потока

        let ui_weak_clone = ui_weak.clone();
        let request_id_clone = request_id.clone();

        // 2. Запускаем тяжелую работу в фоновом потоке
        std::thread::spawn(move || {
            let start = Instant::now();
            // Вызываем логику и генерируем строку
            let response = render(&request);
            if response.is_err() {
                return;
            }
            let response = response.unwrap();
            debug!("Response = {:?}", response);
            info!("Response.segments count = {}", response.segments.len());

            let mut path_commands = String::with_capacity(response.segments.len() * 20);
            for s in response.segments.iter() {
                path_commands.push_str(&format!(
                    "M {:.2} {:.2} L {:.2} {:.2} ",
                    s.from.x, s.from.y, s.to.x, s.to.y
                ));
            }
            let expanded = response.expanded;

            // 3. Возвращаемся в UI-поток для обновления интерфейса
            let _ = slint::invoke_from_event_loop(move || {
                // Проверяем, не устарел ли этот запрос
                // (пользователь мог уже сдвинуть ползунок еще раз, пока мы считали)
                let id_guard = request_id_clone.lock().unwrap();
                if *id_guard != current_id {
                    return; // Отбрасываем устаревший результат
                }
                drop(id_guard);

                if let Some(ui) = ui_weak_clone.upgrade() {
                    ui.set_path_commands(path_commands.into());
                    ui.set_expanded_text(expanded.into());
                }
            });
            let elapsed = start.elapsed();
            info!("Prepare for draw by {elapsed:?}");
        });
    });

    ui.invoke_update_request();

    ui.run()
}
