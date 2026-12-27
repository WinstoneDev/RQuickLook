//! Classeurs Excel modernes (xlsx, xlsm, xltx).
use super::drawing::{self, Frame, Plain, Scope, Theme, EMU};
use super::grid::{self, Builder, Raw, Styles, Value, MAX_ROWS};
use super::model::*;
use super::number::Locale;
use super::package::{of_kind, Package, Relations};
use super::xml::{attributes, unescape, Event, Node, Reader};
use std::borrow::Cow;
use std::sync::Arc;

const MAX_SHEETS: usize = 60;

pub fn read(package: &Package, locale: &Locale) -> Option<Book> {
    let main = package.main().unwrap_or_else(|| "xl/workbook.xml".into());
    if main.ends_with(".bin") {
        return super::xlsb::read(package, &main, locale);
    }
    let root = package.xml(&main)?;
    let relations = package.relations(&main);
    let theme = Theme::read(package, of_kind(&relations, "theme"));
    let styles = of_kind(&relations, "styles").and_then(|p| package.xml(p));
    let styles = read_styles(styles.unwrap_or_default(), &theme);
    let strings = of_kind(&relations, "sharedStrings").and_then(|p| package.text(p));
    let strings = strings.map(|t| shared(&t)).unwrap_or_default();
    let date1904 = root.child("workbookPr").and_then(|p| p.attr("date1904"));
    let date1904 = matches!(date1904, Some("1" | "true"));

    let mut book = Book::default();
    for s in root.child("sheets").iter().flat_map(|n| n.all("sheet")) {
        if s.attr("state").is_some_and(|s| s != "visible") || book.sheets.len() >= MAX_SHEETS {
            continue;
        }
        let name = s.attr("name").unwrap_or_default().to_string();
        let Some(r) = s.attr("r:id").and_then(|id| relations.get(id)) else {
            continue;
        };
        let mut builder = Builder::new(name, &styles, locale, date1904);
        if let Some(text) = package.text(&r.target) {
            sheet(&text, &strings, &mut builder);
        }
        let own = package.relations(&r.target);
        tables(package, &own, &theme, &mut builder);
        if let Some(part) = of_kind(&own, "drawing") {
            drawings(package, part, &theme, &mut builder);
        }
        book.sheets.push(builder.finish());
    }
    Some(book)
}

fn shared(text: &str) -> Vec<Box<str>> {
    let mut out = Vec::new();
    let mut now = String::new();
    let (mut on, mut phonetic) = (false, false);
    for event in Reader::new(text) {
        match event {
            Event::Start("si", _, empty) => {
                now.clear();
                if empty {
                    out.push("".into());
                }
            }
            Event::Start("rPh", _, false) => phonetic = true,
            Event::End("rPh") => phonetic = false,
            Event::Start("t", _, false) => on = !phonetic,
            Event::End("t") => on = false,
            Event::Text(t, _) if on => now.push_str(&unescape(t)),
            Event::End("si") => out.push(escapes(&now).into()),
            _ => {}
        }
    }
    out
}

/// « _x000D_ » : caractère interdit en XML, écrit en toutes lettres par Excel.
fn escapes(text: &str) -> Cow<'_, str> {
    if !text.contains("_x") {
        return text.into();
    }
    text.replace("_x000D_", "").replace("_x000A_", "\n").into()
}

/// « BC12 » : ligne et colonne à partir de zéro.
pub fn reference(text: &str) -> Option<(usize, usize)> {
    let text = text.trim_start_matches('$');
    let cut = text.find(|c: char| !c.is_ascii_alphabetic())?;
    let column = text[..cut].bytes().try_fold(0usize, |sum, b| {
        let digit = usize::from(b.to_ascii_uppercase() - b'A') + 1;
        sum.checked_mul(26)?.checked_add(digit)
    })?;
    let row: usize = text[cut..].trim_start_matches('$').parse().ok()?;
    Some((row.checked_sub(1)?, column.checked_sub(1)?))
}

fn range(text: &str) -> Option<Range> {
    let (from, to) = text.split_once(':').unwrap_or((text, text));
    let ((top, left), (bottom, right)) = (reference(from)?, reference(to)?);
    Some(Range {
        top,
        left,
        bottom,
        right,
    })
}

