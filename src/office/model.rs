//! Ce que tous les formats Office deviennent avant le dessin. Longueurs en points.
use std::sync::Arc;

/// 0xRRGGBB.
pub type Rgb = u32;

/// Numéro et nombre de pages, remplacés à la mise en page.
pub const PAGE: char = '\u{E000}';
pub const PAGES: char = '\u{E001}';
/// Place d'un objet dans une suite de caractères.
pub const OBJECT: char = '\u{FFFC}';

pub enum Document {
    Flow(Flow),
    Deck(Deck),
    Book(Book),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub font: Arc<str>,
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub color: Rgb,
    pub back: Option<Rgb>,
    /// Exposant (1) ou indice (-1).
    pub raise: i8,
    pub caps: bool,
    pub hidden: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            font: "Calibri".into(),
            size: 11.0,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            color: 0,
            back: None,
            raise: 0,
            caps: false,
            hidden: false,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Run {
    pub text: String,
    pub style: Style,
    /// Objet dans le texte : `text` vaut alors `OBJECT`.
    pub object: Option<Box<Shape>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spacing {
    Times(f32),
    Exactly(f32),
    AtLeast(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tab {
    pub at: f32,
    pub align: Align,
    pub dots: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub width: f32,
    pub color: Rgb,
}

/// Gauche, haut, droite, bas.
pub type Borders = [Option<Stroke>; 4];

#[derive(Clone, Debug)]
pub struct Para {
    pub runs: Vec<Run>,
    pub align: Align,
    pub left: f32,
    pub right: f32,
    /// Retrait de la première ligne, relatif à `left` ; négatif pour une liste.
    pub first: f32,
    pub before: f32,
    pub after: f32,
    pub spacing: Spacing,
    pub label: Option<Run>,
    pub tabs: Vec<Tab>,
    pub shade: Option<Rgb>,
    pub borders: Borders,
    pub page_break: bool,
    pub keep_next: bool,
    /// Style d'un paragraphe vide.
    pub mark: Style,
    pub floats: Vec<Float>,
    /// Style dont les paragraphes voisins se touchent.
    pub style_name: Option<String>,
}

impl Default for Para {
    fn default() -> Self {
        Self {
            runs: Vec::new(),
            align: Align::Left,
            left: 0.0,
            right: 0.0,
            first: 0.0,
            before: 0.0,
            after: 0.0,
            spacing: Spacing::Times(1.0),
            label: None,
            tabs: Vec::new(),
            shade: None,
            borders: [None; 4],
            page_break: false,
            keep_next: false,
            mark: Style::default(),
            floats: Vec::new(),
            style_name: None,
        }
    }
}

impl Para {
    pub fn plain(text: &str, style: Style) -> Self {
        Self {
            mark: style.clone(),
            runs: vec![Run {
                text: text.into(),
                style,
                object: None,
            }],
            ..Default::default()
        }
    }
    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Page,
    Margin,
    /// Colonne ou paragraphe d'attache.
    Anchor,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    At(Origin, f32),
    /// Position relative dans le cadre : 0 au début, 0,5 au centre, 1 à la fin.
    Along(Origin, f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrap {
    None,
    Behind,
    Around,
    Below,
}

#[derive(Clone, Debug)]
pub struct Float {
    pub x: Place,
    pub y: Place,
    pub wrap: Wrap,
    pub shape: Shape,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Anchor {
    #[default]
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Debug, Default)]
pub struct Table {
    pub columns: Vec<f32>,
    pub rows: Vec<Row>,
    pub indent: f32,
    pub align: Align,
}

#[derive(Clone, Debug, Default)]
pub struct Row {
    pub cells: Vec<Cell>,
    pub height: f32,
    pub exact: bool,
    /// Première colonne occupée.
    pub skip: usize,
}

#[derive(Clone, Debug)]
pub struct Cell {
    pub span: usize,
    pub rows: usize,
    /// Couverte par une cellule du dessus.
    pub merged: bool,
    pub blocks: Vec<Block>,
    pub fill: Option<Rgb>,
    pub borders: Borders,
    pub padding: [f32; 4],
    pub anchor: Anchor,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            span: 1,
            rows: 1,
            merged: false,
            blocks: Vec::new(),
            fill: None,
            borders: [None; 4],
            padding: [5.4, 0.0, 5.4, 0.0],
            anchor: Anchor::Top,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Block {
    Para(Para),
    Table(Table),
}

#[derive(Clone, Debug)]
pub struct Section {
    pub size: (f32, f32),
    /// Gauche, haut, droite, bas.
    pub margins: [f32; 4],
    pub header_gap: f32,
    pub footer_gap: f32,
    pub columns: usize,
    pub gap: f32,
    /// Suit la précédente sur la même page.
    pub continuous: bool,
    pub blocks: Vec<Block>,
    pub header: Vec<Block>,
    pub footer: Vec<Block>,
    /// En-tête et pied propres à la première page.
    pub first: Option<(Vec<Block>, Vec<Block>)>,
}

impl Default for Section {
    fn default() -> Self {
        Self {
            size: (595.3, 841.9),
            margins: [70.9; 4],
            header_gap: 35.4,
            footer_gap: 35.4,
            columns: 1,
            gap: 35.4,
            continuous: false,
            blocks: Vec::new(),
            header: Vec::new(),
            footer: Vec::new(),
            first: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Flow {
    pub sections: Vec<Section>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Fill {
    #[default]
    None,
    Solid(Rgb, f32),
    /// Couleurs placées de 0 à 1, et angle en degrés.
    Gradient(Vec<(f32, Rgb, f32)>, f32),
    Picture(Picture),
}

#[derive(Clone, PartialEq)]
pub struct Picture {
    pub data: Arc<[u8]>,
    /// Part rognée : gauche, haut, droite, bas.
    pub crop: [f32; 4],
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({} octets)", self.data.len())
    }
}

/// Tracé dans un carré de côté 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Segment {
    Move(f32, f32),
    Line(f32, f32),
    Curve([f32; 6]),
    Close,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Geometry {
    #[default]
    Rectangle,
    /// Rayon, en part du petit côté.
    Rounded(f32),
    Ellipse,
    Path(Vec<Segment>),
}

#[derive(Clone, Debug, Default)]
pub struct Shape {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub turn: f32,
    pub flip: (bool, bool),
    pub geometry: Geometry,
    pub fill: Fill,
    pub line: Option<Stroke>,
    /// Pointe de flèche au début et à la fin.
    pub arrows: (bool, bool),
    pub body: Option<Body>,
    pub table: Option<Table>,
    pub chart: Option<Chart>,
    /// Contenu d'un groupe, placé par rapport à son coin.
    pub children: Vec<Shape>,
}

#[derive(Clone, Debug)]
pub struct Body {
    pub blocks: Vec<Block>,
    pub padding: [f32; 4],
    pub anchor: Anchor,
    pub wrap: bool,
    /// Texte à réduire jusqu'à ce qu'il tienne.
    pub fit: bool,
    /// Quarts de tour du texte.
    pub turn: u8,
}

impl Default for Body {
    fn default() -> Self {
        Self {
            blocks: Vec::new(),
            padding: [7.2, 3.6, 7.2, 3.6],
            anchor: Anchor::Top,
            wrap: true,
            fit: false,
            turn: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartKind {
    /// Barres verticales.
    Columns,
    Bars,
    Lines,
    Area,
    Scatter,
    Pie,
    Ring,
}

#[derive(Clone, Debug)]
pub struct Series {
    pub kind: ChartKind,
    pub name: String,
    pub values: Vec<Option<f64>>,
    /// Abscisses d'un nuage de points.
    pub across: Vec<Option<f64>>,
    pub color: Option<Rgb>,
    pub points: Vec<(usize, Rgb)>,
}

#[derive(Clone, Debug, Default)]
pub struct Chart {
    pub title: String,
    pub labels: Vec<String>,
    pub series: Vec<Series>,
    pub stacked: bool,
    pub percent: bool,
    pub legend: bool,
    pub palette: Vec<Rgb>,
}

#[derive(Clone, Debug, Default)]
pub struct Slide {
    pub background: Fill,
    pub shapes: Vec<Shape>,
}

#[derive(Clone, Debug, Default)]
pub struct Deck {
    pub size: (f32, f32),
    pub slides: Vec<Slide>,
}

#[derive(Clone, Debug, Default)]
pub struct Book {
    pub sheets: Vec<Sheet>,
}

#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub name: String,
    /// Largeurs, en points ; zéro si masquée.
    pub columns: Vec<f32>,
    pub rows: Vec<SheetRow>,
    pub merges: Vec<Range>,
    pub grid: bool,
    pub shapes: Vec<Shape>,
    pub truncated: bool,
    /// Couleur du texte par défaut et police.
    pub style: Style,
}

#[derive(Clone, Debug, Default)]
pub struct SheetRow {
    /// Zéro si masquée.
    pub height: f32,
    /// Hauteur à ajuster au contenu.
    pub automatic: bool,
    pub cells: Vec<SheetCell>,
}

/// Bornes comprises.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Range {
    pub top: usize,
    pub left: usize,
    pub bottom: usize,
    pub right: usize,
}

#[derive(Clone, Debug, Default)]
pub struct SheetCell {
    pub column: usize,
    pub text: String,
    pub look: Arc<Look>,
    /// Un nombre se cale à droite et ne déborde pas.
    pub number: bool,
    pub centered: bool,
    /// Couleur imposée par le format numérique.
    pub color: Option<Rgb>,
}

/// Mise en forme partagée par des cellules.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub style: Style,
    pub format: Arc<str>,
    pub fill: Option<Rgb>,
    pub borders: Borders,
    pub align: Option<Align>,
    pub anchor: Option<Anchor>,
    pub wrap: bool,
    pub indent: f32,
}
