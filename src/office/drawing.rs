//! DrawingML : couleurs de thème, formes et textes communs à Word, Excel et PowerPoint.
use super::chart;
use super::model::*;
use super::package::{Package, Relations};
use super::xml::Node;
use std::collections::HashMap;
use std::sync::Arc;

/// Unités EMU par point.
pub const EMU: f32 = 12_700.0;

#[derive(Clone, Debug)]
pub struct Theme {
    colors: HashMap<String, Rgb>,
    pub major: Arc<str>,
    pub minor: Arc<str>,
    fills: Vec<Node>,
    backgrounds: Vec<Node>,
    lines: Vec<f32>,
}

impl Default for Theme {
    fn default() -> Self {
        const OFFICE: [(&str, Rgb); 12] = [
            ("dk1", 0),
            ("lt1", 0xFFFFFF),
            ("dk2", 0x44546A),
            ("lt2", 0xE7E6E6),
            ("accent1", 0x4472C4),
            ("accent2", 0xED7D31),
            ("accent3", 0xA5A5A5),
            ("accent4", 0xFFC000),
            ("accent5", 0x5B9BD5),
            ("accent6", 0x70AD47),
            ("hlink", 0x0563C1),
            ("folHlink", 0x954F72),
        ];
        let colors = OFFICE.map(|(n, c)| (n.to_string(), c)).into();
        Self {
            colors,
            major: "Calibri Light".into(),
            minor: "Calibri".into(),
            fills: Vec::new(),
            backgrounds: Vec::new(),
            lines: Vec::new(),
        }
    }
}

impl Theme {
    pub fn read(package: &Package, part: Option<&str>) -> Self {
        let mut theme = Self::default();
        let Some(root) = part.and_then(|p| package.xml(p)) else {
            return theme;
        };
        let Some(elements) = root.child("themeElements") else {
            return theme;
        };
        for entry in elements.child("clrScheme").iter().flat_map(|n| &n.children) {
            if let Some((color, _)) = entry.children.iter().find_map(|c| base(c, &theme, 0)) {
                theme.colors.insert(entry.name.to_string(), color);
            }
        }
        let font = |which| {
            let name = elements.path(&["fontScheme", which, "latin"])?;
            name.attr("typeface").filter(|n| !n.is_empty())
        };
        if let Some(name) = font("majorFont") {
            theme.major = name.into();
        }
        if let Some(name) = font("minorFont") {
            theme.minor = name.into();
        }
        if let Some(formats) = elements.child("fmtScheme") {
            let list = |name| {
                formats
                    .child(name)
                    .map_or(Vec::new(), |n| n.children.clone())
            };
            theme.fills = list("fillStyleLst");
            theme.backgrounds = list("bgFillStyleLst");
            theme.lines = list("lnStyleLst")
                .iter()
                .map(|n| n.number("w").unwrap_or(9525.0) / EMU)
                .collect();
        }
        theme
    }

    /// Applique la table de correspondance d'un masque : `bg1` vers `lt1`, etc.
    pub fn mapped(&self, map: Option<&Node>) -> Self {
        let mut out = self.clone();
        for (name, default) in [
            ("bg1", "lt1"),
            ("tx1", "dk1"),
            ("bg2", "lt2"),
            ("tx2", "dk2"),
        ] {
            let target = map.and_then(|m| m.attr(name)).unwrap_or(default);
            if let Some(color) = self.colors.get(target) {
                out.colors.insert(name.into(), *color);
            }
        }
        for i in 1..=6 {
            let name = format!("accent{i}");
            let target = map.and_then(|m| m.attr(&name)).unwrap_or(&name);
            if let Some(color) = self.colors.get(target) {
                out.colors.insert(name.clone(), *color);
            }
        }
        out
    }

    pub fn color(&self, name: &str) -> Option<Rgb> {
        let name = match name {
            "bg1" if !self.colors.contains_key(name) => "lt1",
            "tx1" if !self.colors.contains_key(name) => "dk1",
            "bg2" if !self.colors.contains_key(name) => "lt2",
            "tx2" if !self.colors.contains_key(name) => "dk2",
            n => n,
        };
        self.colors.get(name).copied()
    }

    /// Couleur d'Excel : les deux premières paires sont inversées.
    pub fn indexed(&self, index: usize) -> Option<Rgb> {
        const ORDER: [&str; 12] = [
            "lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5",
            "accent6", "hlink", "folHlink",
        ];
        self.color(ORDER.get(index)?)
    }

    pub fn accents(&self) -> Vec<Rgb> {
        (1..=6)
            .filter_map(|i| self.color(&format!("accent{i}")))
            .collect()
    }

    pub fn font(&self, name: &str) -> Arc<str> {
        match name {
            "+mj-lt" => self.major.clone(),
            n if n.starts_with('+') => self.minor.clone(),
            n => n.into(),
        }
    }
}

pub fn hex(text: &str) -> Option<Rgb> {
    let text = text.trim_start_matches('#');
    // ARGB d'Excel : l'opacité est ignorée.
    let text = text.get(text.len().checked_sub(6)?..)?;
    Rgb::from_str_radix(text, 16).ok()
}

/// Éclaircit (positif) ou assombrit (négatif) comme le fait Excel.
pub fn tinted(color: Rgb, tint: f32) -> Rgb {
    let (h, s, l) = to_hsl(color);
    from_hsl(
        h,
        s,
        if tint < 0.0 {
            l * (1.0 + tint)
        } else {
            l + (1.0 - l) * tint
        },
    )
}

