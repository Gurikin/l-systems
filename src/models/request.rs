use std::collections::HashMap;

/// Параметры текущего вида, необходимые для выбора уровня детализации (LOD).
///
/// `view_scale` — сколько экранных (логических) пикселей приходится на одну
/// единицу нормализованного рисунка. При `auto_fit = true` значение
/// `view_scale` игнорируется: масштаб вписывания вычисляется из `bounds`,
/// размера холста и угла поворота.
///
/// `view_x1/y1/w/h` — видимая область в нормализованных координатах рисунка.
/// Используется для отсечения невидимых сегментов (culling): при глубоком
/// зуме в кадр попадает малая часть рисунка, и рисовать остальное незачем.
#[derive(Debug, Clone, Copy)]
pub struct ViewParams {
    pub view_scale: f32,
    pub canvas_w: f32,
    pub canvas_h: f32,
    pub auto_fit: bool,
    pub rotation_deg: f32,
    pub view_x1: f32,
    pub view_y1: f32,
    pub view_w: f32,
    pub view_h: f32,
}

impl Default for ViewParams {
    fn default() -> Self {
        Self {
            view_scale: 1.0,
            canvas_w: 1.0,
            canvas_h: 1.0,
            auto_fit: true,
            rotation_deg: 0.0,
            view_x1: -0.5,
            view_y1: -0.5,
            view_w: 1.0,
            view_h: 1.0,
        }
    }
}

#[derive(Debug)]
pub struct Request {
    axiom: String,
    rules: HashMap<char, String>,
    iterations: i32,
    angle: f32,
    view: ViewParams,
}

impl Request {
    pub fn new(
        axiom: String,
        rules: HashMap<char, String>,
        iterations: i32,
        angle: f32,
        view: ViewParams,
    ) -> Self {
        Self {
            axiom,
            rules,
            iterations,
            angle,
            view,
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

    pub fn get_view(&self) -> ViewParams {
        self.view
    }
}
