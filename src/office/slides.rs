//! Présentations PowerPoint modernes (pptx, pptm, ppsx, potx).
use super::drawing::{self, Frame, Host, Scope, Theme, EMU};
use super::model::*;
use super::package::{of_kind, Package};
use super::word::spans;
use super::xml::Node;
use std::collections::HashMap;
use std::rc::Rc;

const MAX_SLIDES: usize = 2000;

/// Masque ou disposition, avec ce qu'il faut pour dessiner ses formes.
struct Layer {
    root: Node,
    relations: super::package::Relations,
    tree: Node,
}

impl Layer {
    fn load(package: &Package, part: &str) -> Option<Self> {
        let root = package.xml(part)?;
        let tree = root.path(&["cSld", "spTree"]).cloned().unwrap_or_default();
        Some(Self {
            relations: package.relations(part),
            root,
            tree,
        })
    }
}

/// Présentation ouverte ; une diapositive n'est lue que si elle est demandée.
pub struct Slides<'a> {
    package: &'a Package<'a>,
    parts: Vec<String>,
    pub size: (f32, f32),
    text: Option<Node>,
    styles: Vec<Node>,
}

impl<'a> Slides<'a> {
    pub fn open(package: &'a Package<'a>) -> Option<Self> {
        let main = package
            .main()
            .unwrap_or_else(|| "ppt/presentation.xml".into());
        let root = package.xml(&main)?;
        let relations = package.relations(&main);
        let list = root.child("sldIdLst");
        let parts = list
            .iter()
            .flat_map(|l| l.all("sldId"))
            .filter_map(|s| Some(relations.get(s.attr("r:id")?)?.target.clone()))
            .take(MAX_SLIDES)
            .collect();
        let size = root.child("sldSz");
        let edge = |name, default| {
            let v = size.and_then(|s| s.number(name)).unwrap_or(default) / EMU;
            v.clamp(36.0, 5000.0)
        };
        let styles = of_kind(&relations, "tableStyles").and_then(|p| package.xml(p));
        Some(Self {
            package,
            parts,
            size: (edge("cx", 12_192_000.0), edge("cy", 6_858_000.0)),
            text: root.child("defaultTextStyle").cloned(),
            styles: styles.map(|s| s.children).unwrap_or_default(),
        })
    }

    pub fn len(&self) -> usize {
        self.parts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    pub fn slide(&self, index: usize) -> Option<Slide> {
        let package = self.package;
        let slide = Layer::load(package, self.parts.get(index)?)?;
        let layout = of_kind(&slide.relations, "slideLayout");
        let layout = layout.and_then(|p| Layer::load(package, p));
        let master = layout
            .as_ref()
            .and_then(|l| of_kind(&l.relations, "slideMaster"));
        let master = master.and_then(|p| Layer::load(package, p));
        let theme = master.as_ref().and_then(|m| of_kind(&m.relations, "theme"));
        let theme = Theme::read(package, theme);
        let own_map = [Some(&slide), layout.as_ref()];
        let own_map = own_map
            .iter()
            .flatten()
            .find_map(|l| l.root.path(&["clrMapOvr", "overrideClrMapping"]));
        let map = own_map.or_else(|| master.as_ref()?.root.child("clrMap"));
        let theme = theme.mapped(map);

        let mut out = Slide {
            background: Fill::Solid(theme.color("bg1").unwrap_or(0xFFFFFF), 1.0),
            ..Default::default()
        };
        let layers = [Some(&slide), layout.as_ref(), master.as_ref()];
        for layer in layers.iter().flatten() {
            let Some(bg) = layer.root.path(&["cSld", "bg"]) else {
                continue;
            };
            let scope = self.scope(layer, &theme);
            let fill = match (bg.child("bgPr"), bg.child("bgRef")) {
                (Some(p), _) => scope.fill(p, 0),
                (_, Some(r)) => {
                    let holder = drawing::color(r, &theme, 0).map_or(0xFFFFFF, |c| c.0);
                    Some(scope.theme_fill(r.number("idx").unwrap_or(0.0) as usize, holder))
                }
                _ => None,
            };
            if let Some(fill) = fill.filter(|f| *f != Fill::None) {
                out.background = fill;
            }
            break;
        }
        let hides = |l: Option<&Layer>| {
            l.is_some_and(|l| matches!(l.root.attr("showMasterSp"), Some("0" | "false")))
        };
        let show_layout = !hides(Some(&slide));
        let show_master = show_layout && !hides(layout.as_ref());
        for (layer, show) in [
            (master.as_ref(), show_master),
            (layout.as_ref(), show_layout),
            (Some(&slide), true),
        ] {
            let Some(layer) = layer.filter(|_| show) else {
                continue;
            };
            let scope = self.scope(layer, &theme);
            let mut host = Deck2 {
                deck: self,
                scope: &scope,
                layout: layout.as_ref(),
                master: master.as_ref(),
                own: std::ptr::eq(layer, &slide),
                number: index + 1,
                cache: HashMap::new(),
            };
            drawing::collect(
                &layer.tree,
                &scope,
                Frame::PLAIN,
                &mut host,
                &mut out.shapes,
            );
        }
        Some(out)
    }

    fn scope<'s>(&'s self, layer: &'s Layer, theme: &'s Theme) -> Scope<'s> {
        Scope {
            package: self.package,
            relations: &layer.relations,
            theme,
        }
    }
}

