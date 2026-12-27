//! Documents Word modernes (docx, docm, dotx).
use super::drawing::{self, Frame, Host, Scope, Theme, EMU};
use super::model::*;
use super::package::{of_kind, Package, Relations};
use super::xml::Node;
use std::collections::{HashMap, HashSet};

/// Vingtièmes de point.
const TWIP: f32 = 20.0;
const MAX_DEPTH: usize = 12;

struct Base<'a> {
    package: &'a Package<'a>,
    theme: Theme,
    styles: HashMap<String, Node>,
    /// Styles par défaut : paragraphe et tableau.
    normal: Option<String>,
    normal_table: Option<String>,
    run: Option<Node>,
    paragraph: Option<Node>,
    /// Niveaux par numéro de définition abstraite.
    levels: HashMap<String, Vec<Node>>,
    /// Liste vers définition abstraite, et niveaux redéfinis.
    lists: HashMap<String, (String, Vec<Node>)>,
}

impl Base<'_> {
    /// Du style le plus général au style demandé.
    fn chain<'b>(&'b self, id: Option<&'b str>) -> Vec<&'b Node> {
        let mut out = Vec::new();
        let mut next = id;
        while let Some(style) = next.and_then(|id| self.styles.get(id)) {
            out.push(style);
            next = style.val("basedOn");
            if out.len() > 30 {
                break;
            }
        }
        out.reverse();
        out
    }
}

#[derive(Default)]
struct Field {
    code: String,
    /// Le code est terminé, le résultat suit.
    result: bool,
    /// Le résultat enregistré est remplacé (numéro de page).
    replaced: bool,
}

struct Reader<'a> {
    base: &'a Base<'a>,
    relations: &'a Relations,
    counters: HashMap<String, [Option<u32>; 9]>,
    started: HashSet<String>,
    fields: Vec<Field>,
    notes: Vec<(bool, String)>,
    depth: usize,
}

/// Mise en forme apportée par le tableau qui entoure un paragraphe.
type Around<'n> = [&'n Node];

pub fn read(package: &Package) -> Option<Flow> {
    let main = package.main().unwrap_or_else(|| "word/document.xml".into());
    let root = package.xml(&main)?;
    let relations = package.relations(&main);
    let part = |kind| of_kind(&relations, kind).and_then(|p| package.xml(p));
    let mut base = Base {
        package,
        theme: Theme::read(package, of_kind(&relations, "theme")),
        styles: HashMap::new(),
        normal: None,
        normal_table: None,
        run: None,
        paragraph: None,
        levels: HashMap::new(),
        lists: HashMap::new(),
    };
    for node in part("styles").map(|n| n.children).unwrap_or_default() {
        if &*node.name == "docDefaults" {
            base.run = node.path(&["rPrDefault", "rPr"]).cloned();
            base.paragraph = node.path(&["pPrDefault", "pPr"]).cloned();
        }
        let Some(id) = node.attr("styleId").map(String::from) else {
            continue;
        };
        if matches!(node.attr("default"), Some("1" | "true")) {
            match node.attr("type") {
                Some("paragraph") => base.normal = Some(id.clone()),
                Some("table") => base.normal_table = Some(id.clone()),
                _ => {}
            }
        }
        base.styles.insert(id, node);
    }
    numbering(&mut base, part("numbering"));

    let mut reader = Reader {
        base: &base,
        relations: &relations,
        counters: HashMap::new(),
        started: HashSet::new(),
        fields: Vec::new(),
        notes: Vec::new(),
        depth: 0,
    };
    let body = root.child("body")?;
    let mut flow = Flow::default();
    let mut section = Vec::new();
    let mut parts = HeaderParts::default();
    for node in flatten(body) {
        reader.block(node, &[], &mut section);
        let last = &*node.name == "sectPr";
        let end = if last {
            Some(node)
        } else {
            node.path(&["pPr", "sectPr"])
        };
        if let Some(properties) = end {
            let blocks = std::mem::take(&mut section);
            flow.sections
                .push(reader.section(properties, blocks, &mut parts));
        }
    }
    if !section.is_empty() || flow.sections.is_empty() {
        flow.sections.push(Section {
            blocks: section,
            ..Default::default()
        });
    }
    // Le type d'une section dit comment ELLE commence.
    let notes = std::mem::take(&mut reader.notes);
    for (kind, name) in [(false, "footnotes"), (true, "endnotes")] {
        let Some(path) = of_kind(&relations, name) else {
            continue;
        };
        let Some(root) = package.xml(path) else {
            continue;
        };
        let own = package.relations(path);
        let mut inner = Reader {
            relations: &own,
            counters: HashMap::new(),
            started: HashSet::new(),
            fields: Vec::new(),
            notes: Vec::new(),
            depth: 0,
            base: &base,
        };
        let mut blocks = Vec::new();
        let used = notes.iter().filter(|(k, _)| *k == kind);
        for (i, (_, id)) in used.enumerate() {
            let Some(note) = root.children.iter().find(|n| n.attr("w:id") == Some(id)) else {
                continue;
            };
            let from = blocks.len();
            for node in flatten(note) {
                inner.block(node, &[], &mut blocks);
            }
            if let Some(Block::Para(p)) = blocks.get_mut(from) {
                let style = Style {
                    raise: 1,
                    ..p.mark.clone()
                };
                p.runs.insert(0, run(&note_mark(i, kind), style));
            }
        }
        if let (Some(Block::Para(first)), Some(last)) =
            (blocks.first_mut(), flow.sections.last_mut())
        {
            first.borders[1] = Some(Stroke {
                width: 0.5,
                color: 0x808080,
            });
            first.before += 12.0;
            last.blocks.append(&mut blocks);
        }
    }
    Some(flow)
}

fn note_mark(index: usize, end: bool) -> String {
    drawing::numeral(index as u32 + 1, if end { "lowerRoman" } else { "decimal" })
}

fn run(text: &str, style: Style) -> Run {
    Run {
        text: text.into(),
        style,
        object: None,
    }
}

