//! Contenu affiché : ce que devient une charge utile une fois prête à dessiner.
use crate::paint::{area, Align, Area, Canvas, Color, Image, Painter, Style};
use crate::player::Player;
use rquicklook::lang::tr;
use rquicklook::layout::{columns, human_size, TextLayout, Viewport};
use rquicklook::marking::{Mark, Unit};
use rquicklook::playback::Command;
use rquicklook::preview::{Bitmap, Info, Kind, Listing, Payload, Preview, TextPayload};
use rquicklook::search::{Search, MAX_QUERY};
use windows::core::Result;

/// Marges intérieures, en unités indépendantes de l'écran.
const PADDING: f32 = 14.0;
const LIST_ROW: f32 = 30.0;

#[derive(Default)]
pub enum Content {
    #[default]
    Empty,
    Loading,
    /// Message d'erreur centré.
    Failed(String),
    Text(TextView),
    Bitmap(BitmapView),
    Video(Box<VideoView>),
    Listing(ListView),
    Info(InfoView),
}

pub struct TextView {
    payload: TextPayload,
    layout: TextLayout,
    lines: usize,
    /// Largeur en colonnes du dernier découpage.
    wrapped_at: Option<Option<usize>>,
    /// Première rangée visible, fractionnaire pour les pavés tactiles.
    scroll: f32,
    shift: f32,
    mark: Option<Mark>,
    /// Recherche ouverte.
    pub search: Option<Search>,
    /// La requête vient de la sélection : la prochaine frappe la remplace.
    pub replace_query: bool,
    /// Rangées et colonnes visibles au dernier dessin.
    page: (f32, f32),
    /// Coin haut gauche du texte au dernier dessin.
    origin: (f32, f32),
}

pub struct BitmapView {
    pub bitmap: Bitmap,
    pub viewport: Viewport,
    image: Option<Image>,
    /// Un document s'agrandit à la fenêtre, une image reste à 100 % au plus.
    enlarge: bool,
    /// Dimension déjà demandée, pour ne pas la redemander en boucle.
    requested: u32,
}

pub struct VideoView {
    pub player: Player,
    image: Option<Image>,
    /// Une image reçue n'est pas encore copiée vers Direct2D.
    fresh: bool,
    /// Dernière place annoncée au lecteur.
    room: (u32, u32),
    /// Position visée, tenue à l'écran jusqu'à la réponse du lecteur.
    pub target: Option<f64>,
}

pub struct ListView {
    listing: Listing,
    scroll: f32,
}

pub struct InfoView {
    info: Info,
    pub download: bool,
    glyph: &'static str,
}

/// Géométrie d'une barre de défilement : piste, curseur, étendue.
#[derive(Clone, Copy)]
pub struct Scrollbar {
    pub track: Area,
    pub thumb: Area,
    pub max: f32,
}

impl Content {
    pub fn new(preview: &Preview, rows: Vec<(String, String)>) -> Self {
        match &preview.payload {
            Payload::Text(t) => Self::Text(TextView {
                payload: t.clone(),
                lines: t.text.lines().count(),
                layout: TextLayout::default(),
                wrapped_at: None,
                scroll: 0.0,
                shift: 0.0,
                mark: None,
                search: None,
                replace_query: false,
                page: (0.0, 0.0),
                origin: (0.0, 0.0),
            }),
            Payload::Bitmap(b) => Self::Bitmap(BitmapView {
                bitmap: b.clone(),
                viewport: Viewport::default(),
                image: None,
                enlarge: preview.kind == Kind::Pdf,
                requested: 0,
            }),
            Payload::Listing(l) => Self::Listing(ListView {
                listing: l.clone(),
                scroll: 0.0,
            }),
            // L'appelant crée la vue avec son lecteur ; sans lui, il n'y a rien à montrer.
            Payload::Video(_) => Self::Empty,
            Payload::Info(i) => {
                let mut info = i.clone();
                info.rows.extend(rows);
                Self::Info(InfoView {
                    info,
                    download: preview.kind == Kind::Cloud,
                    glyph: glyph(preview.kind),
                })
            }
        }
    }

    /// Conserve zoom et rotation quand seul le bitmap change (page, finesse).
    pub fn inherit(&mut self, previous: &Self, same_page: bool) {
        if let (Self::Bitmap(new), Self::Bitmap(old)) = (self, previous) {
            new.viewport = old.viewport;
            new.requested = old.requested;
            if !same_page {
                new.viewport.pan = (0.0, 0.0);
            }
        }
    }

