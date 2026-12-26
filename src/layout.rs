//! Mise en page du texte à chasse fixe et géométrie de la fenêtre.
//!
//! Le découpage est calculé une fois ; l'interface ne dessine ensuite que les
//! rangées visibles, quel que soit le nombre de lignes.
use crate::highlight::{Language, Span};
use crate::lang::{plural, tr};
use crate::selection::{Monitor, Rect};
use std::ops::Range;

pub const TAB: usize = 4;
/// Au-delà, une ligne (JavaScript minifié…) n'est plus colorée.
const MAX_HIGHLIGHT: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// Position dans le texte, sans la fin de ligne.
    pub start: u32,
    pub end: u32,
    pub line: u32,
    /// Vrai pour la première rangée de sa ligne.
    pub first: bool,
}

/// Rangées affichables et état de coloration au début de chaque ligne.
#[derive(Debug, Default)]
pub struct TextLayout {
    pub rows: Vec<Row>,
    lines: Vec<(u32, u32, u8)>,
    pub widest: usize,
}

/// Largeur d'un caractère en colonnes.
pub fn columns(c: char, at: usize) -> usize {
    match c {
        '\t' => TAB - at % TAB,
        ' '..='~' | '\u{A0}'..='\u{2FF}' => 1,
        '\u{300}'..='\u{36F}' | '\u{200B}'..='\u{200D}' | '\u{FE00}'..='\u{FE0F}' => 0,
        '\u{1100}'..='\u{115F}'
        | '\u{2E80}'..='\u{A4CF}'
        | '\u{AC00}'..='\u{D7A3}'
        | '\u{F900}'..='\u{FAFF}'
        | '\u{FE30}'..='\u{FE6F}'
        | '\u{FF00}'..='\u{FF60}'
        | '\u{1F300}'..='\u{1FAFF}'
        | '\u{20000}'..='\u{3FFFD}' => 2,
        _ => 1,
    }
}

impl TextLayout {
    /// `wrap` : largeur maximale en colonnes, ou `None` pour garder les lignes entières.
    pub fn new(text: &str, language: Language, wrap: Option<usize>) -> Self {
        let mut layout = Self::default();
        let mut state = 0;
        let mut start = 0;
        for line in text.split('\n') {
            let end = start + line.len();
            layout.lines.push((start as u32, end as u32, state));
            if line.len() <= MAX_HIGHLIGHT {
                state = language.line(line, state, |_| {});
            }
            layout.wrap_line(line, start, wrap);
            start = end + 1;
        }
        // Un saut de ligne final n'ajoute pas de ligne vide à l'écran.
        if text.ends_with('\n') {
            layout.rows.pop();
            layout.lines.pop();
        }
        layout
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    fn wrap_line(&mut self, line: &str, base: usize, wrap: Option<usize>) {
        let number = self.lines.len() as u32 - 1;
        let limit = wrap.map_or(usize::MAX, |w| w.max(8));
        let mut push = |range: Range<usize>, first| {
            self.rows.push(Row {
                start: (base + range.start) as u32,
                end: (base + range.end) as u32,
                line: number,
                first,
            });
        };
        let (mut row, mut width, mut first) = (0, 0, true);
        // Dernière coupure possible : (position, largeur jusque-là).
        let mut space: Option<(usize, usize)> = None;
        let mut widest = 0;
        for (i, c) in line.char_indices() {
            let w = columns(c, width);
            if width + w > limit && i > row {
                let (cut, used) = match space {
                    Some((p, used)) if used * 2 > limit => (p, used),
                    _ => (i, width),
                };
                push(row..cut, first);
                first = false;
                row = cut;
                width -= used;
                space = None;
            }
            width += columns(c, width);
            widest = widest.max(width);
            if c == ' ' || c == '\t' {
                space = Some((i + c.len_utf8(), width));
            }
        }
        push(row..line.len(), first);
        self.widest = self.widest.max(widest);
    }

    /// Couleurs d'une rangée, relatives à son début.
    pub fn spans(&self, text: &str, language: Language, row: Row) -> Vec<Span> {
        let (start, end, state) = self.lines[row.line as usize];
        let line = &text[start as usize..end as usize];
        let mut spans = Vec::new();
        if line.len() > MAX_HIGHLIGHT {
            return spans;
        }
        let (from, to) = ((row.start - start) as usize, (row.end - start) as usize);
        language.line(line, state, |(range, token)| {
            let (a, b) = (range.start.max(from), range.end.min(to));
            if a < b {
                spans.push((a - from..b - from, token));
            }
        });
        spans
    }
}

/// Rectangle centré dans la zone de travail, jamais plus grand que 85 %.
///
/// `content` est la taille souhaitée en pixels physiques de l'écran.
pub fn window_rect(content: (f32, f32), min: (f32, f32), monitor: &Monitor) -> Rect {
    let work = monitor.work;
    let scale = monitor.dpi as f32 / 96.0;
    let fit = |wanted: f32, min: f32, available: i32| {
        let max = available as f32 * 0.85;
        wanted.max(min * scale).min(max).round() as i32
    };
    let width = fit(content.0, min.0, work.width());
    let height = fit(content.1, min.1, work.height());
    let left = work.left + (work.width() - width) / 2;
    let top = work.top + (work.height() - height) / 2;
    Rect::new(left, top, left + width, top + height)
}

/// Zoom, déplacement et rotation d'un bitmap dans une vue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    /// 1.0 = ajusté à la vue.
    pub zoom: f32,
    pub pan: (f32, f32),
    pub quarter_turns: u8,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: (0.0, 0.0),
            quarter_turns: 0,
        }
    }
}