fn numbering(base: &mut Base, root: Option<Node>) {
    let Some(root) = root else { return };
    let mut links = Vec::new();
    for n in &root.children {
        match (&*n.name, n.attr("abstractNumId"), n.attr("numId")) {
            ("abstractNum", Some(id), _) => {
                if let Some(link) = n.val("numStyleLink") {
                    links.push((id.to_string(), link.to_string()));
                }
                let levels = n.all("lvl").cloned().collect();
                base.levels.insert(id.into(), levels);
            }
            ("num", _, Some(id)) => {
                let Some(target) = n.val("abstractNumId") else {
                    continue;
                };
                let own = n.all("lvlOverride").cloned().collect();
                base.lists.insert(id.into(), (target.into(), own));
            }
            _ => {}
        }
    }
    for (id, link) in links {
        let list = base.styles.get(&link);
        let list = list.and_then(|s| s.path(&["pPr", "numPr"])?.val("numId"));
        let target = list.and_then(|l| base.lists.get(l)).map(|l| l.0.clone());
        if let Some(levels) = target.and_then(|t| base.levels.get(&t)).cloned() {
            base.levels.insert(id, levels);
        }
    }
}

/// Enfants, en traversant les enveloppes sans effet sur la mise en page.
fn flatten(node: &Node) -> Vec<&Node> {
    let mut out = Vec::new();
    for c in &node.children {
        match &*c.name {
            "sdt" => out.extend(c.child("sdtContent").map(flatten).unwrap_or_default()),
            "ins" | "moveTo" | "customXml" | "smartTag" | "hyperlink" | "dir" | "bdo" => {
                out.extend(flatten(c));
            }
            _ => out.push(c),
        }
    }
    out
}

#[derive(Default)]
struct HeaderParts {
    /// En-têtes puis pieds : « default » et « first ». Une section en hérite.
    ids: HashMap<(bool, bool), String>,
}

impl<'a> Reader<'a> {
    fn section(&self, node: &Node, blocks: Vec<Block>, parts: &mut HeaderParts) -> Section {
        let mut s = Section {
            blocks,
            continuous: node.val("type") == Some("continuous"),
            ..Default::default()
        };
        let twips = |n: Option<&Node>, name| Some(n?.number(name)? / TWIP);
        let size = node.child("pgSz");
        if let (Some(w), Some(h)) = (twips(size, "w"), twips(size, "h")) {
            if (36.0..=4000.0).contains(&w) && (36.0..=4000.0).contains(&h) {
                s.size = (w, h);
            }
        }
        let margins = node.child("pgMar");
        for (i, name) in ["left", "top", "right", "bottom"].iter().enumerate() {
            s.margins[i] = twips(margins, name).map_or(s.margins[i], f32::abs);
        }
        s.margins[0] += twips(margins, "gutter").unwrap_or(0.0);
        if s.margins[0] + s.margins[2] > s.size.0 - 20.0 {
            (s.margins[0], s.margins[2]) = (18.0, 18.0);
        }
        if s.margins[1] + s.margins[3] > s.size.1 - 20.0 {
            (s.margins[1], s.margins[3]) = (18.0, 18.0);
        }
        s.header_gap = twips(margins, "header").unwrap_or(s.header_gap);
        s.footer_gap = twips(margins, "footer").unwrap_or(s.footer_gap);
        if let Some(columns) = node.child("cols") {
            s.columns = columns.number("num").unwrap_or(1.0).clamp(1.0, 8.0) as usize;
            s.gap = twips(Some(columns), "space").unwrap_or(s.gap);
        }
        for (name, foot) in [("headerReference", false), ("footerReference", true)] {
            for r in node.all(name) {
                let first = match r.attr("type") {
                    Some("first") => true,
                    Some("even") => continue,
                    _ => false,
                };
                if let Some(id) = r.attr("r:id") {
                    parts.ids.insert((foot, first), id.into());
                }
            }
        }
        let load = |foot, first| {
            let id = parts.ids.get(&(foot, first))?;
            Some(self.header(&self.relations.get(id)?.target))
        };
        s.header = load(false, false).unwrap_or_default();
        s.footer = load(true, false).unwrap_or_default();
        if node.flag("titlePg") == Some(true) {
            s.first = Some((
                load(false, true).unwrap_or_default(),
                load(true, true).unwrap_or_default(),
            ));
        }
        s
    }

    fn header(&self, part: &str) -> Vec<Block> {
        let Some(root) = self.base.package.xml(part) else {
            return Vec::new();
        };
        let relations = self.base.package.relations(part);
        let mut reader = Reader {
            base: self.base,
            relations: &relations,
            counters: HashMap::new(),
            started: HashSet::new(),
            fields: Vec::new(),
            notes: Vec::new(),
            depth: 0,
        };
        let mut out = Vec::new();
        for node in flatten(&root) {
            reader.block(node, &[], &mut out);
        }
        out
    }

    fn block(&mut self, node: &Node, around: &Around, out: &mut Vec<Block>) {
        match &*node.name {
            "p" => self.paragraph(node, around, out),
            "tbl" if self.depth < MAX_DEPTH => {
                self.depth += 1;
                out.push(Block::Table(self.table(node)));
                self.depth -= 1;
            }
            _ => {}
        }
    }

    fn blocks(&mut self, node: &Node, around: &Around) -> Vec<Block> {
        let mut out = Vec::new();
        if self.depth < MAX_DEPTH {
            self.depth += 1;
            for n in flatten(node) {
                self.block(n, around, &mut out);
            }
            self.depth -= 1;
        }
        out
    }

    /// Style de caractères d'un paragraphe, avant les réglages de chaque suite.
    fn text_style(&self, around: &Around, chain: &[&Node]) -> Style {
        let mut style = Style {
            font: "Times New Roman".into(),
            size: 10.0,
            ..Default::default()
        };
        let own = |n: &&'_ Node| n.child("rPr").is_some();
        let nodes = around.iter().chain(chain).filter(|n| own(n));
        for r in self
            .base
            .run
            .iter()
            .chain(nodes.filter_map(|n| n.child("rPr")))
        {
            apply_run(&mut style, r, &self.base.theme);
        }
        style
    }