    /// Taille souhaitée en pixels physiques, hors en-tête, dans l'espace `most`.
    pub fn wanted(&self, scale: f32, cell: (f32, f32), most: (f32, f32)) -> (f32, f32) {
        match self {
            Self::Bitmap(b) => {
                let source = (b.bitmap.source.0 as f32, b.bitmap.source.1 as f32);
                b.viewport.displayed(source, most, b.enlarge)
            }
            Self::Video(v) => {
                let source = v.player.state().source;
                Viewport::default().displayed((source.0 as f32, source.1 as f32), most, false)
            }
            Self::Text(t) => {
                // Estimation après retour à la ligne, sans mettre tout le texte en page.
                let rows = t.payload.text.lines().take(60);
                let lines: usize = rows.map(|l| 1 + l.len() / 90).sum();
                (
                    112.0 * cell.0,
                    (lines as f32 + 1.0) * cell.1 + 2.0 * PADDING * scale,
                )
            }
            Self::Listing(l) => (
                640.0 * scale,
                (l.listing.entries.len() as f32 * LIST_ROW + 2.0 * PADDING).min(620.0) * scale,
            ),
            Self::Info(i) => (
                520.0 * scale,
                (230.0 + i.info.rows.len() as f32 * 26.0 + if i.download { 56.0 } else { 0.0 })
                    * scale,
            ),
            _ => (520.0 * scale, 260.0 * scale),
        }
    }

    pub fn draw(&mut self, c: &Canvas, view: Area, wrap: bool) -> Result<()> {
        match self {
            Self::Empty => Ok(()),
            Self::Loading => {
                c.text(
                    tr("Chargement…", "Loading…"),
                    view,
                    Style::Body,
                    Align::Center,
                    c.palette.muted,
                );
                Ok(())
            }
            Self::Failed(message) => {
                draw_message(c, view, "\u{E7BA}", message, 0.0);
                Ok(())
            }
            Self::Text(t) => t.draw(c, view, wrap),
            Self::Bitmap(b) => b.draw(c, view),
            Self::Video(v) => v.draw(c, view),
            Self::Listing(l) => l.draw(c, view),
            Self::Info(i) => {
                i.draw(c, view);
                Ok(())
            }
        }
        .map(|()| {
            if let Some(bar) = self.scrollbar(view, c.cell(), c.scale) {
                c.round(bar.thumb, 3.0 * c.scale, c.palette.muted);
            }
        })
    }

    /// Rangées visibles et totales, pour les contenus à défilement vertical.
    fn extent(&self, view: Area, cell: (f32, f32), scale: f32) -> Option<(f32, f32, f32)> {
        let padding = 2.0 * PADDING * scale;
        let height = view.bottom - view.top - padding;
        match self {
            Self::Text(t) => Some((t.scroll, height / cell.1, t.layout.rows.len() as f32)),
            Self::Listing(l) => Some((
                l.scroll,
                height / (LIST_ROW * scale),
                l.listing.entries.len() as f32,
            )),
            _ => None,
        }
    }

    pub fn scrollbar(&self, view: Area, cell: (f32, f32), scale: f32) -> Option<Scrollbar> {
        let (position, visible, total) = self.extent(view, cell, scale)?;
        let max = total - visible;
        if max <= 0.0 {
            return None;
        }
        let track = area(
            view.right - 12.0 * scale,
            view.top + 4.0 * scale,
            view.right,
            view.bottom - 4.0 * scale,
        );
        let length = track.bottom - track.top;
        let size = (length * visible / total).max(28.0 * scale);
        let top = track.top + (length - size) * (position / max).clamp(0.0, 1.0);
        Some(Scrollbar {
            track,
            thumb: area(
                track.left + 3.0 * scale,
                top,
                track.right - 3.0 * scale,
                top + size,
            ),
            max,
        })
    }

    /// Place le défilement ; renvoie vrai si la position a changé.
    pub fn scroll_to(&mut self, position: f32, view: Area, cell: (f32, f32), scale: f32) -> bool {
        let Some((old, visible, total)) = self.extent(view, cell, scale) else {
            return false;
        };
        let new = position.clamp(0.0, (total - visible).max(0.0));
        match self {
            Self::Text(t) => t.scroll = new,
            Self::Listing(l) => l.scroll = new,
            _ => {}
        }
        new != old
    }