struct Deck2<'s> {
    deck: &'s Slides<'s>,
    scope: &'s Scope<'s>,
    layout: Option<&'s Layer>,
    master: Option<&'s Layer>,
    /// Formes de la diapositive elle-même, et non d'un masque.
    own: bool,
    number: usize,
    cache: HashMap<String, Rc<Vec<&'s Node>>>,
}

fn placeholder(node: &Node) -> Option<&Node> {
    let holder = |c: &'_ Node| c.child("nvPr").is_some();
    node.children
        .iter()
        .find(|c| holder(c))?
        .path(&["nvPr", "ph"])
}

fn family(kind: &str) -> &str {
    match kind {
        "ctrTitle" => "title",
        "subTitle" | "obj" => "body",
        k => k,
    }
}

impl<'s> Deck2<'s> {
    /// Emplacements hérités : masque puis disposition.
    fn inherited(&mut self, ph: &Node) -> Rc<Vec<&'s Node>> {
        let kind = ph.attr("type").unwrap_or("obj");
        let index = ph.attr("idx");
        let key = format!("{kind}/{}", index.unwrap_or_default());
        if let Some(found) = self.cache.get(&key) {
            return found.clone();
        }
        let shapes = |l: Option<&'s Layer>| {
            let all = l.map(|l| l.tree.children.iter()).into_iter().flatten();
            all.filter_map(|n| Some((n, placeholder(n)?)))
        };
        let of = |p: &Node| p.attr("type").unwrap_or("obj").to_string();
        let same_index = |p: &Node| index.is_some() && p.attr("idx") == index;
        let near = shapes(self.layout)
            .find(|(_, p)| same_index(p))
            .or_else(|| shapes(self.layout).find(|(_, p)| family(&of(p)) == family(kind)));
        let wanted = near.map_or(kind.to_string(), |(_, p)| of(p));
        let far = shapes(self.master).find(|(_, p)| family(&of(p)) == family(&wanted));
        let found: Vec<_> = [far, near].into_iter().flatten().map(|(n, _)| n).collect();
        let found = Rc::new(found);
        self.cache.insert(key, found.clone());
        found
    }
}

