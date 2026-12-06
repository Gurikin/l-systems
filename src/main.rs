use std::collections::HashMap;

use l_systems::{l_systems::l_system::render, models::request::Request};
use log::info;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    log4rs::init_file("log4rs/log4rs.yaml", Default::default()).unwrap();
    info!("Start application L-Systems");
    let ui = AppWindow::new()?;
    let ui_weak = ui.as_weak();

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
            ui.get_iterations(),
            ui.get_angle() as f64,
        );

        // 3. Вызываем логику
        let response = render(&request);
        if response.is_err() {
            return;
        }
        let response = response.unwrap();
        info!("Response = {:?}", response);

        // 4. Конвертируем Segment в Line для Slint
        let lines: Vec<Line> = response
            .segments
            .iter()
            .map(|s| Line {
                x1: s.from.x as f32,
                y1: s.from.y as f32,
                x2: s.to.x as f32,
                y2: s.to.y as f32,
                depth: s.depth,
            })
            .collect();

        // 5. Обновляем UI
        ui.set_expanded_text(response.expanded.as_str().into());
        ui.set_lines(slint::ModelRc::new(slint::VecModel::from(lines)));
    });

    // Вызываем первоначальный рендер при старте
    ui.invoke_update_request();

    ui.run()
}