    pub fn scroll_by(&mut self, rows: f32, view: Area, cell: (f32, f32), scale: f32) -> bool {
        match self.extent(view, cell, scale) {
            Some((old, ..)) => self.scroll_to(old + rows, view, cell, scale),
            None => false,
        }
    }

    /// Nombre de rangées d'une page de défilement.
    pub fn page_rows(&self, view: Area, cell: (f32, f32), scale: f32) -> f32 {
        self.extent(view, cell, scale)
            .map_or(1.0, |(_, visible, _)| (visible - 1.0).max(1.0))
    }

    /// Décale horizontalement un texte sans retour à la ligne.
    pub fn shift_by(&mut self, columns: f32) -> bool {
        let Self::Text(t) = self else { return false };
        let old = t.shift;
        t.shift = (t.shift + columns).clamp(0.0, t.layout.widest as f32);
        t.shift != old
    }
}

pub fn glyph(kind: Kind) -> &'static str {
    match kind {
        Kind::Text => "\u{E8A5}",
        Kind::Image => "\u{E8B9}",
        Kind::Pdf => "\u{EA90}",
        Kind::Archive => "\u{F012}",
        Kind::Folder => "\u{E8B7}",
        Kind::Thumbnail | Kind::Video => "\u{E714}",
        Kind::Binary => "\u{E7C3}",
        Kind::Cloud => "\u{E753}",
        Kind::TooLarge => "\u{E8B9}",
    }
}

/// Pictogramme et phrase centrés ; renvoie le bas du bloc.
fn draw_message(c: &Canvas, view: Area, icon: &str, message: &str, below: f32) -> f32 {
    let s = c.scale;
    let height = 116.0 * s + below;
    let top = view.top + ((view.bottom - view.top - height) / 2.0).max(8.0 * s);
    let line = |from: f32, to: f32| area(view.left, top + from * s, view.right, top + to * s);
    c.text(
        icon,
        line(0.0, 60.0),
        Style::LargeIcon,
        Align::Center,
        c.palette.accent,
    );
    let mut text = line(68.0, 112.0);
    text.left += PADDING * s;
    text.right -= PADDING * s;
    c.text(message, text, Style::Message, Align::Center, c.palette.text);
    top + 116.0 * s
}

impl TextView {
    /// Position dans le texte sous le point donné, ramenée au texte le plus proche.
    fn position(&self, painter: &mut Painter, x: f32, y: f32, scale: f32) -> Option<usize> {
        let (cw, ch) = painter.cell(scale).ok()?;
        let offset = (self.scroll.fract() * ch).round();
        let below = ((y - self.origin.1 + offset) / ch).floor();
        let index = (self.scroll.floor() + below).max(0.0) as usize;
        let row = self.layout.rows[index.min(self.layout.rows.len().checked_sub(1)?)];
        let text = &self.payload.text[row.start as usize..row.end as usize];
        let x = x - self.origin.0 + (self.shift * cw).round();
        Some(row.start as usize + painter.locate(text, x.max(0.0), scale).ok()?)
    }

    pub fn begin_mark(&mut self, painter: &mut Painter, at: (f32, f32), scale: f32, unit: Unit) {
        if let Some(position) = self.position(painter, at.0, at.1, scale) {
            self.mark = Some(Mark::new(&self.payload.text, position, unit));
        }
    }

    /// Prolonge la sélection ; en crée une si besoin (Maj + clic).
    pub fn extend_mark(&mut self, painter: &mut Painter, at: (f32, f32), scale: f32) {
        if let Some(position) = self.position(painter, at.0, at.1, scale) {
            let text = &self.payload.text;
            self.mark
                .get_or_insert_with(|| Mark::new(text, position, Unit::Char))
                .extend(text, position);
        }
    }

    /// Ouvre la recherche, avec la sélection comme requête si elle tient sur une ligne.
    pub fn open_search(&mut self) {
        let range = self.mark.as_ref().map(Mark::range).unwrap_or_default();
        let picked = &self.payload.text[range];
        let usable = !picked.contains('\n') && picked.chars().count() <= MAX_QUERY;
        let query = if usable { picked } else { "" }.to_string();
        self.search = Some(Search::default());
        self.search_for(query);
        self.replace_query = true;
    }