    fn paragraph(&mut self, node: &Node, around: &Around, out: &mut Vec<Block>) {
        let properties = node.child("pPr");
        let id = properties.and_then(|p| p.val("pStyle"));
        let id = id.or(self.base.normal.as_deref());
        let base = self.base;
        let chain = base.chain(id);
        let style = self.text_style(around, &chain);

        let mut para = Para::default();
        let mut list = (None, 0usize);
        let mut contextual = false;
        let inherited = around.iter().chain(&chain).filter_map(|n| n.child("pPr"));
        let sources: Vec<&Node> = base
            .paragraph
            .iter()
            .chain(inherited)
            .chain(properties)
            .collect();
        for p in &sources {
            if let Some(n) = p.child("numPr") {
                if let Some(id) = n.val("numId") {
                    list.0 = Some(id.to_string());
                }
                if let Some(level) = n.val("ilvl").and_then(|v| v.parse::<usize>().ok()) {
                    list.1 = level.min(8);
                }
            }
        }
        let list = list.0.filter(|id| id != "0").map(|id| (id, list.1));
        let level = list.as_ref().and_then(|(id, l)| self.level(id, *l));
        let direct = properties.map_or(0, |_| 1);
        for (i, p) in sources.iter().enumerate() {
            // Les retraits de la liste passent avant ceux du paragraphe lui-même.
            if i + direct == sources.len() {
                if let Some(p) = level.as_ref().and_then(|l| l.child("pPr")) {
                    apply_paragraph(&mut para, p);
                }
            }
            apply_paragraph(&mut para, p);
            contextual = p.flag("contextualSpacing").unwrap_or(contextual);
        }
        if direct == 0 {
            if let Some(p) = level.as_ref().and_then(|l| l.child("pPr")) {
                apply_paragraph(&mut para, p);
            }
        }
        para.mark = style.clone();
        if let Some(r) = properties.and_then(|p| p.child("rPr")) {
            apply_run(&mut para.mark, r, &base.theme);
        }
        if let (Some((id, level_index)), Some(level)) = (&list, &level) {
            self.label(&mut para, id, *level_index, level, &style);
        }
        if contextual {
            // Pas d'écart entre deux paragraphes du même style.
            let key = Some(id.unwrap_or_default().to_string());
            if let Some(Block::Para(p)) = out.last_mut() {
                if p.style_name == key {
                    p.after = 0.0;
                    para.before = 0.0;
                }
            }
            para.style_name = key;
        }

        let mut state = Inline {
            para,
            out,
            floats: Vec::new(),
        };
        self.inline(node, &style, &mut state);
        let Inline {
            mut para,
            floats,
            out,
        } = state;
        para.floats = floats;
        // Une marque de section seule ne prend pas de place.
        let hidden = para.mark.hidden && para.runs.is_empty();
        let bare = properties.is_some_and(|p| p.child("sectPr").is_some());
        if !(para.runs.is_empty() && para.floats.is_empty() && (bare || hidden)) {
            out.push(Block::Para(para));
        }
    }

    fn inline(&mut self, node: &Node, style: &Style, state: &mut Inline) {
        for n in &node.children {
            match &*n.name {
                "r" => self.run(n, style, state),
                "hyperlink" | "ins" | "moveTo" | "smartTag" | "customXml" | "dir" | "bdo" => {
                    self.inline(n, style, state);
                }
                "sdt" => {
                    if let Some(c) = n.child("sdtContent") {
                        self.inline(c, style, state);
                    }
                }
                "fldSimple" => {
                    let code = n.attr("instr").unwrap_or_default();
                    match page_field(code) {
                        Some(c) => state.para.runs.push(run(&c.to_string(), style.clone())),
                        None => self.inline(n, style, state),
                    }
                }
                "oMath" | "oMathPara" => {
                    let style = Style {
                        font: "Cambria Math".into(),
                        ..style.clone()
                    };
                    state.para.runs.push(run(&math(n), style));
                }
                _ => {}
            }
        }
    }

    fn run(&mut self, node: &Node, style: &Style, state: &mut Inline) {
        let mut style = style.clone();
        if let Some(p) = node.child("rPr") {
            for s in self.base.chain(p.val("rStyle")) {
                if let Some(p) = s.child("rPr") {
                    apply_run(&mut style, p, &self.base.theme);
                }
            }
            apply_run(&mut style, p, &self.base.theme);
        }
        for c in &node.children {
            match &*c.name {
                "fldChar" => {
                    match c.attr("fldCharType") {
                        Some("begin") => self.fields.push(Field::default()),
                        Some("separate") => {
                            let Some(f) = self.fields.last_mut() else {
                                continue;
                            };
                            f.result = true;
                            if let Some(mark) = page_field(&f.code) {
                                f.replaced = true;
                                state.para.runs.push(run(&mark.to_string(), style.clone()));
                            }
                        }
                        _ => {
                            let Some(f) = self.fields.pop() else { continue };
                            if let Some(mark) = page_field(&f.code).filter(|_| !f.result) {
                                state.para.runs.push(run(&mark.to_string(), style.clone()));
                            }
                        }
                    }
                    continue;
                }
                "instrText" => {
                    if let Some(f) = self.fields.last_mut().filter(|f| !f.result) {
                        f.code.push_str(&c.text);
                    }
                    continue;
                }
                _ => {}
            }
            if style.hidden || self.fields.iter().any(|f| !f.result || f.replaced) {
                continue;
            }
            let mut push = |text: &str| state.para.runs.push(run(text, style.clone()));
            match &*c.name {
                "t" => {
                    // Sans xml:space, Word ignore les blancs du bord.
                    match c.attr("xml:space") {
                        Some("preserve") => push(&c.text),
                        _ => push(c.text.trim_matches([' ', '\n', '\r', '\t'])),
                    }
                }
                "tab" | "ptab" => push("\t"),
                "br" if matches!(c.attr("type"), Some("page" | "column")) => {
                    let mut next = Para {
                        runs: Vec::new(),
                        floats: Vec::new(),
                        label: None,
                        page_break: true,
                        before: 0.0,
                        ..state.para.clone()
                    };
                    next.first = next.first.max(0.0);
                    let mut done = std::mem::replace(&mut state.para, next);
                    done.floats = std::mem::take(&mut state.floats);
                    // Un saut en tête de paragraphe repousse tout le paragraphe.
                    if done.runs.is_empty() && done.floats.is_empty() {
                        let split = done.page_break;
                        done.page_break = true;
                        if !split {
                            state.para = done;
                            continue;
                        }
                    }
                    done.after = 0.0;
                    state.out.push(Block::Para(done));
                }
                "br" | "cr" => push("\n"),
                "noBreakHyphen" => push("\u{2011}"),
                "softHyphen" => push("\u{AD}"),
                "sym" => {
                    let code = c.attr("char").and_then(|h| u32::from_str_radix(h, 16).ok());
                    let text = code.and_then(char::from_u32).unwrap_or('•').to_string();
                    push(&drawing::symbols(c.attr("font").unwrap_or_default(), &text));
                }
                "footnoteReference" | "endnoteReference" => {
                    let end = &*c.name == "endnoteReference";
                    let index = self.notes.iter().filter(|(e, _)| *e == end).count();
                    push(&note_mark(index, end));
                    if let Some(last) = state.para.runs.last_mut() {
                        last.style.raise = 1;
                    }
                    self.notes
                        .push((end, c.attr("w:id").unwrap_or_default().into()));
                }
                "drawing" => {
                    for d in &c.children {
                        self.drawing(d, &style, state);
                    }
                }
                "pict" | "object" => self.vml(c, &style, state),
                _ => {}
            }
        }
    }