fn sheet(text: &str, strings: &[Box<str>], out: &mut Builder) {
    let (mut row, mut column) = (0usize, 0usize);
    let (mut next_row, mut next_column) = (0usize, 0usize);
    let (mut style, mut kind) = (0usize, String::new());
    let mut value = String::new();
    let mut reading = false;
    let mut skipping = false;
    for event in Reader::new(text) {
        match event {
            Event::Start(name, raw, empty) => {
                // Les cellules sont de loin les plus nombreuses.
                match name {
                    "v" | "t" if !skipping => reading = !empty,
                    "c" if !skipping => {
                        (column, style) = (next_column, 0);
                        kind.clear();
                        value.clear();
                        for (key, v) in attributes(raw) {
                            match key {
                                "r" => column = reference(&v).map_or(column, |r| r.1),
                                "s" => style = v.parse().unwrap_or(0),
                                "t" => kind.push_str(&v),
                                _ => {}
                            }
                        }
                        next_column = column + 1;
                        if empty {
                            out.cell(row, column, style, Value::Empty);
                        }
                    }
                    "row" => {
                        let (mut height, mut custom, mut hidden) = (None, false, false);
                        row = next_row;
                        for (key, v) in attributes(raw) {
                            match key {
                                "r" => row = v.parse::<usize>().map_or(row, |r| r.max(1) - 1),
                                "ht" => height = v.parse().ok(),
                                "customHeight" => custom = &*v == "1",
                                "hidden" => hidden = &*v == "1",
                                _ => {}
                            }
                        }
                        (next_row, next_column) = (row + 1, 0);
                        if hidden {
                            height = Some(0.0);
                        }
                        skipping = !out.row(row, height, custom);
                    }
                    "sheetFormatPr" => {
                        for (key, v) in attributes(raw) {
                            let Ok(v) = v.parse::<f32>() else { continue };
                            match key {
                                "defaultRowHeight" => out.row_height = v,
                                "defaultColWidth" => out.column_width = grid::width(v),
                                _ => {}
                            }
                        }
                    }
                    "sheetView" => {
                        if attributes(raw).any(|(k, v)| k == "showGridLines" && v == "0") {
                            out.sheet.grid = false;
                        }
                    }
                    "col" => {
                        let (mut first, mut last, mut width) = (0usize, 0usize, out.column_width);
                        let (mut style, mut hidden) = (0, false);
                        for (key, v) in attributes(raw) {
                            match key {
                                "min" => first = v.parse().unwrap_or(0),
                                "max" => last = v.parse().unwrap_or(0),
                                "width" => width = v.parse().map_or(width, grid::width),
                                "style" => style = v.parse().unwrap_or(0),
                                "hidden" => hidden = v == "1" || v == "true",
                                _ => {}
                            }
                        }
                        if first > 0 && last >= first {
                            let width = if hidden { 0.0 } else { width };
                            out.columns(first - 1, last - 1, width, style);
                        }
                    }
                    "mergeCell" => {
                        let area = attributes(raw).find(|(k, _)| *k == "ref");
                        out.sheet.merges.extend(area.and_then(|(_, v)| range(&v)));
                    }
                    _ => {}
                }
            }
            Event::Text(t, _) if reading => value.push_str(&unescape(t)),
            Event::End("v" | "t") => reading = false,
            Event::End("c") if !skipping => {
                let text = std::mem::take(&mut value);
                let content = match kind.as_str() {
                    "s" => {
                        let found = text
                            .trim()
                            .parse::<usize>()
                            .ok()
                            .and_then(|i| strings.get(i));
                        Value::Text(found.map(|s| s.to_string()).unwrap_or_default())
                    }
                    "str" | "inlineStr" | "d" => Value::Text(escapes(&text).into_owned()),
                    "b" => Value::Bool(text.trim() == "1"),
                    "e" => Value::Error(grid::error_code(text.trim())),
                    _ => text.trim().parse().map_or(Value::Empty, Value::Number),
                };
                out.cell(row, column, style, content);
            }
            _ => {}
        }
    }
}

