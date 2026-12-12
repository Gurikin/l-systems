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
/// На каждый сегмент вызывается [`SvgPathBuilder::push_segment`]. Если сегменты
/// идут подряд, лишний `M` не пишется — получается одна непрерывная цепочка.
///
/// Прореживание (LOD): при `stride > 1` в команды попадает только каждый
/// `stride`-й сегмент, но цепочка не рвётся: пропущенные сегменты «поглощаются»
/// следующей командой `L`, которая соединяет последнюю записанную точку
/// с концом нарисованного сегмента. На экране это неотличимо от сплошной
/// линии, пока экранная длина сегмента меньше пикселя.
#[derive(Debug, Default)]
pub struct SvgPathBuilder {
    commands: String,
    last_x: f32,
    last_y: f32,
    has_last: bool,
    /// Сколько сегментов прошло через построитель (включая пропущенные).
    /// Не сбрасывается при `finish`, чтобы фаза прореживания не «прыгала»
    /// на границах чанков.
    seen: usize,
    /// Количество записанных (нарисованных) сегментов в текущем чанке.
    segments: usize,
}

impl SvgPathBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Добавляет сегмент `(x0, y0) -> (x1, y1)`.
    ///
    /// `stride` — шаг прореживания: 1 — рисуются все сегменты, 2 — каждый
    /// второй и т.д. Пропущенный сегмент не пишется в команды, но его конец
    /// запоминается как продолжение цепочки: следующий нарисованный сегмент
    /// соединится с ним одной прямой, поэтому линия остаётся непрерывной.
    ///
    /// Возвращает `true`, если сегмент попал в команды.
    pub fn push_segment(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, stride: usize) -> bool {
        let draw = stride <= 1 || self.seen % stride == 0;
        self.seen += 1;

        // Начало сегмента совпадает с концом предыдущего обработанного?
        let contiguous = self.has_last
            && (self.last_x - x0).abs() < POINT_EPSILON
            && (self.last_y - y0).abs() < POINT_EPSILON;

        if draw {
            if !contiguous {
                // Разрыв (новая ветка после `]` или начало пути) — нужен `M`.
                self.push_move(x0, y0);
            }
            self.push_line(x1, y1);
            self.has_last = true;
            self.last_x = x1;
            self.last_y = y1;
        } else if contiguous {
            // Пропуск внутри непрерывной цепочки: запоминаем конец, чтобы
            // следующий `L` перекрыл пропуск прямой.
            self.last_x = x1;
            self.last_y = y1;
        } else {
            // Пропуск сразу после разрыва: следующая отрисовка начнётся с `M`,
            // иначе получилась бы ложная линия через разрыв.
            self.has_last = false;
        }

        draw
    }

    fn push_move(&mut self, x: f32, y: f32) {
        let _ = write!(
            self.commands,
            "M{x:.prec$} {y:.prec$}",
            prec = COORD_PRECISION
        );
    }

    fn push_line(&mut self, x: f32, y: f32) {
        let _ = write!(
            self.commands,
            "L{x:.prec$} {y:.prec$}",
            prec = COORD_PRECISION
        );
        self.segments += 1;
    }

    /// Количество нарисованных сегментов (линий) в текущем фрагменте.
    pub fn len(&self) -> usize {
        self.segments
    }

    pub fn is_empty(&self) -> bool {
        self.segments == 0
    }

    /// Забирает накопленные команды и очищает построитель.
    ///
    /// `seen` намеренно не сбрасывается: фаза прореживания должна
    /// продолжаться между чанками.
    pub fn finish(&mut self) -> Option<String> {
        if self.commands.is_empty() {
            return None;
        }

        self.segments = 0;
        self.has_last = false;
        Some(std::mem::take(&mut self.commands))
    }
}