    fn scope(&self) -> Scope<'a> {
        Scope {
            package: self.base.package,
            relations: self.relations,
            theme: &self.base.theme,
        }
    }

    fn drawing(&mut self, node: &Node, style: &Style, state: &mut Inline) {
        let Some(data) = node.path(&["graphic", "graphicData"]) else {
            return;
        };
        let size = |n| {
            node.child("extent")
                .and_then(|e| e.number(n))
                .unwrap_or(0.0)
                / EMU
        };
        let mut shape = Shape {
            w: size("cx"),
            h: size("cy"),
            ..Default::default()
        };
        let mut found = Vec::new();
        let scope = self.scope();
        let simple = data
            .children
            .first()
            .is_some_and(|n| &*n.name == "pic" || &*n.name == "wsp");
        if data.child("chart").is_some() || data.child("relIds").is_some() {
            drawing::graphic(data, &scope, shape.clone(), &mut *self, &mut found);
        } else {
            drawing::collect(data, &scope, Frame::PLAIN, &mut *self, &mut found);
        }
        match (simple, found.len()) {
            (_, 0) => return,
            (true, 1) => {
                let one = found.remove(0);
                let turned = one.turn != 0.0;
                let (w, h) = if turned {
                    (one.w, one.h)
                } else {
                    (shape.w, shape.h)
                };
                shape = Shape {
                    x: 0.0,
                    y: 0.0,
                    w,
                    h,
                    ..one
                };
            }
            // Le groupe garde son repère ; son origine devient celle du cadre.
            _ => {
                let group = data.children.first();
                let xfrm = group.and_then(|g| g.path(&["grpSpPr", "xfrm", "off"]));
                let start = |n| xfrm.and_then(|x| x.number(n)).unwrap_or(0.0) / EMU;
                let (x, y) = (start("x"), start("y"));
                for s in &mut found {
                    s.x -= x;
                    s.y -= y;
                }
                shape.children = found;
            }
        }
        if &*node.name == "inline" {
            state.para.runs.push(Run {
                text: OBJECT.into(),
                style: style.clone(),
                object: Some(Box::new(shape)),
            });
            return;
        }
        let place = |name: &str| {
            let Some(p) = node.child(name) else {
                return Place::At(Origin::Anchor, 0.0);
            };
            let origin = match p.attr("relativeFrom") {
                Some("page") => Origin::Page,
                Some("leftMargin" | "topMargin") => Origin::Page,
                Some("margin") => Origin::Margin,
                _ => Origin::Anchor,
            };
            if let Some(offset) = p.child("posOffset") {
                let offset = offset.text.trim().parse().unwrap_or(0.0) / EMU;
                return Place::At(origin, offset);
            }
            let align = p.child("align").map(|a| a.text.trim().to_string());
            let share = match align.as_deref() {
                Some("center") => 0.5,
                Some("right" | "bottom" | "outside") => 1.0,
                _ => 0.0,
            };
            Place::Along(origin, share)
        };
        let behind = matches!(node.attr("behindDoc"), Some("1" | "true"));
        let wrap = node.children.iter().find_map(|c| match &*c.name {
            "wrapSquare" | "wrapTight" | "wrapThrough" => Some(Wrap::Around),
            "wrapTopAndBottom" => Some(Wrap::Below),
            _ => None,
        });
        state.floats.push(Float {
            x: place("positionH"),
            y: place("positionV"),
            wrap: wrap.unwrap_or(if behind { Wrap::Behind } else { Wrap::None }),
            shape,
        });
    }

    /// Dessins d'avant 2010 et aperçus d'objets incorporés.
    fn vml(&mut self, node: &Node, style: &Style, state: &mut Inline) {
        for n in &node.children {
            if !matches!(
                &*n.name,
                "shape" | "rect" | "roundrect" | "oval" | "line" | "group"
            ) {
                continue;
            }
            let css: HashMap<&str, &str> = n
                .attr("style")
                .unwrap_or_default()
                .split(';')
                .filter_map(|p| p.split_once(':'))
                .map(|(k, v)| (k.trim(), v.trim()))
                .collect();
            let length = |name| css.get(name).map_or(0.0, |v| css_length(v));
            let mut shape = Shape {
                w: length("width"),
                h: length("height"),
                turn: css
                    .get("rotation")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0.0),
                ..Default::default()
            };
            if &*n.name == "oval" {
                shape.geometry = Geometry::Ellipse;
            }
            let color = |name| {
                let value: &str = n.attr(name)?;
                let word = value.split_whitespace().next()?;
                drawing::hex(word).or_else(|| Some(drawing::named(word)))
            };
            let on = |name| !matches!(n.attr(name), Some("f" | "false"));
            let image = n.find("imagedata").and_then(|i| {
                let data = self
                    .base
                    .package
                    .shared(self.scope().target(i.attr("r:id"))?)?;
                Some(Picture {
                    data,
                    crop: [0.0; 4],
                })
            });
            let text = n.find("textpath").and_then(|t| t.attr("string"));
            if let Some(image) = image {
                shape.fill = Fill::Picture(image);
            } else if let Some(text) = text {
                // Filigrane.
                let size = (shape.w * 1.6 / text.chars().count().max(1) as f32).min(shape.h);
                let style = Style {
                    size: size.max(6.0),
                    color: color("fillcolor").unwrap_or(0xC0C0C0),
                    ..Default::default()
                };
                let mut para = Para::plain(text, style);
                para.align = Align::Center;
                shape.body = Some(Body {
                    blocks: vec![Block::Para(para)],
                    anchor: Anchor::Middle,
                    wrap: false,
                    ..Default::default()
                });
            } else if &*n.name != "group" {
                if on("filled") {
                    shape.fill = Fill::Solid(color("fillcolor").unwrap_or(0xFFFFFF), 1.0);
                }
                if on("stroked") {
                    shape.line = Some(Stroke {
                        width: n.number("strokeweight").unwrap_or(0.75),
                        color: color("strokecolor").unwrap_or(0),
                    });
                }
            }
            if let Some(content) = n.find("txbxContent") {
                let blocks = self.blocks(content, &[]);
                shape.body = Some(Body {
                    blocks,
                    ..Default::default()
                });
            }
            if shape.w < 1.0 || (shape.h < 1.0 && &*n.name != "line") {
                continue;
            }
            if css.get("position") != Some(&"absolute") {
                state.para.runs.push(Run {
                    text: OBJECT.into(),
                    style: style.clone(),
                    object: Some(Box::new(shape)),
                });
                continue;
            }
            let place = |axis: &str, offset| {
                let origin = match css.get(format!("mso-position-{axis}-relative").as_str()) {
                    Some(&"page") => Origin::Page,
                    Some(&"margin") => Origin::Margin,
                    _ => Origin::Anchor,
                };
                match css.get(format!("mso-position-{axis}").as_str()) {
                    Some(&"center") => Place::Along(origin, 0.5),
                    Some(&("right" | "bottom")) => Place::Along(origin, 1.0),
                    Some(&("left" | "top")) => Place::Along(origin, 0.0),
                    _ => Place::At(origin, length(offset)),
                }
            };
            let behind = css.get("z-index").is_some_and(|z| z.starts_with('-'));
            let wrap = match n.child("wrap").and_then(|w| w.attr("type")) {
                Some("square" | "tight" | "through") => Wrap::Around,
                Some("topAndBottom") => Wrap::Below,
                _ if behind => Wrap::Behind,
                _ => Wrap::None,
            };
            state.floats.push(Float {
                x: place("horizontal", "margin-left"),
                y: place("vertical", "margin-top"),
                wrap,
                shape,
            });
        }
    }

    fn level(&self, list: &str, level: usize) -> Option<Node> {
        let (target, own) = self.base.lists.get(list)?;
        let at = |nodes: &[Node]| {
            let same = |n: &&Node| n.number("ilvl").unwrap_or(0.0) as usize == level;
            nodes.iter().find(same).cloned()
        };
        let changed = at(own).and_then(|n| n.child("lvl").cloned());
        changed.or_else(|| at(self.base.levels.get(target)?))
    }

    fn label(&mut self, para: &mut Para, list: &str, level: usize, node: &Node, style: &Style) {
        let Some((target, own)) = self.base.lists.get(list) else {
            return;
        };
        let start = |s: &Self, l: usize| {
            let node = s.level(list, l);
            let start = node.and_then(|n| n.val("start")?.parse::<u32>().ok());
            start.unwrap_or(1)
        };
        // Une liste qui impose son départ recommence à sa première apparition.
        let restarts: Vec<(usize, u32)> = own
            .iter()
            .filter_map(|o| {
                let value = o.val("startOverride")?.parse().ok()?;
                Some((o.number("ilvl")? as usize, value))
            })
            .collect();
        let mut counters = self.counters.get(target).copied().unwrap_or_default();
        if self.started.insert(list.into()) {
            for (l, value) in restarts {
                if let Some(c) = counters.get_mut(l) {
                    *c = value.checked_sub(1);
                    if value == 0 {
                        *c = None;
                    }
                }
            }
        }
        counters[level] = Some(match counters[level] {
            Some(v) => v.saturating_add(1),
            None => start(self, level),
        });
        for c in &mut counters[level + 1..] {
            *c = None;
        }
        for (l, counter) in counters.iter_mut().enumerate().take(level) {
            if counter.is_none() {
                *counter = Some(start(self, l));
            }
        }
        self.counters.insert(target.clone(), counters);

        let mut own_style = style.clone();
        own_style.underline = false;
        if let Some(r) = node.child("rPr") {
            apply_run(&mut own_style, r, &self.base.theme);
        }
        let pattern = node.val("lvlText").unwrap_or_default();
        let format = node.val("numFmt").unwrap_or("decimal");
        let mut text = String::new();
        if format == "bullet" {
            text = drawing::symbols(&own_style.font, pattern);
            if drawing::is_symbolic(&own_style.font) {
                own_style.font = style.font.clone();
            }
        } else if format != "none" {
            let legal = node.flag("isLgl") == Some(true);
            let mut chars = pattern.chars().peekable();
            while let Some(c) = chars.next() {
                let digit = chars
                    .peek()
                    .and_then(|d| d.to_digit(10))
                    .filter(|_| c == '%');
                let Some(d) = digit.filter(|d| (1..=9).contains(d)) else {
                    text.push(c);
                    continue;
                };
                chars.next();
                let l = d as usize - 1;
                let other = self.level(list, l);
                let format = other
                    .as_ref()
                    .and_then(|n| n.val("numFmt"))
                    .unwrap_or("decimal");
                let format = if legal && l < level {
                    "decimal"
                } else {
                    format
                };
                text.push_str(&drawing::numeral(counters[l].unwrap_or(1), format));
            }
        }
        let after = match node.val("suff") {
            Some("space") => " ",
            Some("nothing") => "",
            _ => "\t",
        };
        if text.is_empty() {
            return;
        }
        if after == "\t" {
            para.label = Some(run(&text, own_style));
        } else {
            para.runs.push(run(&format!("{text}{after}"), own_style));
        }
    }

    fn table(&mut self, node: &Node) -> Table {
        let base = self.base;
        let properties = node.child("tblPr");
        let id = properties.and_then(|p| p.val("tblStyle"));
        let chain = base.chain(id.or(base.normal_table.as_deref()));
        let look = Look::read(properties.and_then(|p| p.child("tblLook")));
        let settings: Vec<&Node> = chain
            .iter()
            .filter_map(|s| s.child("tblPr"))
            .chain(properties)
            .collect();
        let mut table = Table::default();
        let mut borders = [None; 6];
        let mut padding = [5.4, 0.0, 5.4, 0.0];
        for p in &settings {
            if let Some(b) = p.child("tblBorders") {
                read_borders(b, &mut borders);
            }
            if let Some(m) = p.child("tblCellMar") {
                read_padding(m, &mut padding);
            }
            if let Some(v) = p.child("tblInd").and_then(|i| i.number("w")) {
                table.indent = v / TWIP;
            }
            table.align = match p.val("jc") {
                Some("center") => Align::Center,
                Some("right" | "end") => Align::Right,
                Some(_) => Align::Left,
                None => table.align,
            };
        }
        // Le texte d'un tableau s'aligne sur la marge : la bordure déborde.
        table.indent -= padding[0];
        let floating = properties.and_then(|p| p.child("tblpPr"));
        if let Some("center") = floating.and_then(|p| p.attr("tblpXSpec")) {
            table.align = Align::Center;
        }
        for c in node.child("tblGrid").iter().flat_map(|g| g.all("gridCol")) {
            table.columns.push(c.number("w").unwrap_or(0.0) / TWIP);
        }
        table.columns.truncate(200);
        let rows: Vec<&Node> = flatten(node)
            .into_iter()
            .filter(|n| &*n.name == "tr")
            .collect();
        let count = rows.len();
        for (r, row) in rows.into_iter().enumerate() {
            let p = row.child("trPr");
            let height = p.and_then(|p| p.child("trHeight"));
            let mut out = Row {
                height: height.and_then(|h| h.number("val")).unwrap_or(0.0) / TWIP,
                exact: height.and_then(|h| h.attr("hRule")) == Some("exact"),
                skip: p
                    .and_then(|p| p.val("gridBefore")?.parse().ok())
                    .unwrap_or(0usize)
                    .min(200),
                cells: Vec::new(),
            };
            let cells = flatten(row).into_iter().filter(|n| &*n.name == "tc");
            let cells: Vec<&Node> = cells.collect();
            let last = cells.len().saturating_sub(1);
            let mut column = out.skip;
            for (i, c) in cells.iter().enumerate() {
                let own = c.child("tcPr");
                let span = own.and_then(|p| p.val("gridSpan")?.parse().ok());
                let span = span.unwrap_or(1usize).clamp(1, 200);
                let mut parts: Vec<&Node> = Vec::new();
                for style in &chain {
                    parts.push(style);
                    let named = look.parts(r, count, i, last);
                    for name in named {
                        let found = style
                            .all("tblStylePr")
                            .find(|n| n.attr("type") == Some(name));
                        parts.extend(found);
                    }
                }
                let mut cell = Cell {
                    span,
                    padding,
                    ..Default::default()
                };
                let mut edges = [None; 6];
                for p in parts.iter().filter_map(|s| s.child("tcPr")).chain(own) {
                    self.cell(&mut cell, &mut edges, p);
                }
                let outer = [i == 0, r == 0, i == last, r + 1 == count];
                for side in 0..4 {
                    let inner = borders[if side % 2 == 0 { 5 } else { 4 }];
                    let general = if outer[side] { borders[side] } else { inner };
                    // Un bord propre à la cellule prime, même absent.
                    cell.borders[side] = edges[side].unwrap_or(general.flatten());
                }
                cell.merged = own
                    .and_then(|p| p.child("vMerge"))
                    .is_some_and(|m| m.attr("val").unwrap_or("continue") == "continue");
                if !cell.merged {
                    cell.blocks = self.blocks(c, &parts);
                }
                // La grille manque ou ment dans les fichiers produits hors de Word.
                let width = own.and_then(|p| p.child("tcW"));
                let fixed = width.filter(|w| w.attr("type") != Some("pct"));
                let width = fixed.and_then(|w| w.number("w")).unwrap_or(0.0) / TWIP;
                while table.columns.len() < (column + span).min(200) {
                    table.columns.push(0.0);
                }
                if let Some(columns) = table.columns.get_mut(column..column + span) {
                    let known: f32 = columns.iter().sum();
                    if known <= 1.0 && width > 0.0 {
                        columns.fill(width / span as f32);
                    }
                }
                column += span;
                out.cells.push(cell);
            }
            table.rows.push(out);
        }
        spans(&mut table);
        table
    }

    fn cell(&self, cell: &mut Cell, edges: &mut [Option<Option<Stroke>>; 6], p: &Node) {
        if let Some(b) = p.child("tcBorders") {
            read_borders(b, edges);
        }
        if let Some(m) = p.child("tcMar") {
            read_padding(m, &mut cell.padding);
        }
        if let Some(s) = p.child("shd") {
            cell.fill = shade(s, &self.base.theme);
        }
        match p.val("vAlign") {
            Some("center") => cell.anchor = Anchor::Middle,
            Some("bottom") => cell.anchor = Anchor::Bottom,
            Some(_) => cell.anchor = Anchor::Top,
            None => {}
        }
    }
}