fn read_styles(root: Node, theme: &Theme) -> Styles {
    let mut out = Styles::default();
    let list = |name| {
        root.child(name)
            .map(|n| &n.children[..])
            .unwrap_or_default()
    };
    if let Some(p) = root.path(&["colors", "indexedColors"]) {
        let colors = p.children.iter().skip(8);
        out.palette = colors
            .filter_map(|c| drawing::hex(c.attr("rgb")?))
            .collect();
    }
    for f in list("numFmts") {
        if let (Some(id), Some(code)) = (f.number("numFmtId"), f.attr("formatCode")) {
            out.formats.insert(id as u32, code.into());
        }
    }
    let color = |styles: &Styles, node: Option<&Node>| -> Option<Rgb> {
        let n = node?;
        let tint = n.number("tint").unwrap_or(0.0);
        if let Some(rgb) = n.attr("rgb").and_then(drawing::hex) {
            return styles.color(2, 0, tint, rgb, theme);
        }
        if let Some(i) = n.number("theme") {
            return styles.color(3, i as usize, tint, 0, theme);
        }
        styles.color(1, n.number("indexed")? as usize, tint, 0, theme)
    };
    for f in list("fonts") {
        let font = Style {
            font: f.val("name").unwrap_or("Calibri").into(),
            size: f.val("sz").and_then(|v| v.parse().ok()).unwrap_or(11.0),
            bold: f.flag("b").unwrap_or(false),
            italic: f.flag("i").unwrap_or(false),
            underline: f.flag("u").unwrap_or(false),
            strike: f.flag("strike").unwrap_or(false),
            color: color(&out, f.child("color")).unwrap_or(0),
            raise: match f.val("vertAlign") {
                Some("superscript") => 1,
                Some("subscript") => -1,
                _ => 0,
            },
            ..Default::default()
        };
        out.fonts.push(font);
    }
    for f in list("fills") {
        let fill = if let Some(p) = f.child("patternFill") {
            match p.attr("patternType") {
                None | Some("none") => None,
                Some("solid") => color(&out, p.child("fgColor")).or(Some(0xFFFFFF)),
                Some("gray125" | "gray0625") => Some(0xEEEEEE),
                Some(_) => color(&out, p.child("bgColor")).or(Some(0xD9D9D9)),
            }
        } else {
            let stop = f.child("gradientFill").and_then(|g| g.children.last());
            color(&out, stop.and_then(|s| s.child("color")))
        };
        out.fills.push(fill);
    }
    for b in list("borders") {
        let side = |names: [&str; 2]| {
            let n = names.iter().find_map(|n| b.child(n))?;
            let style = match n.attr("style")? {
                "none" => 0,
                "hair" => 7,
                "dotted" => 4,
                "medium" | "mediumDashed" | "mediumDashDot" | "mediumDashDotDot" => 2,
                "thick" => 5,
                "double" => 6,
                _ => 1,
            };
            grid::border(style, color(&out, n.child("color")))
        };
        let sides = [
            side(["left", "start"]),
            side(["top", "top"]),
            side(["right", "end"]),
            side(["bottom", "bottom"]),
        ];
        out.borders.push(sides);
    }
    for x in list("cellXfs") {
        let index = |name| x.number(name).unwrap_or(0.0) as usize;
        let align = x.child("alignment");
        let get = |name| align.and_then(|a| a.attr(name));
        let raw = Raw {
            format: index("numFmtId") as u32,
            font: index("fontId"),
            fill: out.fills.get(index("fillId")).copied().flatten(),
            borders: out
                .borders
                .get(index("borderId"))
                .copied()
                .unwrap_or_default(),
            align: match get("horizontal") {
                Some("left" | "fill") => Some(Align::Left),
                Some("center" | "centerContinuous") => Some(Align::Center),
                Some("right") => Some(Align::Right),
                Some("justify" | "distributed") => Some(Align::Justify),
                _ => None,
            },
            anchor: match get("vertical") {
                Some("top") => Some(Anchor::Top),
                Some("center" | "justify" | "distributed") => Some(Anchor::Middle),
                _ => None,
            },
            wrap: matches!(get("wrapText"), Some("1" | "true")),
            indent: get("indent")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(0.0)
                * 9.0,
        };
        out.push(raw);
    }
    out
}

/// Tableaux d'Excel : leur style, prédéfini, n'est écrit nulle part dans le fichier.
fn tables(package: &Package, relations: &Relations, theme: &Theme, out: &mut Builder) {
    for r in relations.values().filter(|r| r.kind == "table") {
        let Some(root) = package.xml(&r.target) else {
            continue;
        };
        let Some(info) = root.child("tableStyleInfo") else {
            continue;
        };
        let Some(area) = root.attr("ref").and_then(range) else {
            continue;
        };
        let name = info.attr("name").unwrap_or_default();
        let digits = name
            .find(|c: char| c.is_ascii_digit())
            .unwrap_or(name.len());
        let Ok(number) = name[digits..].parse::<usize>() else {
            continue;
        };
        let accent = match (number - number.min(1)) % 7 {
            0 => theme.color("dk1"),
            i => theme.color(&format!("accent{i}")),
        }
        .unwrap_or(0x4472C4);
        let light = name.contains("Light");
        let striped = info.attr("showRowStripes") == Some("1");
        let header = root.attr("headerRowCount") != Some("0");
        let totals = root.number("totalsRowCount").unwrap_or(0.0) > 0.0;
        let line = Some(Stroke {
            width: 0.75,
            color: drawing::tinted(accent, 0.4),
        });
        for row in area.top..=area.bottom.min(MAX_ROWS - 1) {
            if !out.reach_row(row) {
                break;
            }
            let head = header && row == area.top;
            let total = totals && row == area.bottom;
            let band = row - area.top - usize::from(header && row > area.top);
            for column in area.left..=area.right.min(grid::MAX_COLUMNS - 1) {
                out.reach_column(column);
                let cells = &mut out.sheet.rows[row].cells;
                let at = cells
                    .iter()
                    .position(|c| c.column == column)
                    .unwrap_or_else(|| {
                        cells.push(SheetCell {
                            column,
                            look: out.styles.looks.first().cloned().unwrap_or_default(),
                            ..Default::default()
                        });
                        cells.len() - 1
                    });
                let cell = &mut cells[at];
                let mut look = (*cell.look).clone();
                if look.fill.is_none() {
                    if head && !light {
                        look.fill = Some(accent);
                    } else if striped && !head && !total && band % 2 == 0 {
                        look.fill = Some(drawing::tinted(accent, 0.8));
                    }
                }
                if head || total {
                    look.style.bold = true;
                }
                if head && !light && look.style.color == 0 {
                    look.style.color = 0xFFFFFF;
                }
                for side in [1, 3] {
                    look.borders[side] = look.borders[side].or(line);
                }
                if column == area.left {
                    look.borders[0] = look.borders[0].or(line);
                }
                if column == area.right {
                    look.borders[2] = look.borders[2].or(line);
                }
                cell.look = Arc::new(look);
            }
        }
    }
}