impl Host for Deck2<'_> {
    fn start(&mut self, node: &Node) -> Option<Shape> {
        let mut shape = Shape::default();
        let Some(ph) = placeholder(node) else {
            return Some(shape);
        };
        if !self.own {
            // Un emplacement de masque n'est qu'un modèle.
            return None;
        }
        for n in self.inherited(ph).iter() {
            let Some(p) = n.child("spPr") else { continue };
            if let Some(x) = p.child("xfrm") {
                drawing::place(&mut shape, x);
            }
            self.scope.dress(&mut shape, Some(p), n.child("style"));
        }
        Some(shape)
    }

    fn body(&mut self, node: &Node, _: &Shape) -> Option<Body> {
        let text = node.child("txBody")?;
        let ph = placeholder(node);
        let inherited = ph.map(|p| self.inherited(p)).unwrap_or_default();
        let kind = ph.map(|p| {
            let own = p.attr("type").unwrap_or("obj");
            let real = inherited.last().and_then(|n| placeholder(n)?.attr("type"));
            family(if own == "obj" {
                real.unwrap_or(own)
            } else {
                own
            })
            .to_string()
        });
        let list = match kind.as_deref() {
            Some("title") => "titleStyle",
            Some("body" | "tbl" | "chart" | "pic" | "media" | "clipArt" | "dgm") => "bodyStyle",
            _ => "otherStyle",
        };
        let mut lists: Vec<&Node> = self.deck.text.iter().collect();
        let master = self.master.and_then(|m| m.root.path(&["txStyles", list]));
        lists.extend(master);
        let bodies: Vec<&Node> = inherited.iter().filter_map(|n| n.child("txBody")).collect();
        lists.extend(bodies.iter().filter_map(|b| b.child("lstStyle")));
        let theme = self.scope.theme;
        let mut style = Style {
            font: theme.minor.clone(),
            size: 18.0,
            color: theme.color("tx1").unwrap_or(0),
            ..Default::default()
        };
        // Un numéro de date ou de page garde la petite taille de son modèle.
        if let Some(font) = node.path(&["style", "fontRef"]) {
            if let Some((c, _)) = drawing::color(font, theme, 0) {
                style.color = c;
                // La couleur de la référence passe avant celle des listes générales.
                lists.retain(|l| &*l.name != "defaultTextStyle" && &*l.name != "otherStyle");
            }
        }
        let mut body = drawing::text_body(text, &lists, &style, self.scope);
        let own = text.child("bodyPr");
        let mut properties: Vec<_> = bodies.iter().map(|b| b.child("bodyPr")).collect();
        properties.push(own);
        drawing::body_properties(&mut body, &properties);
        for b in &mut body.blocks {
            let Block::Para(p) = b else { continue };
            for r in &mut p.runs {
                if r.text == "‹N°›" || r.text == "‹#›" {
                    r.text = self.number.to_string();
                }
            }
        }
        Some(body)
    }

    fn table(&mut self, node: &Node) -> Option<Table> {
        Some(self.read_table(node))
    }
}