fn to_hsl(color: Rgb) -> (f32, f32, f32) {
    let [r, g, b] = channels(color).map(|v| v / 255.0);
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let l = (high + low) / 2.0;
    let d = high - low;
    if d < 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        d / (2.0 - high - low)
    } else {
        d / (high + low)
    };
    let h = if high == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if high == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> Rgb {
    let (s, l) = (s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    let a = s * l.min(1.0 - l);
    let part = |n: f32| {
        let k = (n + h * 12.0).rem_euclid(12.0);
        (l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0
    };
    pack([part(0.0), part(8.0), part(4.0)])
}

fn channels(color: Rgb) -> [f32; 3] {
    [color >> 16 & 0xFF, color >> 8 & 0xFF, color & 0xFF].map(|v| v as f32)
}

fn pack(c: [f32; 3]) -> Rgb {
    c.iter()
        .fold(0, |out, v| out << 8 | v.round().clamp(0.0, 255.0) as Rgb)
}

/// Couleur avant transformations et opacité. `holder` remplace `phClr`.
fn base(node: &Node, theme: &Theme, holder: Rgb) -> Option<(Rgb, f32)> {
    let value = || node.attr("val");
    let color = match &*node.name {
        "srgbClr" => hex(value()?)?,
        "sysClr" => node
            .attr("lastClr")
            .and_then(hex)
            .unwrap_or(match value()? {
                "window" => 0xFFFFFF,
                _ => 0,
            }),
        "schemeClr" => match value()? {
            "phClr" => holder,
            name => theme.color(name)?,
        },
        "scrgbClr" => {
            let part = |n| node.number(n).unwrap_or(0.0) / 100_000.0;
            let gamma = |v: f32| v.max(0.0).powf(1.0 / 2.2) * 255.0;
            pack([part("r"), part("g"), part("b")].map(gamma))
        }
        "prstClr" => named(value()?),
        "hslClr" => from_hsl(
            node.number("hue")? / 21_600_000.0,
            node.number("sat")? / 100_000.0,
            node.number("lum")? / 100_000.0,
        ),
        _ => return None,
    };
    let (mut color, mut alpha) = (color, 1.0);
    for change in &node.children {
        let amount = change.number("val").unwrap_or(100_000.0) / 100_000.0;
        let (h, s, l) = to_hsl(color);
        match &*change.name {
            "alpha" => alpha = amount,
            "lumMod" => color = from_hsl(h, s, l * amount),
            "lumOff" => color = from_hsl(h, s, l + amount),
            "satMod" => color = from_hsl(h, s * amount, l),
            "shade" => color = pack(channels(color).map(|c| c * amount.sqrt())),
            "tint" => color = pack(channels(color).map(|c| 255.0 - (255.0 - c) * amount)),
            _ => {}
        }
    }
    Some((color, alpha))
}

pub fn named(name: &str) -> Rgb {
    match name {
        "white" => 0xFFFFFF,
        "red" => 0xFF0000,
        "green" => 0x008000,
        "blue" => 0x0000FF,
        "yellow" => 0xFFFF00,
        "cyan" => 0x00FFFF,
        "magenta" => 0xFF00FF,
        "darkBlue" => 0x000080,
        "darkCyan" => 0x008080,
        "darkGreen" => 0x008000,
        "darkMagenta" => 0x800080,
        "darkRed" => 0x800000,
        "darkYellow" => 0x808000,
        "darkGray" | "gray" => 0x808080,
        "lightGray" => 0xC0C0C0,
        "orange" => 0xFFA500,
        _ => 0,
    }
}

/// Couleur portée par un élément tel que `solidFill`.
pub fn color(node: &Node, theme: &Theme, holder: Rgb) -> Option<(Rgb, f32)> {
    node.children.iter().find_map(|c| base(c, theme, holder))
}

/// Ce qu'il faut pour lire une partie qui contient des dessins.
pub struct Scope<'a> {
    pub package: &'a Package<'a>,
    pub relations: &'a Relations,
    pub theme: &'a Theme,
}

impl Scope<'_> {
    pub fn target(&self, id: Option<&str>) -> Option<&str> {
        self.relations.get(id?).map(|r| r.target.as_str())
    }

    pub fn picture(&self, fill: &Node) -> Option<Picture> {
        let data = self
            .package
            .shared(self.target(fill.child("blip")?.attr("r:embed"))?)?;
        let crop = fill.child("srcRect");
        let side = |n| crop.and_then(|c| c.number(n)).unwrap_or(0.0) / 100_000.0;
        Some(Picture {
            data,
            crop: ["l", "t", "r", "b"].map(side),
        })
    }

    /// Remplissage déclaré par un élément ; `None` s'il n'en dit rien.
    pub fn fill(&self, node: &Node, holder: Rgb) -> Option<Fill> {
        node.children.iter().find_map(|c| self.one_fill(c, holder))
    }

    fn one_fill(&self, c: &Node, holder: Rgb) -> Option<Fill> {
        match &*c.name {
            "noFill" => Some(Fill::None),
            "solidFill" => color(c, self.theme, holder).map(|(c, a)| Fill::Solid(c, a)),
            "blipFill" => self.picture(c).map(Fill::Picture),
            "pattFill" => {
                let color = color(c.child("bgClr")?, self.theme, holder)?;
                Some(Fill::Solid(color.0, color.1))
            }
            "gradFill" => {
                let mut stops: Vec<_> = c
                    .child("gsLst")?
                    .all("gs")
                    .filter_map(|g| {
                        let (color, alpha) = color(g, self.theme, holder)?;
                        Some((g.number("pos").unwrap_or(0.0) / 100_000.0, color, alpha))
                    })
                    .collect();
                stops.sort_by(|a, b| a.0.total_cmp(&b.0));
                let angle = c.child("lin").and_then(|l| l.number("ang")).unwrap_or(0.0);
                match stops[..] {
                    [] => None,
                    [(_, color, alpha)] => Some(Fill::Solid(color, alpha)),
                    _ => Some(Fill::Gradient(stops, angle / 60_000.0)),
                }
            }
            _ => None,
        }
    }

    /// Fond désigné par son rang dans le thème.
    pub fn theme_fill(&self, index: usize, holder: Rgb) -> Fill {
        let node = match index {
            0 | 1000 => return Fill::None,
            1..=999 => self.theme.fills.get(index - 1),
            _ => self.theme.backgrounds.get(index - 1001),
        };
        node.and_then(|n| self.one_fill(n, holder))
            .unwrap_or(Fill::Solid(holder, 1.0))
    }

    /// Trait, à partir de `ln` ; `None` si l'élément ne tranche pas.
    pub fn stroke(&self, ln: &Node, holder: Rgb, width: f32) -> Option<Option<Stroke>> {
        let width = ln.number("w").map_or(width, |w| w / EMU);
        match self.fill(ln, holder) {
            Some(Fill::None) => Some(None),
            Some(Fill::Solid(color, _)) => Some(Some(Stroke { width, color })),
            Some(Fill::Gradient(stops, _)) => {
                let color = stops.first()?.1;
                Some(Some(Stroke { width, color }))
            }
            _ => None,
        }
    }

    /// Aspect d'une forme : `spPr` prime sur la référence au thème (`style`).
    pub fn dress(&self, shape: &mut Shape, properties: Option<&Node>, style: Option<&Node>) {
        let reference = |name| {
            let node = style?.child(name)?;
            let index = node.number("idx").unwrap_or(0.0) as usize;
            let holder = color(node, self.theme, 0).map_or(0, |c| c.0);
            Some((index, holder))
        };
        if let Some((index, holder)) = reference("fillRef") {
            shape.fill = self.theme_fill(index, holder);
        }
        let mut width = 0.75;
        if let Some((index, color)) = reference("lnRef").filter(|(i, _)| *i > 0) {
            width = self.theme.lines.get(index - 1).copied().unwrap_or(width);
            shape.line = Some(Stroke { width, color });
        }
        let Some(p) = properties else { return };
        if let Some(fill) = self.fill(p, 0) {
            shape.fill = fill;
        }
        if let Some(ln) = p.child("ln") {
            match self.stroke(ln, 0, width) {
                Some(line) => shape.line = line,
                None => {
                    if let (Some(line), Some(w)) = (&mut shape.line, ln.number("w")) {
                        line.width = w / EMU;
                    }
                }
            }
            let end = |n| {
                ln.child(n)
                    .and_then(|e| e.attr("type"))
                    .is_some_and(|t| t != "none")
            };
            shape.arrows = (end("headEnd"), end("tailEnd"));
        }
        if let Some(g) = geometry(p) {
            shape.geometry = g;
        }
    }

    /// Graphique désigné par un `graphicData`.
    pub fn chart(&self, node: &Node) -> Option<Chart> {
        let part = self.target(node.find("chart")?.attr("r:id"))?;
        chart::read(&self.package.xml(part)?, self.theme)
    }
}

