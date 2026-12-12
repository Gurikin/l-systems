use std::{collections::VecDeque, sync::mpsc::Sender};

use crate::models::{
    path_chunk::{PathChunk, SvgPathBuilder},
    point::Point,
    request::ViewParams,
    state::StateStruct,
};

/// Минимальная экранная длина сегмента (в логических пикселях), при которой
/// он ещё имеет смысл для отрисовки. Более короткие сегменты сливаются
/// с соседними, поэтому их можно прореживать.
pub const MIN_SEGMENT_PX: f32 = 0.6;

/// Целевая верхняя граница числа сегментов, отправляемых в GPU.
///
/// Slint/femtovg тесселирует все `Path`-элементы в общий вершинный буфер,
/// расходуя около 256 байт на сегмент. Кроме того, femtovg разбирает строки
/// SVG-путей на стороне UI-потока. Эмпирически: 500 тыс. сегментов —
/// комфортный предел, при 1.8 млн интерфейс перестаёт отвечать.
pub const MAX_SEGMENTS: usize = 500_000;

/// Жёсткий предохранитель: если оценка видимой плотности оказалась заниженной
/// и сегментов набралось больше, дальнейшие сегменты не отправляются в UI.
pub const HARD_MAX_SEGMENTS: usize = 1_000_000;

/// Шаг прореживания сегментов для текущего масштаба.
///
/// Учитывает два ограничения:
/// * экранную длину сегмента — не рисуем то, что короче [`MIN_SEGMENT_PX`];
/// * общий бюджет [`MAX_SEGMENTS`] — не превышаем размер вершинного буфера.
///
/// `expected_visible` — ожидаемое число видимых сегментов (после отсечения
/// невидимой области). Если оно неизвестно, передаётся полное число сегментов.
pub fn compute_stride(expected_visible: usize, screen_len_px: f32) -> usize {
    let by_px = if screen_len_px > 0.0 && screen_len_px < MIN_SEGMENT_PX {
        (MIN_SEGMENT_PX / screen_len_px).ceil() as usize
    } else {
        1
    };

    let by_budget = expected_visible.div_ceil(MAX_SEGMENTS).max(1);

    by_px.max(by_budget).max(1)
}

/// Масштаб вписывания рисунка в холст с учётом поворота вида.
///
/// Повторяет формулу из `ui/app-window.slint`: 95% от размера холста,
/// делённого на габариты повёрнутых границ рисунка.
pub fn fit_scale(
    bounds_w: f32,
    bounds_h: f32,
    canvas_w: f32,
    canvas_h: f32,
    rotation_deg: f32,
) -> f32 {
    if bounds_w <= 0.0 || bounds_h <= 0.0 || canvas_w <= 0.0 || canvas_h <= 0.0 {
        return 1.0;
    }

    let (sin, cos) = rotation_deg.to_radians().sin_cos();
    let rotated_w = (bounds_w * cos).abs() + (bounds_h * sin).abs();
    let rotated_h = (bounds_w * sin).abs() + (bounds_h * cos).abs();

    (canvas_w / rotated_w).min(canvas_h / rotated_h) * 0.95
}

/// Сводка о построенном рисунке. Нужна, чтобы при зуме/пане решить,
/// требуется ли перегенерация: если шаг прореживания не изменился,
/// уже отрисованный вектор просто масштабируется.
#[derive(Debug, Clone, Copy)]
pub struct RenderStats {
    pub total_segments: usize,
    pub stride: usize,
    pub norm_scale: f32,
    pub bounds_w: f32,
    pub bounds_h: f32,
    /// Сколько сегментов реально попало в команды (после culling и прореживания).
    pub drawn_segments: usize,
    /// Был ли активен LOD (прореживание или отсечение). Если нет,
    /// перегенерация при зуме/пане не нужна вообще.
    pub lod_active: bool,
    /// Видимая область, для которой построена сцена.
    pub view_x1: f32,
    pub view_y1: f32,
    pub view_w: f32,
    pub view_h: f32,
}

/// Прямоугольник видимой области в нормализованных координатах.
#[derive(Debug, Clone, Copy)]
pub struct ViewRect {    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl ViewRect {
    pub fn from_view(x1: f32, y1: f32, w: f32, h: f32) -> Self {
        Self {
            x1,
            y1,
            x2: x1 + w,
            y2: y1 + h,
        }
    }

    /// Площадь пересечения с другим прямоугольником.
    pub fn overlap_area(&self, other: &ViewRect) -> f32 {
        let w = (self.x2.min(other.x2) - self.x1.max(other.x1)).max(0.0);
        let h = (self.y2.min(other.y2) - self.y1.max(other.y1)).max(0.0);
        w * h
    }

