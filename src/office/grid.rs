//! Grille commune à xlsx, xlsb et xls : styles, valeurs et formats numériques.
use super::drawing::{tinted, Theme};
use super::model::*;
use super::number::{self, Locale};
use crate::lang::tr;
use std::collections::HashMap;
use std::sync::Arc;

pub const MAX_ROWS: usize = 2000;
pub const MAX_COLUMNS: usize = 200;
/// Largeur d'un chiffre en Calibri 11, en points.
const DIGIT: f32 = 5.25;
pub const COLUMN: f32 = 48.0;
pub const ROW: f32 = 15.0;

pub fn width(characters: f32) -> f32 {
    (characters * DIGIT).clamp(0.0, 1400.0)
}

/// Tables de styles d'un classeur.
#[derive(Default)]
pub struct Styles {
    pub formats: HashMap<u32, String>,
    pub fonts: Vec<Style>,
    pub fills: Vec<Option<Rgb>>,
    pub borders: Vec<Borders>,
    pub looks: Vec<Arc<Look>>,
    pub palette: Vec<Rgb>,
}

/// Format de cellule, avant résolution de ses références.
#[derive(Default)]
pub struct Raw {
    pub format: u32,
    pub font: usize,
    pub fill: Option<Rgb>,
    pub borders: Borders,
    pub align: Option<Align>,
    pub anchor: Option<Anchor>,
    pub wrap: bool,
    pub indent: f32,
}

impl Styles {
    pub fn push(&mut self, raw: Raw) {
        let format = match self.formats.get(&raw.format) {
            Some(f) => f.as_str(),
            None => number::builtin(raw.format),
        };
        self.looks.push(Arc::new(Look {
            style: self.fonts.get(raw.font).cloned().unwrap_or_default(),
            format: format.into(),
            fill: raw.fill,
            borders: raw.borders,
            align: raw.align,
            anchor: raw.anchor,
            wrap: raw.wrap,
            indent: raw.indent,
        }));
    }

    pub fn indexed(&self, index: usize) -> Option<Rgb> {
        match index {
            0..=7 => Some(PALETTE[index]),
            8..=63 => self.palette.get(index - 8).or(PALETTE.get(index)).copied(),
            65 => Some(0xFFFFFF),
            _ => None,
        }
    }

    /// Couleur désignée par type : 1 palette, 2 RVB, 3 thème.
    pub fn color(&self, kind: u8, index: usize, tint: f32, rgb: Rgb, theme: &Theme) -> Option<Rgb> {
        let color = match kind {
            1 => self.indexed(index)?,
            2 => rgb,
            3 => theme.indexed(index)?,
            _ => return None,
        };
        Some(if tint == 0.0 {
            color
        } else {
            tinted(color, tint)
        })
    }
}

/// Épaisseur d'une bordure d'après son numéro dans les formats binaires.
pub fn border(style: u8, color: Option<Rgb>) -> Option<Stroke> {
    let width = match style {
        0 => return None,
        2 | 8 | 10 | 12 => 1.5,
        5 => 2.25,
        6 => 1.5,
        7 | 4 => 0.5,
        _ => 0.75,
    };
    Some(Stroke {
        width,
        color: color.unwrap_or(0),
    })
}

/// Horizontal (0 à 7) et vertical (0 à 4) des formats binaires.
pub fn aligns(horizontal: u8, vertical: u8) -> (Option<Align>, Option<Anchor>) {
    let h = match horizontal {
        1 => Some(Align::Left),
        2 | 6 => Some(Align::Center),
        3 => Some(Align::Right),
        5 => Some(Align::Justify),
        _ => None,
    };
    let v = match vertical {
        0 => Some(Anchor::Top),
        1 | 3 | 4 => Some(Anchor::Middle),
        _ => None,
    };
    (h, v)
}

pub enum Value {
    Empty,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(u8),
}

pub fn error_code(text: &str) -> u8 {
    match text {
        "#NULL!" => 0,
        "#DIV/0!" => 7,
        "#VALUE!" => 0x0F,
        "#REF!" => 0x17,
        "#NAME?" => 0x1D,
        "#NUM!" => 0x24,
        _ => 0x2A,
    }
}

fn error_text(code: u8) -> &'static str {
    match code {
        0 => tr("#NUL!", "#NULL!"),
        7 => "#DIV/0!",
        0x0F => tr("#VALEUR!", "#VALUE!"),
        0x17 => "#REF!",
        0x1D => tr("#NOM?", "#NAME?"),
        0x24 => tr("#NOMBRE!", "#NUM!"),
        _ => "#N/A",
    }
}

/// Construit une feuille cellule par cellule.
pub struct Builder<'a> {
    pub sheet: Sheet,
    pub styles: &'a Styles,
    pub locale: &'a Locale,
    pub date1904: bool,
    pub row_height: f32,
    pub column_width: f32,
    /// Style des colonnes entières.
    column_styles: Vec<usize>,
}