/// Position et taille d'un `xfrm`, en points.
pub fn place(shape: &mut Shape, xfrm: &Node) {
    let get = |child, name| {
        let n: Option<&Node> = xfrm.child(child);
        n.and_then(|n| n.number(name)).unwrap_or(0.0) / EMU
    };
    (shape.x, shape.y) = (get("off", "x"), get("off", "y"));
    (shape.w, shape.h) = (get("ext", "cx"), get("ext", "cy"));
    shape.turn = xfrm.number("rot").unwrap_or(0.0) / 60_000.0;
    let flag = |n| matches!(xfrm.attr(n), Some("1" | "true"));
    shape.flip = (flag("flipH"), flag("flipV"));
}

/// Repère d'un groupe : ramène ses enfants dans le repère du parent.
#[derive(Clone, Copy)]
pub struct Frame {
    scale: (f32, f32),
    shift: (f32, f32),
}

impl Frame {
    pub const PLAIN: Self = Self {
        scale: (1.0, 1.0),
        shift: (0.0, 0.0),
    };

    pub fn moved(x: f32, y: f32) -> Self {
        Self {
            shift: (x, y),
            ..Self::PLAIN
        }
    }

    /// `xfrm` d'un groupe, avec `chOff` et `chExt`.
    pub fn inside(self, xfrm: Option<&Node>) -> Self {
        let Some(x) = xfrm else { return self };
        let mut outer = Shape::default();
        place(&mut outer, x);
        self.apply(&mut outer);
        let get = |child, name| {
            let n: Option<&Node> = x.child(child);
            n.and_then(|n| n.number(name)).map(|v| v / EMU)
        };
        let ratio = |real: f32, own: Option<f32>, scale: f32| match own {
            Some(own) if own > 0.0 => real / own,
            _ => scale,
        };
        let scale = (
            ratio(outer.w, get("chExt", "cx"), self.scale.0),
            ratio(outer.h, get("chExt", "cy"), self.scale.1),
        );
        let start = (
            get("chOff", "x").unwrap_or(0.0),
            get("chOff", "y").unwrap_or(0.0),
        );
        Self {
            scale,
            shift: (outer.x - start.0 * scale.0, outer.y - start.1 * scale.1),
        }
    }