    /// Проверяет, пересекается ли сегмент с областью.
    /// `pad` расширяет область на половину толщины линии в тех же единицах.
    pub fn intersects_segment(&self, x0: f32, y0: f32, x1: f32, y1: f32, pad: f32) -> bool {
        let min_x = x0.min(x1) - pad;
        let max_x = x0.max(x1) + pad;
        let min_y = y0.min(y1) - pad;
        let max_y = y0.max(y1) + pad;

        max_x >= self.x1 && min_x <= self.x2 && max_y >= self.y1 && min_y <= self.y2
    }
}

/// Запас области отсечения вокруг видимой части рисунка.
/// Позволяет панорамировать в пределах половины экрана без перегенерации.
const CULL_MARGIN: f32 = 0.5;

/// Результат планирования уровня детализации.
#[derive(Debug, Clone, Copy)]
pub struct LodPlan {
    pub stride: usize,
    /// Область отсечения. `None` — рисовать весь рисунок.
    pub view_rect: Option<ViewRect>,
    /// LOD вообще активен (прореживание или отсечение).
    pub active: bool,
    /// Ожидаемое число видимых сегментов.
    pub expected_visible: usize,
    /// Экранная длина одного сегмента при текущем масштабе.
    pub screen_len_px: f32,
}

/// Планирует уровень детализации по геометрии рисунка и текущему виду.
///
/// Одна и та же функция используется при построении сцены и при проверке
/// необходимости перегенерации — иначе решения разойдутся.
pub fn plan_lod(
    total_segments: usize,
    bounds_w: f32,
    bounds_h: f32,
    norm_scale: f32,
    view: &ViewParams,
) -> LodPlan {
    let effective_scale = if view.auto_fit {
        fit_scale(
            bounds_w,
            bounds_h,
            view.canvas_w,
            view.canvas_h,
            view.rotation_deg,
        )
    } else {
        view.view_scale
    };
    let screen_len_px = norm_scale * effective_scale;

    let active = total_segments > MAX_SEGMENTS || screen_len_px < MIN_SEGMENT_PX;
    if view.auto_fit || !active {
        return LodPlan {
            stride: compute_stride(total_segments, screen_len_px),
            view_rect: None,
            active,
            expected_visible: total_segments,
            screen_len_px,
        };
    }

    let rect = ViewRect::from_view(
        view.view_x1 - view.view_w * CULL_MARGIN,
        view.view_y1 - view.view_h * CULL_MARGIN,
        view.view_w * (1.0 + 2.0 * CULL_MARGIN),
        view.view_h * (1.0 + 2.0 * CULL_MARGIN),
    );
    let artwork = ViewRect::from_view(-bounds_w / 2.0, -bounds_h / 2.0, bounds_w, bounds_h);
    let artwork_area = bounds_w * bounds_h;
    let frac = if artwork_area > 0.0 {
        (rect.overlap_area(&artwork) / artwork_area).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let expected_visible = (((total_segments as f32) * frac).ceil() as usize).max(1);

    LodPlan {
        stride: compute_stride(expected_visible, screen_len_px),
        view_rect: Some(rect),
        active,
        expected_visible,
        screen_len_px,
    }
}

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

    // LOD
    /// Всего сегментов в рисунке (считается на этапе expansion).
    pub total_segments: usize,
    /// Шаг прореживания при интерпретации (1 — рисовать все).
    pub stride: usize,
    /// Видимая область для отсечения невидимых сегментов.
    /// `None` — рисовать весь рисунок.
    pub view_rect: Option<ViewRect>,
    /// Допуск по краям области (в нормализованных единицах),
    /// чтобы линии на границе не обрезались.
    pub view_pad: f32,
    /// Сколько сегментов реально попало в команды.
    pub drawn_segments: usize,
    /// Сработал предохранитель [`HARD_MAX_SEGMENTS`].
    pub truncated: bool,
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

    /// Проверяет, виден ли сегмент при текущем виде.
    pub fn segment_visible(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> bool {
        match self.view_rect {
            None => true,
            Some(rect) => rect.intersects_segment(x0, y0, x1, y1, self.view_pad),
        }
    }
}

#[derive(Debug)]
pub enum RenderMessage {
    Bounds(f32, f32, f32, f32),
    PathChunk(PathChunk),
    Stats(RenderStats),
    Expanded(String, usize),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(auto_fit: bool, scale: f32, x1: f32, y1: f32, w: f32, h: f32) -> ViewParams {
        ViewParams {
            view_scale: scale,
            canvas_w: 1080.0,
            canvas_h: 900.0,
            auto_fit,
            rotation_deg: 0.0,
            view_x1: x1,
            view_y1: y1,
            view_w: w,
            view_h: h,
        }
    }

    #[test]
    fn stride_is_one_when_segments_are_long_and_few() {
        assert_eq!(compute_stride(1_000, 10.0), 1);
        assert_eq!(compute_stride(1_000, 1.0), 1);
    }

    #[test]
    fn stride_thins_subpixel_segments() {
        // Сегмент 0.3 px: нужно рисовать не чаще, чем раз в 2 сегмента.
        assert_eq!(compute_stride(1_000, 0.3), 2);
        // Сегмент 0.06 px: примерно раз в 10 сегментов (f32 даёт 10 или 11).
        let stride = compute_stride(1_000, 0.06);
        assert!((10..=11).contains(&stride), "stride = {stride}");
    }

    #[test]
    fn stride_respects_segment_budget() {
        // 16.7 млн сегментов при бюджете 500 тыс.: шаг не меньше 34.
        let stride = compute_stride(16_777_216, 100.0);
        assert_eq!(stride, 34);
        assert!(16_777_216 / stride <= MAX_SEGMENTS);
    }

    #[test]
    fn stride_combines_pixel_and_budget_limits() {
        // Оба ограничения: берётся большее.
        let stride = compute_stride(16_777_216, 0.1);
        assert_eq!(stride, 34);
    }

    #[test]
    fn lod_inactive_for_small_artwork() {
        let plan = plan_lod(768, 0.5, 0.5, 1.0, &view(true, 1.0, 0.0, 0.0, 1.0, 1.0));
        assert!(!plan.active);
        assert_eq!(plan.stride, 1);
        assert!(plan.view_rect.is_none());
    }

    #[test]
    fn lod_active_for_huge_artwork_in_auto_fit() {
        let plan = plan_lod(
            16_777_216,
            0.67,
            1.0,
            1.0,
            &view(true, 1.0, -0.5, -0.5, 1.0, 1.0),
        );
        assert!(plan.active);
        assert_eq!(plan.stride, 34);
        // При автовписывании виден весь рисунок — отсечение не нужно.
        assert!(plan.view_rect.is_none());
    }

    #[test]
    fn culling_estimates_visible_fraction() {
        // Глубокий зум (8x) в центр: видимая область — 1/8 рисунка по каждой
        // оси. С учётом запаса на панорамирование область отсечения — 1/4
        // по каждой оси, то есть около 1/16 площади.
        let plan = plan_lod(
            16_777_216,
            1.0,
            1.0,
            1.0,
            &view(false, 4000.0, -0.0625, -0.0625, 0.125, 0.125),
        );
        assert!(plan.active);
        assert!(plan.view_rect.is_some());
        assert!(
            plan.expected_visible < 16_777_216 / 8,
            "expected_visible = {}",
            plan.expected_visible
        );
        // Бюджет видимых сегментов тоже ограничен.
        assert!(plan.stride >= 2, "stride = {}", plan.stride);
    }

    #[test]
    fn small_zoom_keeps_whole_artwork() {
        // При 2x зуме запас на панорамирование покрывает весь рисунок,
        // поэтому отсечение не включается — это ожидаемо и безопасно.
        let plan = plan_lod(
            16_777_216,
            1.0,
            1.0,
            1.0,
            &view(false, 1000.0, -0.25, -0.25, 0.5, 0.5),
        );
        assert_eq!(plan.expected_visible, 16_777_216);
    }

    #[test]
    fn view_rect_overlap_area() {
        let a = ViewRect::from_view(0.0, 0.0, 2.0, 2.0);
        let b = ViewRect::from_view(1.0, 1.0, 2.0, 2.0);
        assert!((a.overlap_area(&b) - 1.0).abs() < 1e-6);

        let far = ViewRect::from_view(10.0, 10.0, 1.0, 1.0);
        assert_eq!(a.overlap_area(&far), 0.0);
    }

    #[test]
    fn view_rect_segment_intersection() {
        let rect = ViewRect::from_view(0.0, 0.0, 1.0, 1.0);
        // Внутри.
        assert!(rect.intersects_segment(0.2, 0.2, 0.8, 0.8, 0.0));
        // Пересекает границу.
        assert!(rect.intersects_segment(-1.0, 0.5, 0.5, 0.5, 0.0));
        // Снаружи.
        assert!(!rect.intersects_segment(2.0, 2.0, 3.0, 3.0, 0.0));
        // Снаружи, но в пределах допуска.
        assert!(rect.intersects_segment(1.02, 0.5, 1.05, 0.5, 0.05));
    }
}
