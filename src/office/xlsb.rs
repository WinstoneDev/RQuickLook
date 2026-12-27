//! Classeurs Excel binaires (xlsb) : un paquet moderne aux parties binaires.
use super::bytes::{f64_at, i16_at, u16_at, u32_at, utf16};
use super::drawing::Theme;
use super::excel::drawings;
use super::grid::{self, Builder, Raw, Styles, Value};
use super::model::*;
use super::number::Locale;
use super::package::{of_kind, Package};

struct Records<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Iterator for Records<'a> {
    type Item = (u16, &'a [u8]);
    fn next(&mut self) -> Option<Self::Item> {
        let mut byte = || {
            let b = self.data.get(self.at).copied();
            self.at += 1;
            b
        };
        let first = byte()?;
        let kind = match first & 0x80 {
            0 => u16::from(first),
            _ => u16::from(first & 0x7F) | u16::from(byte()? & 0x7F) << 7,
        };
        let mut size = 0;
        for shift in 0..4 {
            let b = byte()?;
            size |= usize::from(b & 0x7F) << (shift * 7);
            if b & 0x80 == 0 {
                break;
            }
        }
        let body = self.data.get(self.at..self.at + size)?;
        self.at += size;
        Some((kind, body))
    }
}

fn records(data: &[u8]) -> Records<'_> {
    Records { data, at: 0 }
}

/// Chaîne précédée de sa longueur ; renvoie aussi la position qui la suit.
fn string(b: &[u8], at: usize) -> Option<(String, usize)> {
    let length = u32_at(b, at)? as usize;
    if length == 0xFFFF_FFFF {
        return Some((String::new(), at + 4));
    }
    let end = (at + 4).checked_add(length.checked_mul(2)?)?;
    Some((utf16(b.get(at + 4..end)?), end))
}

pub fn read(package: &Package, main: &str, locale: &Locale) -> Option<Book> {
    let root = package.read(main)?;
    let relations = package.relations(main);
    let theme = Theme::read(package, of_kind(&relations, "theme"));
    let part = |kind| of_kind(&relations, kind).and_then(|p| package.read(p));
    let styles = read_styles(&part("styles").unwrap_or_default(), &theme);
    let strings = part("sharedStrings").unwrap_or_default();
    let strings: Vec<String> = records(&strings)
        .filter(|(k, _)| *k == 19)
        .map(|(_, b)| string(b, 1).map(|s| s.0).unwrap_or_default())
        .collect();
    let mut date1904 = false;
    let mut book = Book::default();
    for (kind, b) in records(&root) {
        if kind == 153 {
            date1904 = u32_at(b, 0).unwrap_or(0) & 1 != 0;
        }
        if kind != 156 || u32_at(b, 0) != Some(0) || book.sheets.len() > 60 {
            continue;
        }
        let Some((id, next)) = string(b, 8) else {
            continue;
        };
        let Some((name, _)) = string(b, next) else {
            continue;
        };
        let Some(target) = relations.get(&id).map(|r| r.target.as_str()) else {
            continue;
        };
        let mut builder = Builder::new(name, &styles, locale, date1904);
        if let Some(data) = package.read(target) {
            sheet(&data, &strings, &mut builder);
        }
        let own = package.relations(target);
        if let Some(part) = of_kind(&own, "drawing") {
            drawings(package, part, &theme, &mut builder);
        }
        book.sheets.push(builder.finish());
    }
    Some(book)
}

pub fn rk(raw: u32) -> f64 {
    let value = match raw & 2 {
        0 => f64::from_bits(u64::from(raw & !3) << 32),
        _ => f64::from(raw as i32 >> 2),
    };
    if raw & 1 != 0 {
        value / 100.0
    } else {
        value
    }
}