impl Host for Reader<'_> {
    fn start(&mut self, _: &Node) -> Option<Shape> {
        Some(Shape::default())
    }
    fn body(&mut self, node: &Node, _: &Shape) -> Option<Body> {
        let content = node.path(&["txbx", "txbxContent"])?;
        let mut body = Body {
            blocks: self.blocks(content, &[]),
            ..Default::default()
        };
        drawing::body_properties(&mut body, &[node.child("bodyPr")]);
        Some(body)
    }
}

struct Inline<'o> {
    para: Para,
    out: &'o mut Vec<Block>,
    floats: Vec<Float>,
}

/// Bandes et bords mis en valeur par un style de tableau.
struct Look {
    first_row: bool,
    last_row: bool,
    first_column: bool,
    last_column: bool,
    rows: bool,
    columns: bool,
}

impl Look {
    fn read(node: Option<&Node>) -> Self {
        let mask = node.and_then(|n| u32::from_str_radix(n.attr("val")?, 16).ok());
        let mask = mask.unwrap_or(0x04A0);
        let flag = |name, bit| match node.and_then(|n| n.attr(name)) {
            Some(v) => matches!(v, "1" | "true"),
            None => mask & bit != 0,
        };
        Self {
            first_row: flag("firstRow", 0x20),
            last_row: flag("lastRow", 0x40),
            first_column: flag("firstColumn", 0x80),
            last_column: flag("lastColumn", 0x100),
            rows: !flag("noHBand", 0x200),
            columns: !flag("noVBand", 0x400),
        }
    }