    pub fn search_for(&mut self, query: String) {
        let Some(search) = &mut self.search else {
            return;
        };
        // Repartir de l'occurrence affichée, sinon du haut de l'écran.
        let top = self.layout.rows.get(self.scroll.ceil() as usize);
        let from = match self.mark.as_ref().map(Mark::range) {
            Some(range) if !range.is_empty() => range.start,
            _ => top.map_or(0, |r| r.start as usize),
        };
        search.set(&self.payload.text, query, from);
        self.replace_query = false;
        self.show_hit();
    }

    pub fn step_search(&mut self, forward: bool) {
        if let Some(search) = &mut self.search {
            search.step(forward);
            self.show_hit();
        }
    }

    /// Sélectionne l'occurrence courante et l'amène à l'écran.
    fn show_hit(&mut self) {
        let hit = self.search.as_ref().and_then(Search::current);
        self.mark = hit.clone().map(Mark::exactly);
        let Some(hit) = hit else { return };
        let row = self
            .layout
            .rows
            .partition_point(|r| r.start as usize <= hit.start)
            .saturating_sub(1);
        let (rows, wide) = self.page;
        // Les premières rangées passent sous la barre de recherche.
        let hidden = 3.0_f32.min(self.scroll);
        let at = row as f32;
        if at < self.scroll + hidden || at + 1.0 > self.scroll + rows {
            self.scroll = (at - rows / 3.0).max(0.0);
        }
        if let Some(row) = self.layout.rows.get(row) {
            let width = |from: usize, to: usize, start: usize| {
                let text = &self.payload.text[from..to];
                text.chars().fold(start, |at, c| at + columns(c, at))
            };
            let left = width(row.start as usize, hit.start, 0);
            let right = width(hit.start, hit.end.min(row.end as usize), left);
            if (left as f32) < self.shift || right as f32 > self.shift + wide {
                self.shift = (left as f32 - wide / 3.0).max(0.0);
            }
        }
    }

    pub fn mark_all(&mut self) {
        self.mark = Some(Mark::all(&self.payload.text));
    }

    /// Texte sélectionné, ou tout l'extrait affiché.
    pub fn to_copy(&self) -> &str {
        match self.mark.as_ref().map(Mark::range) {
            Some(range) if !range.is_empty() => &self.payload.text[range],
            _ => &self.payload.text,
        }
    }

    fn draw(&mut self, c: &Canvas, view: Area, wrap: bool) -> Result<()> {
        let s = c.scale;
        let (cw, ch) = c.cell();
        let numbers = self.payload.language != Default::default();
        // Largeur de gouttière d'après le nombre de sauts de ligne, stable au défilement.
        let digits = |lines: usize| lines.max(1).ilog10() as f32 + 1.0;
        let gutter = if numbers {
            (digits(self.lines).max(2.0) + 1.5) * cw
        } else {
            0.0
        };
        let left = view.left + PADDING * s + gutter;
        let right = view.right - PADDING * s - 6.0 * s;
        let columns = wrap.then_some(((right - left) / cw).floor().max(8.0) as usize);
        if self.wrapped_at != Some(columns) {
            // Garder la même ligne de texte en haut quand la largeur change.
            let anchor = self.layout.rows.get(self.scroll as usize).map(|r| r.start);
            self.layout = TextLayout::new(&self.payload.text, self.payload.language, columns);
            self.wrapped_at = Some(columns);
            if let Some(start) = anchor.filter(|s| *s > 0) {
                let row = self.layout.rows.partition_point(|r| r.start <= start);
                self.scroll = row.saturating_sub(1) as f32;
            }
            if wrap {
                self.shift = 0.0;
            }
        }
        let top = view.top + PADDING * s;
        self.origin = (left, top);
        let marked = self.mark.as_ref().map(Mark::range).unwrap_or_default();
        let visible = (view.bottom - view.top - 2.0 * PADDING * s) / ch;
        let max = (self.layout.rows.len() as f32 - visible).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max);
        self.page = (visible, (right - left) / cw);
        let first = self.scroll as usize;
        let offset = (self.scroll.fract() * ch).round();
        let text_area = area(left, view.top, view.right - 12.0 * s, view.bottom);
        let rows = self.layout.rows.iter().enumerate().skip(first);
        for (index, row) in rows.take(visible.ceil() as usize + 2) {
            let y = top + (index - first) as f32 * ch - offset;
            if numbers && row.first {
                let cell = area(view.left, y, left - 1.2 * cw, y + ch);
                let number = (row.line + 1).to_string();
                c.text(&number, cell, Style::Mono, Align::Right, c.palette.muted);
            }
            let text = &self.payload.text[row.start as usize..row.end as usize];
            let language = self.payload.language;
            let spans = self.layout.spans(&self.payload.text, language, *row);
            let (start, end) = (row.start as usize, row.end as usize);
            let part = marked.start.clamp(start, end) - start..marked.end.clamp(start, end) - start;
            let line_ends = self.payload.text.as_bytes().get(end) == Some(&b'\n');
            let through = line_ends && marked.start <= end && marked.end > end;
            let at = (left - (self.shift * cw).round(), y);
            let found: Vec<_> = self
                .search
                .iter()
                .flat_map(|s| s.within(start, end))
                .map(|h| h.start.max(start) - start..h.end.min(end) - start)
                .collect();
            c.clip(text_area, || {
                c.code(text, &spans, at, part, through, &found)
            })?;
        }
        Ok(())
    }
}

