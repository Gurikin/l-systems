use std::{collections::VecDeque, sync::mpsc::Sender};

use crate::models::{
    path_chunk::{PathChunk, SvgPathBuilder},
    point::Point,
    state::StateStruct,
};

#[derive(Debug)]
pub struct RenderContext {
    pub angle: f32,
    pub state: StateStruct,
    pub stack: VecDeque<StateStruct>,
    pub builders: Vec<SvgPathBuilder>,
    pub expanded: String,
    pub segments_count: usize,
    pub sender: Sender<RenderMessage>,

    // Bounds for image
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
    pub max_depth: i32,

    // Нормализация координат в диапазон около [-0.5, 0.5]
    pub norm_center_x: f32,
    pub norm_center_y: f32,
    pub norm_scale: f32,
}

impl RenderContext {
    // Update bounds for image
    pub fn update_bbox(&mut self, x: f32, y: f32, depth: i32) {
        self.min_x = self.min_x.min(x);
        self.min_y = self.min_y.min(y);
        self.max_x = self.max_x.max(x);
        self.max_y = self.max_y.max(y);
        self.max_depth = self.max_depth.max(depth);
    }

    /// Вычисляет параметры нормализации по накопленным границам.
    /// Нормализация уменьшает координаты и повышает точность f32 при глубоком зуме.
    pub fn setup_normalization(&mut self) {
        if self.min_x > self.max_x || self.min_y > self.max_y {
            // Пустой рисунок — задаём безопасные границы по умолчанию.
            self.min_x = -0.5;
            self.min_y = -0.5;
            self.max_x = 0.5;
            self.max_y = 0.5;
        }

        let width = (self.max_x - self.min_x).max(f32::EPSILON);
        let height = (self.max_y - self.min_y).max(f32::EPSILON);
        let size = width.max(height);

        self.norm_center_x = self.min_x + width / 2.0;
        self.norm_center_y = self.min_y + height / 2.0;
        self.norm_scale = 1.0 / size;
    }

    /// Переводит мировую точку в нормализованные координаты.
    /// Ось Y инвертируется, как было в растровом рендере:
    /// в экранных координатах Y растёт вниз, а в L-system — вверх.
    pub fn normalize(&self, point: &Point) -> (f32, f32) {
        (
            (point.x - self.norm_center_x) * self.norm_scale,
            -(point.y - self.norm_center_y) * self.norm_scale,
        )
    }
}

#[derive(Debug)]
pub enum RenderMessage {
    Bounds(f32, f32, f32, f32),
    PathChunk(PathChunk),
    Expanded(String, usize),
}