    fn parts(&self, row: usize, rows: usize, column: usize, last: usize) -> Vec<&'static str> {
        let mut out = Vec::new();
        let first_row = self.first_row && row == 0;
        let last_row = self.last_row && row + 1 == rows;
        let first_column = self.first_column && column == 0;
        let last_column = self.last_column && column == last;
        if self.columns && !first_column && !last_column {
            let odd = (column - usize::from(self.first_column)) % 2 == 0;
            out.push(if odd { "band1Vert" } else { "band2Vert" });
        }
        if self.rows && !first_row && !last_row {
            let odd = (row - usize::from(self.first_row)) % 2 == 0;
            out.push(if odd { "band1Horz" } else { "band2Horz" });
        }
        for (on, name) in [
            (first_column, "firstCol"),
            (last_column, "lastCol"),
            (first_row, "firstRow"),
            (last_row, "lastRow"),
        ] {
            if on {
                out.push(name);
            }
        }
        out
    }
}

/// Hauteur des cellules fusionnées verticalement.
pub fn spans(table: &mut Table) {
    let starts: Vec<Vec<(usize, bool)>> = table
        .rows
        .iter()
        .map(|r| {
            let mut at = r.skip;
            r.cells
                .iter()
                .map(|c| {
                    at += c.span;
                    (at - c.span, c.merged)
                })
                .collect()
        })
        .collect();
    let mut open: HashMap<usize, (usize, usize)> = HashMap::new();
    for (r, row) in starts.iter().enumerate() {
        for (c, (at, merged)) in row.iter().enumerate() {
            match (merged, open.get(at)) {
                (true, Some((top, cell))) => {
                    let bottom = table.rows[r].cells[c].borders[3];
                    let cell = &mut table.rows[*top].cells[*cell];
                    cell.rows = r - top + 1;
                    cell.borders[3] = bottom;
                }
                _ => {
                    open.insert(*at, (r, c));
                }
            }
        }
    }
}