impl BitmapView {
    fn view_size(view: Area) -> (f32, f32) {
        (
            (view.right - view.left).max(1.0),
            (view.bottom - view.top).max(1.0),
        )
    }

    pub fn displayed(&self, view: Area) -> (f32, f32) {
        let source = (self.bitmap.source.0 as f32, self.bitmap.source.1 as f32);
        self.viewport
            .displayed(source, Self::view_size(view), self.enlarge)
    }

    /// Zoom réel par rapport à la taille d'origine, en pourcentage.
    pub fn percent(&self, view: Area) -> u32 {
        let (w, h) = self.displayed(view);
        let edge = self.bitmap.source.0.max(self.bitmap.source.1) as f32;
        (w.max(h) / edge * 100.0).round() as u32
    }

    /// Dimension à redemander si l'affichage dépasse nettement les pixels disponibles.
    pub fn refinement(&mut self, view: Area) -> Option<u32> {
        const CAP: f32 = 6000.0;
        let (w, h) = self.displayed(view);
        let have = self.bitmap.width.max(self.bitmap.height);
        let most = if self.enlarge {
            u32::MAX
        } else {
            self.bitmap.source.0.max(self.bitmap.source.1)
        };
        let want = (w.max(h).min(CAP) as u32).min(most);
        if want <= have + have / 8 || want <= self.requested {
            return None;
        }
        self.requested = want;
        Some(want)
    }

    pub fn zoom(&mut self, factor: f32, anchor: (f32, f32), view: Area) {
        self.viewport.zoom_by(factor, anchor);
        self.settle(view);
    }

    pub fn pan(&mut self, delta: (f32, f32), view: Area) {
        self.viewport.pan.0 += delta.0;
        self.viewport.pan.1 += delta.1;
        self.settle(view);
    }

    fn settle(&mut self, view: Area) {
        let displayed = self.displayed(view);
        self.viewport.clamp(displayed, Self::view_size(view));
    }

    fn draw(&mut self, c: &Canvas, view: Area) -> Result<()> {
        self.settle(view);
        if !self.image.as_ref().is_some_and(|i| i.belongs_to(c)) {
            self.image = Some(c.bitmap(&self.bitmap)?);
        }
        let Some(image) = &self.image else {
            return Ok(());
        };
        let center = (
            (view.left + view.right) / 2.0 + self.viewport.pan.0,
            (view.top + view.bottom) / 2.0 + self.viewport.pan.1,
        );
        let size = self.displayed(view);
        c.clip(view, || {
            c.image(image, center, size, self.viewport.quarter_turns);
            Ok(())
        })
    }
}

impl VideoView {
    pub fn new(player: Player) -> Self {
        Self {
            player,
            image: None,
            fresh: false,
            room: (0, 0),
            target: None,
        }
    }

    /// Relève les nouvelles du lecteur.
    pub fn refresh(&mut self) {
        if self.player.refresh() {
            self.fresh = true;
        }
        // Les images d'avant le saut ne doivent pas faire reculer le curseur.
        let now = self.player.state().position;
        self.target = self.target.filter(|to| (to - now).abs() > 0.5);
    }