    pub fn apply(self, s: &mut Shape) {
        s.x = s.x * self.scale.0 + self.shift.0;
        s.y = s.y * self.scale.1 + self.shift.1;
        s.w *= self.scale.0;
        s.h *= self.scale.1;
    }
}

fn geometry(p: &Node) -> Option<Geometry> {
    if let Some(custom) = p.child("custGeom") {
        return Some(Geometry::Path(custom_path(custom)));
    }
    let preset = p.child("prstGeom")?;
    let adjust = |index: usize, default: f32| {
        let guide = preset.child("avLst").and_then(|l| l.children.get(index));
        let value = guide.and_then(|g| g.attr("fmla")?.strip_prefix("val ")?.trim().parse().ok());
        value.unwrap_or(default) / 100_000.0
    };
    Some(preset_shape(preset.attr("prst")?, &adjust))
}

fn preset_shape(name: &str, adjust: &dyn Fn(usize, f32) -> f32) -> Geometry {
    let polygon = |points: &[(f32, f32)]| {
        let mut path: Vec<_> = points.iter().map(|p| Segment::Line(p.0, p.1)).collect();
        path[0] = Segment::Move(points[0].0, points[0].1);
        path.push(Segment::Close);
        Geometry::Path(path)
    };
    let open = |points: &[(f32, f32)]| {
        let mut path: Vec<_> = points.iter().map(|p| Segment::Line(p.0, p.1)).collect();
        path[0] = Segment::Move(points[0].0, points[0].1);
        Geometry::Path(path)
    };
    // Une flèche : largeur du corps puis longueur de la pointe.
    let arrow = || {
        let half = adjust(0, 50_000.0).clamp(0.0, 1.0) / 2.0;
        let neck = 1.0 - adjust(1, 50_000.0).clamp(0.05, 1.0) * 0.6;
        [
            (0.0, 0.5 - half),
            (neck, 0.5 - half),
            (neck, 0.0),
            (1.0, 0.5),
            (neck, 1.0),
            (neck, 0.5 + half),
            (0.0, 0.5 + half),
        ]
    };
    match name {
        "roundRect" | "flowChartAlternateProcess" => {
            Geometry::Rounded(adjust(0, 16_667.0).clamp(0.0, 0.5))
        }
        "round2SameRect" | "round1Rect" | "round2DiagRect" => Geometry::Rounded(0.1),
        "flowChartTerminator" => Geometry::Rounded(0.5),
        "ellipse" | "flowChartConnector" | "donut" | "oval" => Geometry::Ellipse,
        "line" | "straightConnector1" => open(&[(0.0, 0.0), (1.0, 1.0)]),
        "bentConnector2" => open(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)]),
        n if n.starts_with("bentConnector") || n.starts_with("curvedConnector") => {
            let at = adjust(0, 50_000.0);
            open(&[(0.0, 0.0), (at, 0.0), (at, 1.0), (1.0, 1.0)])
        }
        "triangle" | "flowChartExtract" => {
            polygon(&[(adjust(0, 50_000.0), 0.0), (1.0, 1.0), (0.0, 1.0)])
        }
        "rtTriangle" => polygon(&[(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        "diamond" | "flowChartDecision" => {
            polygon(&[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)])
        }
        "parallelogram" | "flowChartInputOutput" => {
            polygon(&[(0.2, 0.0), (1.0, 0.0), (0.8, 1.0), (0.0, 1.0)])
        }
        "trapezoid" => polygon(&[(0.2, 0.0), (0.8, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        "pentagon" => polygon(&[
            (0.5, 0.0),
            (1.0, 0.38),
            (0.81, 1.0),
            (0.19, 1.0),
            (0.0, 0.38),
        ]),
        "hexagon" => polygon(&[
            (0.22, 0.0),
            (0.78, 0.0),
            (1.0, 0.5),
            (0.78, 1.0),
            (0.22, 1.0),
            (0.0, 0.5),
        ]),
        "octagon" => polygon(&[
            (0.29, 0.0),
            (0.71, 0.0),
            (1.0, 0.29),
            (1.0, 0.71),
            (0.71, 1.0),
            (0.29, 1.0),
            (0.0, 0.71),
            (0.0, 0.29),
        ]),
        "homePlate" => polygon(&[(0.0, 0.0), (0.8, 0.0), (1.0, 0.5), (0.8, 1.0), (0.0, 1.0)]),
        "chevron" => polygon(&[
            (0.0, 0.0),
            (0.75, 0.0),
            (1.0, 0.5),
            (0.75, 1.0),
            (0.0, 1.0),
            (0.25, 0.5),
        ]),
        "rightArrow" => polygon(&arrow()),
        "leftArrow" => polygon(&arrow().map(|(x, y)| (1.0 - x, y))),
        "downArrow" => polygon(&arrow().map(|(x, y)| (y, x))),
        "upArrow" => polygon(&arrow().map(|(x, y)| (y, 1.0 - x))),
        "leftRightArrow" => polygon(&[
            (0.0, 0.5),
            (0.2, 0.0),
            (0.2, 0.25),
            (0.8, 0.25),
            (0.8, 0.0),
            (1.0, 0.5),
            (0.8, 1.0),
            (0.8, 0.75),
            (0.2, 0.75),
            (0.2, 1.0),
        ]),
        "plus" | "mathPlus" => polygon(&[
            (0.3, 0.0),
            (0.7, 0.0),
            (0.7, 0.3),
            (1.0, 0.3),
            (1.0, 0.7),
            (0.7, 0.7),
            (0.7, 1.0),
            (0.3, 1.0),
            (0.3, 0.7),
            (0.0, 0.7),
            (0.0, 0.3),
            (0.3, 0.3),
        ]),
        "star5" => {
            let point = |i: usize| {
                let angle = i as f32 * std::f32::consts::PI / 5.0;
                let r = if i % 2 == 0 { 0.5 } else { 0.19 };
                (0.5 + r * angle.sin(), 0.5 - r * angle.cos())
            };
            polygon(&std::array::from_fn::<_, 10, _>(point))
        }
        "leftBracket" | "leftBrace" => open(&[(1.0, 0.0), (0.0, 0.0), (0.0, 1.0), (1.0, 1.0)]),
        "rightBracket" | "rightBrace" => open(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        _ => Geometry::Rectangle,
    }
}

fn custom_path(node: &Node) -> Vec<Segment> {
    let mut out = Vec::new();
    for path in node.child("pathLst").iter().flat_map(|l| l.all("path")) {
        let size = |n| path.number(n).filter(|v| *v > 0.0).unwrap_or(1.0);
        let (w, h) = (size("w"), size("h"));
        let mut now = (0.0, 0.0);
        for step in &path.children {
            let points: Vec<(f32, f32)> = step
                .all("pt")
                .map(|p| {
                    let get = |n| p.number(n).unwrap_or(0.0);
                    (get("x") / w, get("y") / h)
                })
                .collect();
            match (&*step.name, &points[..]) {
                ("moveTo", [p]) => out.push(Segment::Move(p.0, p.1)),
                ("lnTo", [p]) => out.push(Segment::Line(p.0, p.1)),
                ("cubicBezTo", [a, b, c]) => {
                    out.push(Segment::Curve([a.0, a.1, b.0, b.1, c.0, c.1]));
                }
                ("quadBezTo", [a, b]) => {
                    let mix = |from: (f32, f32)| {
                        let part = |p: f32, q: f32| p + (q - p) * 2.0 / 3.0;
                        (part(from.0, a.0), part(from.1, a.1))
                    };
                    let (p, q) = (mix(now), mix(*b));
                    out.push(Segment::Curve([p.0, p.1, q.0, q.1, b.0, b.1]));
                }
                ("arcTo", _) => {
                    let get = |n| step.number(n).unwrap_or(0.0);
                    let (rx, ry) = (get("wR") / w, get("hR") / h);
                    let start = (get("stAng") / 60_000.0).to_radians();
                    let sweep = (get("swAng") / 60_000.0).to_radians();
                    let center = (now.0 - rx * start.cos(), now.1 - ry * start.sin());
                    let steps = (sweep.abs() / 0.2).ceil().clamp(1.0, 64.0) as usize;
                    for i in 1..=steps {
                        let a = start + sweep * i as f32 / steps as f32;
                        now = (center.0 + rx * a.cos(), center.1 + ry * a.sin());
                        out.push(Segment::Line(now.0, now.1));
                    }
                }
                ("close", _) => out.push(Segment::Close),
                _ => {}
            }
            now = points.last().copied().unwrap_or(now);
        }
    }
    out
}

/// Propriétés de paragraphe DrawingML, de la moins à la plus prioritaire.
pub fn apply_paragraph(para: &mut Para, bullet: &mut Bullet, node: &Node, scope: &Scope) {
    let emu = |n| node.number(n).map(|v| v / EMU);
    if let Some(v) = emu("marL") {
        para.left = v;
    }
    if let Some(v) = emu("indent") {
        para.first = v;
    }
    if let Some(v) = node.attr("algn") {
        para.align = match v {
            "ctr" => Align::Center,
            "r" => Align::Right,
            "just" | "dist" => Align::Justify,
            _ => Align::Left,
        };
    }
    // Un écart en pourcentage dépend de la taille du texte : il est gardé négatif.
    let gap = |name| {
        let n = node.child(name)?;
        match n.val("spcPts") {
            Some(v) => v.parse::<f32>().ok().map(|v| v / 100.0),
            None => percent(n.val("spcPct")?).map(|v| -v),
        }
    };
    if let Some(v) = gap("spcBef") {
        para.before = v;
    }
    if let Some(v) = gap("spcAft") {
        para.after = v;
    }
    match gap("lnSpc") {
        Some(v) if v > 0.0 => para.spacing = Spacing::Exactly(v),
        Some(v) if v < 0.0 => para.spacing = Spacing::Times(-v),
        _ => {}
    }
    for c in &node.children {
        match &*c.name {
            "buNone" => bullet.kind = BulletKind::None,
            "buChar" => bullet.kind = BulletKind::Char(c.attr("char").unwrap_or("•").into()),
            "buAutoNum" => {
                let start = c.number("startAt").unwrap_or(1.0) as u32;
                let kind = c.attr("type").unwrap_or_default().into();
                bullet.kind = BulletKind::Number(kind, start);
            }
            "buBlip" => bullet.kind = BulletKind::Char("•".into()),
            "buFont" => bullet.font = c.attr("typeface").map(|f| scope.theme.font(f)),
            "buClr" => bullet.color = color(c, scope.theme, 0).map(|c| c.0),
            "buSzPct" => bullet.size = c.attr("val").and_then(percent).unwrap_or(1.0),
            "tabLst" => {
                para.tabs = c
                    .all("tab")
                    .filter_map(|t| {
                        Some(Tab {
                            at: t.number("pos")? / EMU,
                            align: match t.attr("algn") {
                                Some("r") => Align::Right,
                                Some("ctr") => Align::Center,
                                _ => Align::Left,
                            },
                            dots: false,
                        })
                    })
                    .collect();
            }
            _ => {}
        }
    }
}

/// « 90% » ou 90000.
fn percent(text: &str) -> Option<f32> {
    match text.strip_suffix('%') {
        Some(v) => v.parse::<f32>().ok().map(|v| v / 100.0),
        None => text.parse::<f32>().ok().map(|v| v / 100_000.0),
    }
}

#[derive(Clone, Debug)]
pub struct Bullet {
    pub kind: BulletKind,
    pub font: Option<Arc<str>>,
    pub color: Option<Rgb>,
    pub size: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BulletKind {
    None,
    Char(String),
    Number(String, u32),
}

impl Default for Bullet {
    fn default() -> Self {
        Self {
            kind: BulletKind::None,
            font: None,
            color: None,
            size: 1.0,
        }
    }
}

pub fn apply_run(style: &mut Style, node: &Node, scope: &Scope) {
    let flag = |n| node.attr(n).map(|v| matches!(v, "1" | "true"));
    if let Some(v) = node.number("sz") {
        style.size = v / 100.0;
    }
    style.bold = flag("b").unwrap_or(style.bold);
    style.italic = flag("i").unwrap_or(style.italic);
    if let Some(u) = node.attr("u") {
        style.underline = u != "none";
    }
    if let Some(s) = node.attr("strike") {
        style.strike = s != "noStrike";
    }
    if let Some(c) = node.attr("cap") {
        style.caps = c != "none";
    }
    if let Some(v) = node.number("baseline") {
        style.raise = v.partial_cmp(&0.0).map_or(0, |o| o as i8);
    }
    match scope.fill(node, 0) {
        Some(Fill::Solid(c, _)) => style.color = c,
        Some(Fill::Gradient(stops, _)) => style.color = stops[0].1,
        _ => {}
    }
    if let Some((c, _)) = node
        .child("highlight")
        .and_then(|h| color(h, scope.theme, 0))
    {
        style.back = Some(c);
    }
    if let Some(f) = node.child("latin").and_then(|l| l.attr("typeface")) {
        style.font = scope.theme.font(f);
    }
    if node
        .child("hlinkClick")
        .is_some_and(|h| h.attr("r:id") != Some(""))
    {
        style.underline = true;
        if let Some(c) = scope.theme.color("hlink") {
            style.color = c;
        }
    }
}

/// Texte d'un `txBody`. `lists` : styles de niveaux hérités, du plus général au plus précis.
pub fn text_body(node: &Node, lists: &[&Node], base: &Style, scope: &Scope) -> Body {
    let mut body = Body::default();
    let empty = Node::default();
    let own = node.child("lstStyle").unwrap_or(&empty);
    let mut counters: Vec<(String, u32)> = vec![Default::default(); 10];
    // Réduction choisie par PowerPoint pour faire tenir le texte.
    let shrink = node.path(&["bodyPr", "normAutofit"]);
    let factor = |name| shrink.and_then(|s| s.attr(name)).and_then(percent);
    let (font, tight) = (
        factor("fontScale").unwrap_or(1.0),
        factor("lnSpcReduction").unwrap_or(0.0),
    );
    for p in node.all("p") {
        let mut para = Para::default();
        let mut style = base.clone();
        let mut bullet = Bullet::default();
        let own_properties = p.child("pPr");
        let level = own_properties.and_then(|n| n.number("lvl")).unwrap_or(0.0) as usize;
        let level = level.min(8);
        let name = format!("lvl{}pPr", level + 1);
        for list in lists.iter().chain([&own]) {
            for name in ["defPPr", &name] {
                let Some(properties) = list.child(name) else {
                    continue;
                };
                apply_paragraph(&mut para, &mut bullet, properties, scope);
                if let Some(run) = properties.child("defRPr") {
                    apply_run(&mut style, run, scope);
                }
            }
        }
        if let Some(properties) = own_properties {
            apply_paragraph(&mut para, &mut bullet, properties, scope);
        }
        for r in &p.children {
            let mut style = style.clone();
            if let Some(properties) = r.child("rPr") {
                apply_run(&mut style, properties, scope);
            }
            style.size *= font;
            let text = match &*r.name {
                "r" | "fld" => r.child("t").map(Node::content).unwrap_or_default(),
                "br" => "\n".into(),
                "m" => r.content(),
                _ => continue,
            };
            para.runs.push(Run {
                text,
                style,
                object: None,
            });
        }
        para.mark = style;
        if let Some(end) = p.child("endParaRPr") {
            apply_run(&mut para.mark, end, scope);
        }
        para.mark.size *= font;
        let size = para.runs.first().map_or(para.mark.size, |r| r.style.size);
        let resolve = |v: f32| if v < 0.0 { -v * size * 1.2 } else { v };
        para.before = resolve(para.before) * font;
        para.after = resolve(para.after) * font;
        if let Spacing::Times(t) = &mut para.spacing {
            *t = (*t - tight).max(0.5);
        }
        let filled = para.runs.iter().any(|r| !r.text.trim().is_empty());
        label(&mut para, &bullet, &mut counters, level, filled);
        body.blocks.push(Block::Para(para));
    }
    body
}

fn label(
    para: &mut Para,
    bullet: &Bullet,
    counters: &mut [(String, u32)],
    level: usize,
    filled: bool,
) {
    if !matches!(bullet.kind, BulletKind::Number(..)) {
        counters[level] = Default::default();
    }
    for deeper in &mut counters[level + 1..] {
        *deeper = Default::default();
    }
    if !filled {
        return;
    }
    let text = match &bullet.kind {
        BulletKind::None => return,
        BulletKind::Char(c) => match bullet.font.as_deref() {
            Some(font) => symbols(font, c),
            None => c.clone(),
        },
        BulletKind::Number(kind, start) => {
            let counter = &mut counters[level];
            if counter.0 != *kind {
                *counter = (kind.clone(), *start);
            } else {
                counter.1 += 1;
            }
            let format = match kind {
                k if k.starts_with("alphaLc") => "lowerLetter",
                k if k.starts_with("alphaUc") => "upperLetter",
                k if k.starts_with("romanLc") => "lowerRoman",
                k if k.starts_with("romanUc") => "upperRoman",
                _ => "decimal",
            };
            let number = numeral(counter.1, format);
            match kind {
                k if k.ends_with("ParenBoth") => format!("({number})"),
                k if k.ends_with("ParenR") => format!("{number})"),
                k if k.ends_with("Plain") => number,
                _ => format!("{number}."),
            }
        }
    };
    let mut style = para.runs.first().map_or(&para.mark, |r| &r.style).clone();
    style.underline = false;
    style.size *= bullet.size;
    style.color = bullet.color.unwrap_or(style.color);
    if let Some(font) = bullet.font.as_ref().filter(|f| !is_symbolic(f)) {
        style.font = font.clone();
    }
    para.label = Some(Run {
        text,
        style,
        object: None,
    });
}

pub fn is_symbolic(font: &str) -> bool {
    let font = font.to_ascii_lowercase();
    font == "symbol" || font.starts_with("wingdings") || font == "webdings"
}

/// Équivalent Unicode des puces des polices symboles, qui peuvent manquer.
pub fn symbols(font: &str, text: &str) -> String {
    if !is_symbolic(font) {
        return text.into();
    }
    let symbol = font.eq_ignore_ascii_case("symbol");
    text.chars()
        .map(|c| {
            let code = match c as u32 {
                v @ 0xF020..=0xF0FF => v - 0xF000,
                v => v,
            };
            match (symbol, code) {
                (true, 0xB7) => '•',
                (true, 0xAE) => '→',
                (true, 0xB3) => '≥',
                (true, 0xA3) => '≤',
                (true, 0x2D) => '−',
                (true, 0xB4) => '×',
                (true, 0xB1) => '±',
                (true, v @ 0x61..=0x7A) => {
                    const GREEK: &str = "αβχδεφγηιϕκλμνοπθρστυϖωξψζ";
                    GREEK.chars().nth(v as usize - 0x61).unwrap_or(c)
                }
                (false, 0x6C) => '●',
                (false, 0x6E) => '■',
                (false, 0x6F | 0xA8) => '□',
                (false, 0x71) => '❑',
                (false, 0x75) => '◆',
                (false, 0x76) => '❖',
                (false, 0xA7) => '▪',
                (false, 0xD8) => '➢',
                (false, 0xE0 | 0xF0) => '→',
                (false, 0xFC) => '✓',
                (false, 0xFB) => '✗',
                (false, 0xFE) => '☑',
                (false, 0x4A) => '☺',
                (_, 0x20..=0x7E) if !symbol => '•',
                (_, 0x80..) => '•',
                (_, v) => char::from_u32(v).unwrap_or(c),
            }
        })
        .collect()
}

pub fn numeral(value: u32, format: &str) -> String {
    let upper = format.starts_with("upper");
    let text = match format {
        "lowerLetter" | "upperLetter" if value > 0 => {
            let letter = char::from(b'a' + ((value - 1) % 26) as u8);
            let times = (value - 1) / 26 + 1;
            String::from_iter(std::iter::repeat_n(letter, times.min(20) as usize))
        }
        "lowerRoman" | "upperRoman" if value > 0 && value < 5000 => {
            const STEPS: [(u32, &str); 13] = [
                (1000, "m"),
                (900, "cm"),
                (500, "d"),
                (400, "cd"),
                (100, "c"),
                (90, "xc"),
                (50, "l"),
                (40, "xl"),
                (10, "x"),
                (9, "ix"),
                (5, "v"),
                (4, "iv"),
                (1, "i"),
            ];
            let mut left = value;
            let mut out = String::new();
            for (step, text) in STEPS {
                while left >= step {
                    out.push_str(text);
                    left -= step;
                }
            }
            out
        }
        "decimalZero" => format!("{value:02}"),
        "none" => String::new(),
        "bullet" => "•".into(),
        "ordinal" => match crate::lang::tr(value == 1, false) {
            true => "1er".into(),
            false => format!("{value}{}", crate::lang::tr("e", "th")),
        },
        _ => value.to_string(),
    };
    if upper {
        text.to_uppercase()
    } else {
        text
    }
}

/// Ce qui distingue une forme de Word, d'Excel ou de PowerPoint.
pub trait Host {
    /// Forme de départ, avec ses propriétés héritées ; `None` pour l'ignorer.
    fn start(&mut self, node: &Node) -> Option<Shape>;
    fn body(&mut self, node: &Node, shape: &Shape) -> Option<Body>;
    fn table(&mut self, _node: &Node) -> Option<Table> {
        None
    }
}

/// Formes d'un arbre (`spTree`, groupe, `graphicData`…), mises à plat dans l'ordre de dessin.
pub fn collect(
    node: &Node,
    scope: &Scope,
    frame: Frame,
    host: &mut dyn Host,
    out: &mut Vec<Shape>,
) {
    for n in &node.children {
        match &*n.name {
            "sp" | "wsp" | "cxnSp" | "pic" => {
                let hidden = n
                    .children
                    .iter()
                    .find_map(|c| c.child("cNvPr")?.attr("hidden"));
                if matches!(hidden, Some("1" | "true")) {
                    continue;
                }
                let Some(mut shape) = host.start(n) else {
                    continue;
                };
                let properties = n.child("spPr");
                if let Some(x) = properties.and_then(|p| p.child("xfrm")) {
                    place(&mut shape, x);
                }
                if &*n.name == "pic" {
                    let picture = n.child("blipFill").and_then(|f| scope.picture(f));
                    shape.fill = picture.map_or(Fill::None, Fill::Picture);
                }
                let picture = shape.fill.clone();
                scope.dress(&mut shape, properties, n.child("style"));
                if &*n.name == "pic" && matches!(picture, Fill::Picture(_)) {
                    shape.fill = picture;
                }
                shape.body = host.body(n, &shape);
                frame.apply(&mut shape);
                out.push(shape);
            }
            "grpSp" | "wgp" => {
                let xfrm = n.child("grpSpPr").and_then(|p| p.child("xfrm"));
                collect(n, scope, frame.inside(xfrm), host, out);
            }
            "graphicFrame" => {
                let mut shape = Shape::default();
                if let Some(x) = n.child("xfrm") {
                    place(&mut shape, x);
                }
                frame.apply(&mut shape);
                let Some(data) = n.path(&["graphic", "graphicData"]) else {
                    continue;
                };
                graphic(data, scope, shape, host, out);
            }
            "wpc" => collect(n, scope, frame, host, out),
            _ => {}
        }
    }
}

/// Contenu d'un cadre : tableau, graphique, diagramme SmartArt ou objet incorporé.
pub fn graphic(
    data: &Node,
    scope: &Scope,
    mut shape: Shape,
    host: &mut dyn Host,
    out: &mut Vec<Shape>,
) {
    if let Some(table) = data.child("tbl") {
        shape.table = host.table(table);
        out.push(shape);
    } else if data.child("chart").is_some() {
        shape.chart = scope.chart(data);
        out.push(shape);
    } else if data.child("relIds").is_some() {
        diagram(data, scope, &shape, out);
    } else if let Some(mut picture) = data.find("pic").and_then(|p| {
        let fill = scope.picture(p.child("blipFill")?)?;
        Some(Shape {
            fill: Fill::Picture(fill),
            ..shape
        })
    }) {
        picture.geometry = Geometry::Rectangle;
        out.push(picture);
    }
}

/// SmartArt : Office enregistre le dessin obtenu à côté du modèle.
fn diagram(data: &Node, scope: &Scope, outer: &Shape, out: &mut Vec<Shape>) {
    let part = || {
        let model = scope.target(data.child("relIds")?.attr("r:dm"))?;
        // La relation vers le dessin ne porte pas le même numéro que le modèle, sauf dans
        // le nom de fichier : data1.xml, drawing1.xml.
        let number: String = model.chars().filter(char::is_ascii_digit).collect();
        let drawings = scope
            .relations
            .values()
            .filter(|r| r.kind == "diagramDrawing");
        let named = |t: &str| {
            let digits: String = t.chars().filter(char::is_ascii_digit).collect();
            digits == number
        };
        let all: Vec<&str> = drawings.map(|r| r.target.as_str()).collect();
        all.iter().find(|t| named(t)).or(all.first()).copied()
    };
    let Some(part) = part() else { return };
    let Some(root) = scope.package.xml(part) else {
        return;
    };
    let relations = scope.package.relations(part);
    let inner = Scope {
        relations: &relations,
        ..*scope
    };
    if let Some(tree) = root.child("spTree") {
        let frame = Frame::moved(outer.x, outer.y);
        collect(tree, &inner, frame, &mut Plain { scope: &inner }, out);
    }
}

/// Formes sans héritage : Excel et SmartArt.
pub struct Plain<'a> {
    pub scope: &'a Scope<'a>,
}

impl Host for Plain<'_> {
    fn start(&mut self, _: &Node) -> Option<Shape> {
        Some(Shape::default())
    }
    fn body(&mut self, node: &Node, _: &Shape) -> Option<Body> {
        let text = node.child("txBody")?;
        let mut style = Style {
            font: self.scope.theme.minor.clone(),
            size: 18.0,
            ..Default::default()
        };
        if &*node.name == "sp" && node.child("txXfrm").is_none() {
            style.size = 11.0;
        }
        if let Some(font) = node.path(&["style", "fontRef"]) {
            if let Some((c, _)) = color(font, self.scope.theme, 0) {
                style.color = c;
            }
        }
        let mut body = text_body(text, &[], &style, self.scope);
        body_properties(&mut body, &[text.child("bodyPr")]);
        Some(body)
    }
}

/// `bodyPr`, du plus général au plus précis.
pub fn body_properties(body: &mut Body, nodes: &[Option<&Node>]) {
    for n in nodes.iter().flatten() {
        for (i, name) in ["lIns", "tIns", "rIns", "bIns"].iter().enumerate() {
            if let Some(v) = n.number(name) {
                body.padding[i] = v / EMU;
            }
        }
        match n.attr("anchor") {
            Some("ctr") => body.anchor = Anchor::Middle,
            Some("b") => body.anchor = Anchor::Bottom,
            Some(_) => body.anchor = Anchor::Top,
            None => {}
        }
        if let Some(w) = n.attr("wrap") {
            body.wrap = w != "none";
        }
        match n.attr("vert") {
            Some("vert" | "eaVert") => body.turn = 1,
            Some("vert270") => body.turn = 3,
            Some(_) => body.turn = 0,
            None => {}
        }
        // Une échelle déjà appliquée ne laisse que les écarts de police à rattraper.
        for c in &n.children {
            match &*c.name {
                "normAutofit" => body.fit = true,
                "noAutofit" | "spAutoFit" => body.fit = false,
                _ => {}
            }
        }
    }
}