fn page_field(code: &str) -> Option<char> {
    match code
        .split_whitespace()
        .next()?
        .to_ascii_uppercase()
        .as_str()
    {
        "PAGE" => Some(PAGE),
        "NUMPAGES" | "SECTIONPAGES" => Some(PAGES),
        _ => None,
    }
}

/// Équation sur une ligne : « (a+b)/2 », « √(x) », « x^2 ».
fn math(node: &Node) -> String {
    let part = |name: &str| node.child(name).map(math).unwrap_or_default();
    let group = |text: String| match text.chars().count() {
        0 | 1 => text,
        _ => format!("({text})"),
    };
    match &*node.name {
        "t" => node.text.clone(),
        "f" => format!("{}/{}", group(part("num")), group(part("den"))),
        "rad" => format!("{}√{}", part("deg"), group(part("e"))),
        "sSup" => format!("{}^{}", part("e"), group(part("sup"))),
        "sSub" => format!("{}_{}", part("e"), group(part("sub"))),
        "d" => {
            let edge = |name, default: &str| {
                let own = node.child("dPr").and_then(|p| p.val(name));
                own.unwrap_or(default).to_string()
            };
            let inside: Vec<_> = node.all("e").map(math).collect();
            format!(
                "{}{}{}",
                edge("begChr", "("),
                inside.join(", "),
                edge("endChr", ")")
            )
        }
        "nary" => {
            let sign = node
                .child("naryPr")
                .and_then(|p| p.val("chr"))
                .unwrap_or("∫");
            let (low, high) = (part("sub"), part("sup"));
            let mut out = sign.to_string();
            if !low.is_empty() {
                out.push_str(&format!("_{}", group(low)));
            }
            if !high.is_empty() {
                out.push_str(&format!("^{}", group(high)));
            }
            format!("{out} {}", part("e"))
        }
        _ => node.children.iter().map(math).collect(),
    }
}

fn css_length(text: &str) -> f32 {
    let cut = text
        .find(|c: char| c.is_ascii_alphabetic())
        .unwrap_or(text.len());
    let value: f32 = text[..cut].parse().unwrap_or(0.0);
    value
        * match &text[cut..] {
            "in" => 72.0,
            "cm" => 28.35,
            "mm" => 2.835,
            "px" => 0.75,
            _ => 1.0,
        }
}

fn tone(node: &Node, name: &str, theme: &Theme) -> Option<Rgb> {
    let themed = |key: &str, tint: &str, dark: &str| {
        let name = match node.attr(key)? {
            "dark1" | "text1" => "dk1",
            "light1" | "background1" => "lt1",
            "dark2" | "text2" => "dk2",
            "light2" | "background2" => "lt2",
            "hyperlink" => "hlink",
            "followedHyperlink" => "folHlink",
            n => n,
        };
        let part = |n| {
            let value: &str = node.attr(n)?;
            Some(f32::from(u8::from_str_radix(value, 16).ok()?) / 255.0)
        };
        let mut color = theme.color(name)?;
        if let Some(t) = part(tint) {
            color = drawing::tinted(color, 1.0 - t);
        }
        if let Some(s) = part(dark) {
            color = drawing::tinted(color, s - 1.0);
        }
        Some(color)
    };
    // La couleur calculée par Word accompagne le thème : elle évite un écart d'arrondi.
    node.attr(name)
        .and_then(drawing::hex)
        .or_else(|| match name {
            "fill" => themed("themeFill", "themeFillTint", "themeFillShade"),
            _ => themed("themeColor", "themeTint", "themeShade"),
        })
}