fn sheet(data: &[u8], strings: &[String], out: &mut Builder) {
    let mut row = 0;
    let mut skipping = false;
    for (kind, b) in records(data) {
        let long = |at| u32_at(b, at).unwrap_or(0) as usize;
        match kind {
            0 => {
                row = long(0);
                let flags = b.get(11).copied().unwrap_or(0);
                let height = f32::from(u16_at(b, 8).unwrap_or(300)) / 20.0;
                let height = if flags & 0x10 != 0 { 0.0 } else { height };
                skipping = !out.row(row, Some(height), flags & 0x20 != 0);
            }
            1..=11 if !skipping => {
                let value = match kind {
                    2 => Value::Number(rk(long(8) as u32)),
                    3 | 11 => Value::Error(b.get(8).copied().unwrap_or(0x2A)),
                    4 | 10 => Value::Bool(b.get(8) == Some(&1)),
                    5 | 9 => Value::Number(f64_at(b, 8).unwrap_or(0.0)),
                    6 | 8 => Value::Text(string(b, 8).map(|s| s.0).unwrap_or_default()),
                    7 => Value::Text(strings.get(long(8)).cloned().unwrap_or_default()),
                    _ => Value::Empty,
                };
                out.cell(row, long(0), long(4) & 0xFF_FFFF, value);
            }
            60 => {
                let hidden = u16_at(b, 16).unwrap_or(0) & 1 != 0;
                let width = grid::width(long(8) as f32 / 256.0);
                out.columns(long(0), long(4), if hidden { 0.0 } else { width }, long(12));
            }
            137 => out.sheet.grid = u16_at(b, 0).unwrap_or(4) & 4 != 0,
            176 => out.sheet.merges.push(Range {
                top: long(0),
                bottom: long(4),
                left: long(8),
                right: long(12),
            }),
            _ => {}
        }
    }
}

fn read_styles(data: &[u8], theme: &Theme) -> Styles {
    let mut out = Styles::default();
    let mut cells = false;
    let color = |styles: &Styles, b: &[u8], at: usize| {
        let b = b.get(at..at + 8)?;
        let tint = f32::from(i16_at(b, 2)?) / 32767.0;
        let rgb = Rgb::from(b[4]) << 16 | Rgb::from(b[5]) << 8 | Rgb::from(b[6]);
        styles.color(b[0] >> 1, b[1].into(), tint, rgb, theme)
    };
    for (kind, b) in records(data) {
        let word = |at| u16_at(b, at).unwrap_or(0);
        match kind {
            44 => {
                let code = string(b, 2).map(|s| s.0).unwrap_or_default();
                out.formats.insert(word(0).into(), code);
            }
            43 => {
                let font = Style {
                    font: string(b, 21).map(|s| s.0).unwrap_or_default().into(),
                    size: f32::from(word(0)) / 20.0,
                    italic: word(2) & 2 != 0,
                    strike: word(2) & 8 != 0,
                    bold: word(4) >= 600,
                    underline: b.get(8).is_some_and(|u| *u != 0),
                    color: color(&out, b, 12).unwrap_or(0),
                    ..Default::default()
                };
                out.fonts.push(font);
            }
            45 => {
                let fill = match u32_at(b, 0).unwrap_or(0) {
                    0 => None,
                    1 => color(&out, b, 4).or(Some(0xFFFFFF)),
                    _ => color(&out, b, 12).or(Some(0xEEEEEE)),
                };
                out.fills.push(fill);
            }
            46 => {
                let side = |at: usize| grid::border(*b.get(at)?, color(&out, b, at + 2));
                let sides = [side(21), side(1), side(31), side(11)];
                out.borders.push(sides);
            }
            617 => cells = true,
            618 => cells = false,
            47 if cells => {
                let flags = word(12);
                let (align, anchor) = grid::aligns((flags & 7) as u8, (flags >> 3 & 7) as u8);
                let raw = Raw {
                    format: word(2).into(),
                    font: word(4).into(),
                    fill: out.fills.get(usize::from(word(6))).copied().flatten(),
                    borders: out
                        .borders
                        .get(usize::from(word(8)))
                        .copied()
                        .unwrap_or_default(),
                    align,
                    anchor,
                    wrap: flags & 0x40 != 0,
                    indent: f32::from(b.get(11).copied().unwrap_or(0)) * 9.0,
                };
                out.push(raw);
            }
            _ => {}
        }
    }
    out
}