    pub fn position(&self) -> f64 {
        self.target.unwrap_or(self.player.state().position)
    }

    pub fn seek(&mut self, to: f64) {
        let to = to.clamp(0.0, self.player.state().duration);
        self.target = Some(to);
        self.player.send(Command::Seek(to));
    }

    fn draw(&mut self, c: &Canvas, view: Area) -> Result<()> {
        c.fill(
            view,
            Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            },
        );
        let source = self.player.state().source;
        let real = (source.0 as f32, source.1 as f32);
        let size = Viewport::default().displayed(real, BitmapView::view_size(view), true);
        // Inutile de recevoir plus de pixels que la vidéo ou l'écran n'en ont.
        let edge = |shown: f32, real: u32| (shown.round() as u32).clamp(1, real.max(1));
        let room = (edge(size.0, source.0), edge(size.1, source.1));
        if room != self.room {
            self.room = room;
            self.player.send(Command::Size(room.0, room.1));
        }
        let lost = !self.image.as_ref().is_some_and(|i| i.belongs_to(c));
        if self.fresh || lost {
            if let Some((pixels, size)) = self.player.frame() {
                // SAFETY : `frame` garantit la taille ; le lecteur vit pendant l'appel.
                unsafe { c.video(&mut self.image, pixels, size)? };
                self.fresh = false;
            }
        }
        if let Some(image) = self.image.as_ref().filter(|i| i.belongs_to(c)) {
            let center = (
                (view.left + view.right) / 2.0,
                (view.top + view.bottom) / 2.0,
            );
            c.image(image, center, size, 0);
        }
        Ok(())
    }
}

impl ListView {
    fn draw(&mut self, c: &Canvas, view: Area) -> Result<()> {
        let s = c.scale;
        if self.listing.entries.is_empty() {
            c.text(
                tr("Vide", "Empty"),
                view,
                Style::Body,
                Align::Center,
                c.palette.muted,
            );
            return Ok(());
        }
        let row = LIST_ROW * s;
        let visible = (view.bottom - view.top - 2.0 * PADDING * s) / row;
        let max = (self.listing.entries.len() as f32 - visible).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max);
        let first = self.scroll as usize;
        let start = view.top + PADDING * s - (self.scroll.fract() * row).round();
        let (left, right) = (view.left + 18.0 * s, view.right - 24.0 * s);
        for (i, entry) in self
            .listing
            .entries
            .iter()
            .skip(first)
            .take(visible.ceil() as usize + 2)
            .enumerate()
        {
            let y = start + i as f32 * row;
            let line = |from: f32, to: f32| area(from, y, to, y + row);
            let (icon, color) = if entry.directory {
                ("\u{E8B7}", c.palette.accent)
            } else {
                ("\u{E7C3}", c.palette.muted)
            };
            c.text(
                icon,
                line(left, left + 20.0 * s),
                Style::Icon,
                Align::Left,
                color,
            );
            let name_end = right - 100.0 * s;
            c.text(
                &entry.name,
                line(left + 30.0 * s, name_end),
                Style::Body,
                Align::Left,
                c.palette.text,
            );
            if let Some(size) = entry.size.filter(|_| !entry.directory) {
                c.text(
                    &human_size(size),
                    line(name_end, right),
                    Style::Small,
                    Align::Right,
                    c.palette.muted,
                );
            }
        }
        Ok(())
    }
}

impl InfoView {
    fn draw(&self, c: &Canvas, view: Area) {
        let s = c.scale;
        let row = 26.0 * s;
        let button = if self.download { 56.0 * s } else { 0.0 };
        let below = self.info.rows.len() as f32 * row + button;
        let mut y = draw_message(c, view, self.glyph, &self.info.message, below) + 6.0 * s;
        let middle = (view.left + view.right) / 2.0;
        for (label, value) in &self.info.rows {
            let left = area(view.left + 12.0 * s, y, middle - 8.0 * s, y + row);
            let right = area(middle + 8.0 * s, y, view.right - 12.0 * s, y + row);
            c.text(label, left, Style::Small, Align::Right, c.palette.muted);
            c.text(value, right, Style::Small, Align::Left, c.palette.text);
            y += row;
        }
    }
}