/// Images, formes et graphiques posés sur la feuille.
pub fn drawings(package: &Package, part: &str, theme: &Theme, out: &mut Builder) {
    let Some(root) = package.xml(part) else {
        return;
    };
    let relations = package.relations(part);
    let theme = theme.mapped(None);
    let scope = Scope {
        package,
        relations: &relations,
        theme: &theme,
    };
    let mut shapes = Vec::new();
    for a in &root.children {
        let corner = |name| {
            let n = a.child(name)?;
            let get = |k: &str| n.child(k)?.text.trim().parse::<f32>().ok();
            let (column, row) = (get("col")? as usize, get("row")? as usize);
            let sizes = |i: usize, all: &[f32], each: f32| {
                let known: f32 = all.iter().take(i).sum();
                known + i.saturating_sub(all.len()) as f32 * each
            };
            let heights: Vec<f32> = out.sheet.rows.iter().map(|r| r.height).collect();
            let x = sizes(column, &out.sheet.columns, out.column_width);
            let y = sizes(row, &heights, out.row_height);
            let offset = |k| get(k).unwrap_or(0.0) / EMU;
            Some((x + offset("colOff"), y + offset("rowOff")))
        };
        let pair = |name, a_name, b_name| {
            let n: &Node = a.child(name)?;
            Some((n.number(a_name)? / EMU, n.number(b_name)? / EMU))
        };
        let from = corner("from").or_else(|| pair("pos", "x", "y"));
        let (x, y) = from.unwrap_or((0.0, 0.0));
        let size = pair("ext", "cx", "cy");
        let size = size.or_else(|| corner("to").map(|(r, b)| (r - x, b - y)));
        let (w, h) = size.unwrap_or((480.0, 288.0));
        let mut found = Vec::new();
        drawing::collect(
            a,
            &scope,
            Frame::PLAIN,
            &mut Plain { scope: &scope },
            &mut found,
        );
        // Les coordonnées propres aux formes sont figées ; l'ancrage fait foi.
        let Some(first) = found.first() else { continue };
        let edges = found
            .iter()
            .fold([first.x, first.y, first.x, first.y], |e, s| {
                [
                    e[0].min(s.x),
                    e[1].min(s.y),
                    e[2].max(s.x + s.w),
                    e[3].max(s.y + s.h),
                ]
            });
        let ratio = |real: f32, own: f32| if own > 0.1 { real / own } else { 1.0 };
        let (sx, sy) = (ratio(w, edges[2] - edges[0]), ratio(h, edges[3] - edges[1]));
        for mut s in found {
            (s.x, s.y) = (x + (s.x - edges[0]) * sx, y + (s.y - edges[1]) * sy);
            let one = edges[2] - edges[0] <= 0.1;
            (s.w, s.h) = if one { (w, h) } else { (s.w * sx, s.h * sy) };
            shapes.push(s);
        }
    }
    let bottom = shapes.iter().map(|s| s.y + s.h).fold(0.0, f32::max);
    let mut y: f32 = out.sheet.rows.iter().map(|r| r.height).sum();
    while y < bottom && out.sheet.rows.len() < MAX_ROWS {
        out.reach_row(out.sheet.rows.len());
        y += out.row_height.max(1.0);
    }
    out.sheet.shapes = shapes;
}
