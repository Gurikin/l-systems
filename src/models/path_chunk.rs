use std::fmt::Write as _;

/// Количество знаков после запятой при сериализации координат.
/// Координаты нормализованы в диапазон примерно [-0.5, 0.5],
/// поэтому 6 знаков дают запас точности для глубокого зума.
const COORD_PRECISION: usize = 6;

/// Допуск, при котором соседние сегменты считаются соединёнными.
const POINT_EPSILON: f32 = 1e-6;

/// Фрагмент векторного пути, сериализованный в SVG path commands.
#[derive(Debug, Clone)]
pub struct PathChunk {
    pub depth: i32,
    pub max_depth: i32,
    pub commands: String,
}

impl PathChunk {
    pub fn new(depth: i32, max_depth: i32, commands: String) -> Self {
        Self {
            depth,
            max_depth,
            commands,
        }
    }
}

/// Построитель SVG path для одного фрагмента.
///
/// Повторяет интерфейс, который раньше давал `tiny_skia::PathBuilder`:
/// `move_to` + `line_to` на каждый сегмент. Если сегменты идут подряд,
/// лишний `M` не пишется — получается одна непрерывная цепочка.
#[derive(Debug, Default)]
pub struct SvgPathBuilder {
    commands: String,
    last_x: f32,
    last_y: f32,
    has_last: bool,
    segments: usize,
}

impl SvgPathBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn move_to(&mut self, x: f32, y: f32) {
        if self.has_last
            && (self.last_x - x).abs() < POINT_EPSILON
            && (self.last_y - y).abs() < POINT_EPSILON
        {
            return;
        }

        let _ = write!(
            self.commands,
            "M{x:.prec$} {y:.prec$}",
            prec = COORD_PRECISION
        );
        self.last_x = x;
        self.last_y = y;
        self.has_last = true;
    }

    pub fn line_to(&mut self, x: f32, y: f32) {
        if !self.has_last {
            self.move_to(x, y);
            return;
        }

        let _ = write!(
            self.commands,
            "L{x:.prec$} {y:.prec$}",
            prec = COORD_PRECISION
        );
        self.last_x = x;
        self.last_y = y;
        self.segments += 1;
    }

    /// Количество сегментов (линий) в текущем фрагменте.
    pub fn len(&self) -> usize {
        self.segments
    }

    pub fn is_empty(&self) -> bool {
        self.segments == 0
    }

    /// Забирает накопленные команды и очищает построитель.
    pub fn finish(&mut self) -> Option<String> {
        if self.commands.is_empty() {
            return None;
        }

        self.segments = 0;
        self.has_last = false;
        Some(std::mem::take(&mut self.commands))
    }
}