impl Deck2<'_> {
    fn read_table(&self, node: &Node) -> Table {
        let theme = self.scope.theme;
        let mut table = Table::default();
        for c in node.child("tblGrid").iter().flat_map(|g| g.all("gridCol")) {
            table.columns.push(c.number("w").unwrap_or(0.0) / EMU);
        }
        table.columns.truncate(200);
        let p = node.child("tblPr");
        let id = p
            .and_then(|p| p.child("tableStyleId"))
            .map(|i| i.text.trim().to_string());
        let style = id.as_deref().and_then(|id| {
            self.deck
                .styles
                .iter()
                .find(|s| s.attr("styleId") == Some(id))
        });
        let on = |name| p.is_some_and(|p| matches!(p.attr(name), Some("1" | "true")));
        let rows: Vec<&Node> = node.all("tr").collect();
        let count = rows.len();
        for (r, row) in rows.into_iter().enumerate() {
            let mut out = Row {
                height: row.number("h").unwrap_or(0.0) / EMU,
                ..Default::default()
            };
            let cells: Vec<&Node> = row.all("tc").collect();
            let last = cells.len().saturating_sub(1);
            for (i, c) in cells.iter().enumerate() {
                let flag = |n| matches!(c.attr(n), Some("1" | "true"));
                if flag("hMerge") {
                    continue;
                }
                let band = (r - usize::from(on("firstRow") && r > 0)) % 2 == 0;
                let mut parts = vec!["wholeTbl"];
                let first_row = on("firstRow") && r == 0;
                let last_row = on("lastRow") && r + 1 == count;
                if on("bandRow") && !first_row && !last_row {
                    parts.push(if band { "band1H" } else { "band2H" });
                }
                for (yes, name) in [
                    (on("firstCol") && i == 0, "firstCol"),
                    (on("lastCol") && i == last, "lastCol"),
                    (first_row, "firstRow"),
                    (last_row, "lastRow"),
                ] {
                    if yes {
                        parts.push(name);
                    }
                }
                let mut text = Style {
                    font: theme.minor.clone(),
                    size: 18.0,
                    color: theme.color("tx1").unwrap_or(0),
                    ..Default::default()
                };
                let mut cell = Cell {
                    span: c.number("gridSpan").unwrap_or(1.0).clamp(1.0, 200.0) as usize,
                    merged: flag("vMerge"),
                    padding: [7.2, 3.6, 7.2, 3.6],
                    ..Default::default()
                };
                let solid = |fill| match fill {
                    Some(Fill::Solid(c, _)) => Some(Some(c)),
                    Some(Fill::Gradient(s, _)) => Some(Some(s[0].1)),
                    Some(Fill::None) => Some(None),
                    _ => None,
                };
                for part in parts.iter().filter_map(|n| style?.child(n)) {
                    if let Some(t) = part.child("tcTxStyle") {
                        text.bold = t.attr("b").map_or(text.bold, |b| b == "on");
                        text.italic = t.attr("i").map_or(text.italic, |b| b == "on");
                        text.color = drawing::color(t, theme, 0).map_or(text.color, |c| c.0);
                    }
                    let Some(s) = part.child("tcStyle") else {
                        continue;
                    };
                    let fill = s.child("fill").and_then(|f| self.scope.fill(f, 0));
                    cell.fill = solid(fill).unwrap_or(cell.fill);
                    let Some(b) = s.child("tcBdr") else { continue };
                    let edge = |outer, inner, at_edge: bool| {
                        let n = b.child(if at_edge { outer } else { inner })?.child("ln")?;
                        self.scope.stroke(n, 0, 1.0)
                    };
                    for (side, found) in [
                        edge("left", "insideV", i == 0),
                        edge("top", "insideH", r == 0),
                        edge("right", "insideV", i == last),
                        edge("bottom", "insideH", r + 1 == count),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        cell.borders[side] = found.unwrap_or(cell.borders[side]);
                    }
                }
                if let Some(p) = c.child("tcPr") {
                    cell.fill = solid(self.scope.fill(p, 0)).unwrap_or(cell.fill);
                    let names = [
                        ("lnL", "marL"),
                        ("lnT", "marT"),
                        ("lnR", "marR"),
                        ("lnB", "marB"),
                    ];
                    for (side, (line, margin)) in names.into_iter().enumerate() {
                        if let Some(l) = p.child(line) {
                            let found = self.scope.stroke(l, 0, 1.0);
                            cell.borders[side] = found.unwrap_or(cell.borders[side]);
                        }
                        if let Some(v) = p.number(margin) {
                            cell.padding[side] = v / EMU;
                        }
                    }
                    cell.anchor = match p.attr("anchor") {
                        Some("ctr") => Anchor::Middle,
                        Some("b") => Anchor::Bottom,
                        _ => Anchor::Top,
                    };
                }
                if let Some(t) = c.child("txBody").filter(|_| !cell.merged) {
                    cell.blocks = drawing::text_body(t, &[], &text, self.scope).blocks;
                }
                out.cells.push(cell);
            }
            table.rows.push(out);
        }
        spans(&mut table);
        table
    }
}