impl Viewport {
    pub const MAX_ZOOM: f32 = 16.0;

    /// Taille affichée à l'écran, rotation comprise. `source` : taille d'origine.
    pub fn displayed(&self, source: (f32, f32), view: (f32, f32), enlarge: bool) -> (f32, f32) {
        let (w, h) = if self.quarter_turns % 2 == 1 {
            (source.1, source.0)
        } else {
            source
        };
        let mut fit = (view.0 / w).min(view.1 / h);
        if !enlarge {
            fit = fit.min(1.0);
        }
        (w * fit * self.zoom, h * fit * self.zoom)
    }

    /// Zoome en gardant fixe le point `anchor`, exprimé depuis le centre de la vue.
    pub fn zoom_by(&mut self, factor: f32, anchor: (f32, f32)) {
        let old = self.zoom;
        self.zoom = (old * factor).clamp(1.0, Self::MAX_ZOOM);
        let ratio = self.zoom / old;
        self.pan.0 = anchor.0 - (anchor.0 - self.pan.0) * ratio;
        self.pan.1 = anchor.1 - (anchor.1 - self.pan.1) * ratio;
    }

    pub fn rotate(&mut self) {
        self.quarter_turns = (self.quarter_turns + 1) % 4;
        self.pan = (0.0, 0.0);
    }

    /// Empêche l'image de quitter la vue.
    pub fn clamp(&mut self, displayed: (f32, f32), view: (f32, f32)) {
        let limit = |size: f32, view: f32| ((size - view) / 2.0).max(0.0);
        let (x, y) = (limit(displayed.0, view.0), limit(displayed.1, view.1));
        self.pan = (self.pan.0.clamp(-x, x), self.pan.1.clamp(-y, y));
    }
}

/// Taille lisible, en unités binaires comme l'Explorateur.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["KiB", "MiB", "GiB", "TiB", "PiB"];
    if bytes < 1024 {
        return format!("{bytes} {}{}", tr("octet", "byte"), plural(bytes));
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1023.95 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    let digits = usize::from(value < 99.95);
    let text = format!("{value:.digits$} {}", UNITS[unit]);
    tr(text.replace('.', ",").replace('B', "o"), text)
}