impl<'a> Builder<'a> {
    pub fn new(name: String, styles: &'a Styles, locale: &'a Locale, date1904: bool) -> Self {
        Self {
            sheet: Sheet {
                name,
                grid: true,
                style: styles
                    .looks
                    .first()
                    .map(|l| l.style.clone())
                    .unwrap_or_default(),
                ..Default::default()
            },
            styles,
            locale,
            date1904,
            row_height: ROW,
            column_width: COLUMN,
            column_styles: Vec::new(),
        }
    }

    /// Largeur en points de colonnes consécutives ; `last` comprise.
    pub fn columns(&mut self, first: usize, last: usize, width: f32, style: usize) {
        let last = last.min(MAX_COLUMNS - 1);
        self.reach_column(last.min(first + 60));
        for c in first..=last.min(self.sheet.columns.len().saturating_sub(1)) {
            self.sheet.columns[c] = width;
        }
        if style > 0 && first <= last {
            if self.column_styles.len() <= last {
                self.column_styles.resize(last + 1, 0);
            }
            self.column_styles[first..=last].fill(style);
        }
    }

    pub fn reach_column(&mut self, column: usize) {
        if column < MAX_COLUMNS && self.sheet.columns.len() <= column {
            self.sheet.columns.resize(column + 1, self.column_width);
        }
    }

    pub fn reach_row(&mut self, row: usize) -> bool {
        if row >= MAX_ROWS {
            self.sheet.truncated = true;
            return false;
        }
        while self.sheet.rows.len() <= row {
            self.sheet.rows.push(SheetRow {
                height: self.row_height,
                automatic: true,
                cells: Vec::new(),
            });
        }
        true
    }

    /// Hauteur écrite dans le fichier ; zéro pour une ligne masquée.
    pub fn row(&mut self, row: usize, height: Option<f32>, custom: bool) -> bool {
        if !self.reach_row(row) {
            return false;
        }
        if let Some(h) = height {
            self.sheet.rows[row].height = h.min(410.0);
            self.sheet.rows[row].automatic = !custom && h > 0.0;
        }
        true
    }

    pub fn cell(&mut self, row: usize, column: usize, style: usize, value: Value) {
        if column >= MAX_COLUMNS || !self.reach_row(row) {
            return;
        }
        let style = match style {
            0 => self.column_styles.get(column).copied().unwrap_or(0),
            s => s,
        };
        let look = self.styles.looks.get(style).cloned().unwrap_or_default();
        if matches!(value, Value::Empty) && look.fill.is_none() && look.borders == [None; 4] {
            return;
        }
        let mut cell = SheetCell {
            column,
            ..Default::default()
        };
        match value {
            Value::Empty => {}
            Value::Number(v) => {
                let shown = number::format(v, &look.format, self.date1904, self.locale);
                (cell.text, cell.color, cell.number) = (shown.text, shown.color, true);
            }
            Value::Text(t) => cell.text = number::text(&t, &look.format),
            Value::Bool(b) => {
                cell.text = match b {
                    true => tr("VRAI", "TRUE"),
                    false => tr("FAUX", "FALSE"),
                }
                .into();
                cell.centered = true;
            }
            Value::Error(code) => {
                cell.text = error_text(code).into();
                cell.centered = true;
            }
        }
        cell.look = look;
        self.reach_column(column);
        self.sheet.rows[row].cells.push(cell);
    }

    pub fn finish(mut self) -> Sheet {
        for row in &mut self.sheet.rows {
            row.cells.sort_by_key(|c| c.column);
            row.cells.dedup_by_key(|c| c.column);
        }
        // Une fusion ne vaut que dans la partie lue.
        let (rows, columns) = (self.sheet.rows.len(), self.sheet.columns.len());
        self.sheet.merges.retain_mut(|m| {
            m.bottom = m.bottom.min(rows.saturating_sub(1));
            m.right = m.right.min(columns.saturating_sub(1));
            m.top <= m.bottom && m.left <= m.right
        });
        // Colonnes vides en fin de feuille : seulement décrites, jamais remplies.
        let used = self
            .sheet
            .rows
            .iter()
            .flat_map(|r| &r.cells)
            .map(|c| c.column + 1)
            .max();
        let merged = self.sheet.merges.iter().map(|m| m.right + 1).max();
        let reach = self
            .sheet
            .shapes
            .iter()
            .map(|s| s.x + s.w)
            .fold(0.0, f32::max);
        let mut drawn = 0;
        let mut x = 0.0;
        while x < reach && drawn < MAX_COLUMNS {
            self.reach_column(drawn);
            x += self.sheet.columns[drawn];
            drawn += 1;
        }
        let keep = used.max(merged).unwrap_or(0).max(drawn);
        self.sheet.columns.truncate(keep);
        self.sheet
    }
}

#[rustfmt::skip]
const PALETTE: [Rgb; 64] = [
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF,
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF,
    0x800000, 0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xC0C0C0, 0x808080,
    0x9999FF, 0x993366, 0xFFFFCC, 0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF,
    0x000080, 0xFF00FF, 0xFFFF00, 0x00FFFF, 0x800080, 0x800000, 0x008080, 0x0000FF,
    0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99, 0x99CCFF, 0xFF99CC, 0xCC99FF, 0xFFCC99,
    0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900, 0xFF6600, 0x666699, 0x969696,
    0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366, 0x333399, 0x333333,
];