fn shade(node: &Node, theme: &Theme) -> Option<Rgb> {
    let fill = tone(node, "fill", theme);
    let Some(text) = node.attr("val").and_then(|v| v.strip_prefix("pct")) else {
        return match node.attr("val") {
            Some("solid") => tone(node, "color", theme).or(Some(0)),
            _ => fill,
        };
    };
    let share = text.parse::<f32>().unwrap_or(0.0) / 100.0;
    let (under, over) = (
        fill.unwrap_or(0xFFFFFF),
        tone(node, "color", theme).unwrap_or(0),
    );
    let mix = |shift: u32| {
        let part = |c: Rgb| (c >> shift & 0xFF) as f32;
        ((part(under) * (1.0 - share) + part(over) * share) as Rgb) << shift
    };
    Some(mix(16) | mix(8) | mix(0))
}

fn read_border(node: &Node) -> Option<Stroke> {
    let kind = node.attr("val").unwrap_or("nil");
    if matches!(kind, "nil" | "none") {
        return None;
    }
    let width = node.number("sz").unwrap_or(4.0) / 8.0;
    Some(Stroke {
        width: width.clamp(0.25, 12.0),
        color: node.attr("color").and_then(drawing::hex).unwrap_or(0),
    })
}

/// Gauche, haut, droite, bas, intérieur horizontal, intérieur vertical.
fn read_borders(node: &Node, out: &mut [Option<Option<Stroke>>; 6]) {
    for b in &node.children {
        let side = match &*b.name {
            "left" | "start" => 0,
            "top" => 1,
            "right" | "end" => 2,
            "bottom" => 3,
            "insideH" => 4,
            "insideV" => 5,
            _ => continue,
        };
        out[side] = Some(read_border(b));
    }
}

fn read_padding(node: &Node, out: &mut [f32; 4]) {
    for m in &node.children {
        let side = match &*m.name {
            "left" | "start" => 0,
            "top" => 1,
            "right" | "end" => 2,
            "bottom" => 3,
            _ => continue,
        };
        out[side] = m.number("w").unwrap_or(0.0) / TWIP;
    }
}

fn apply_paragraph(para: &mut Para, p: &Node) {
    let twips = |n: &Node, name| n.number(name).map(|v| v / TWIP);
    if let Some(i) = p.child("ind") {
        if let Some(v) = twips(i, "left").or(twips(i, "start")) {
            para.left = v;
        }
        if let Some(v) = twips(i, "right").or(twips(i, "end")) {
            para.right = v;
        }
        if let Some(v) = twips(i, "firstLine") {
            para.first = v;
        }
        if let Some(v) = twips(i, "hanging") {
            para.first = -v;
        }
    }
    if let Some(s) = p.child("spacing") {
        let automatic = |n| matches!(s.attr(n), Some("1" | "true"));
        if let Some(v) = twips(s, "before") {
            para.before = v;
        }
        if let Some(v) = twips(s, "after") {
            para.after = v;
        }
        if automatic("beforeAutospacing") {
            para.before = 14.0;
        }
        if automatic("afterAutospacing") {
            para.after = 14.0;
        }
        if let Some(line) = s.number("line") {
            para.spacing = match s.attr("lineRule") {
                Some("exact") => Spacing::Exactly((line / TWIP).max(1.0)),
                Some("atLeast") => Spacing::AtLeast(line / TWIP),
                _ => Spacing::Times((line / 240.0).max(0.1)),
            };
        }
    }
    if let Some(v) = p.val("jc") {
        para.align = match v {
            "center" => Align::Center,
            "right" | "end" => Align::Right,
            "both" | "distribute" => Align::Justify,
            _ => Align::Left,
        };
    }
    if let Some(s) = p.child("shd") {
        para.shade = shade(s, &Theme::default());
    }
    if let Some(b) = p.child("pBdr") {
        let mut borders = [None; 6];
        read_borders(b, &mut borders);
        for side in 0..4 {
            if let Some(b) = borders[side] {
                para.borders[side] = b;
            }
        }
    }
    para.page_break = p.flag("pageBreakBefore").unwrap_or(para.page_break);
    para.keep_next = p.flag("keepNext").unwrap_or(para.keep_next);
    for t in p.child("tabs").iter().flat_map(|t| t.all("tab")) {
        let Some(at) = twips(t, "pos") else { continue };
        para.tabs.retain(|t| (t.at - at).abs() > 0.5);
        let align = match t.attr("val") {
            Some("clear" | "bar") => continue,
            Some("center") => Align::Center,
            Some("right" | "end" | "decimal") => Align::Right,
            _ => Align::Left,
        };
        let dots = matches!(
            t.attr("leader"),
            Some("dot" | "middleDot" | "hyphen" | "underscore")
        );
        para.tabs.push(Tab { at, align, dots });
        para.tabs.sort_by(|a, b| a.at.total_cmp(&b.at));
    }
}

fn apply_run(style: &mut Style, r: &Node, theme: &Theme) {
    if let Some(f) = r.child("rFonts") {
        let themed = f.attr("asciiTheme").or(f.attr("hAnsiTheme"));
        if let Some(t) = themed {
            let major = t.starts_with("major");
            style.font = if major { &theme.major } else { &theme.minor }.clone();
        } else if let Some(name) = f.attr("w:ascii").or(f.attr("w:hAnsi")) {
            style.font = name.into();
        }
    }
    if let Some(v) = r.val("sz").and_then(|v| v.parse::<f32>().ok()) {
        style.size = (v / 2.0).clamp(1.0, 1000.0);
    }
    style.bold = r.flag("b").unwrap_or(style.bold);
    style.italic = r.flag("i").unwrap_or(style.italic);
    style.underline = r.flag("u").unwrap_or(style.underline);
    style.strike = r
        .flag("strike")
        .or(r.flag("dstrike"))
        .unwrap_or(style.strike);
    style.caps = r.flag("caps").or(r.flag("smallCaps")).unwrap_or(style.caps);
    style.hidden = r.flag("vanish").unwrap_or(style.hidden);
    if let Some(c) = r.child("color") {
        style.color = tone(c, "val", theme).unwrap_or(0);
    }
    if let Some(h) = r.val("highlight") {
        style.back = (h != "none").then(|| drawing::named(h));
    }
    if let Some(s) = r.child("shd") {
        style.back = shade(s, theme);
    }
    match r.val("vertAlign") {
        Some("superscript") => style.raise = 1,
        Some("subscript") => style.raise = -1,
        Some(_) => style.raise = 0,
        None => {}
    }
}
