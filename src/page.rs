//! Texte reconnu sur une page : mots placés, sélection à la souris et copie.
//!
//! Les positions vont de 0 à 1 dans la page non pivotée : elles restent justes quel que
//! soit le zoom.
use crate::preview::PreviewError;
use std::io::{self, Read, Write};
use std::ops::Range;

const MAX_WORDS: usize = 20_000;
const MAX_WORD: usize = 400;

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    /// Numéro de ligne, croissant dans l'ordre de lecture.
    pub line: u32,
    pub text: String,
}

/// Page dessinée à l'écran : centre, taille affichée (rotation comprise), quarts de tour.
#[derive(Clone, Copy, Debug)]
pub struct Placed {
    pub center: (f32, f32),
    pub size: (f32, f32),
    pub quarter_turns: u8,
}

impl Placed {
    /// Point de l'écran ramené dans la page.
    pub fn to_page(&self, x: f32, y: f32) -> (f32, f32) {
        let u = (x - self.center.0) / self.size.0 + 0.5;
        let v = (y - self.center.1) / self.size.1 + 0.5;
        match self.quarter_turns % 4 {
            0 => (u, v),
            1 => (v, 1.0 - u),
            2 => (1.0 - u, 1.0 - v),
            _ => (1.0 - v, u),
        }
    }

    /// Rectangle d'un mot à l'écran : gauche, haut, droite, bas.
    pub fn to_screen(&self, w: &Word) -> (f32, f32, f32, f32) {
        let point = |x: f32, y: f32| {
            let (u, v) = match self.quarter_turns % 4 {
                0 => (x, y),
                1 => (1.0 - y, x),
                2 => (1.0 - x, 1.0 - y),
                _ => (y, 1.0 - x),
            };
            (
                self.center.0 + (u - 0.5) * self.size.0,
                self.center.1 + (v - 0.5) * self.size.1,
            )
        };
        let (a, b) = (point(w.left, w.top), point(w.right, w.bottom));
        (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageText {
    pub words: Vec<Word>,
    /// Premier mot cliqué et dernier atteint.
    picked: Option<(usize, usize)>,
}

impl PageText {
    pub fn new(words: Vec<Word>) -> Self {
        Self {
            words,
            picked: None,
        }
    }

    /// Mot sous le point, avec une petite tolérance.
    pub fn at(&self, (x, y): (f32, f32)) -> Option<usize> {
        const SLACK: f32 = 0.003;
        self.words.iter().position(|w| {
            x >= w.left - SLACK
                && x <= w.right + SLACK
                && y >= w.top - SLACK
                && y <= w.bottom + SLACK
        })
    }

    /// Mot le plus proche : la hauteur prime, pour suivre la ligne sous la souris.
    fn nearest(&self, (x, y): (f32, f32)) -> Option<usize> {
        let gap = |v: f32, low: f32, high: f32| (low - v).max(v - high).max(0.0);
        let far = |w: &Word| gap(y, w.top, w.bottom) * 8.0 + gap(x, w.left, w.right);
        (0..self.words.len()).min_by(|a, b| far(&self.words[*a]).total_cmp(&far(&self.words[*b])))
    }

    /// Commence une sélection ; faux si aucun mot n'est sous le point.
    pub fn begin(&mut self, at: (f32, f32)) -> bool {
        self.picked = self.at(at).map(|i| (i, i));
        self.picked.is_some()
    }

    pub fn extend(&mut self, at: (f32, f32)) {
        if let (Some((first, _)), Some(last)) = (self.picked, self.nearest(at)) {
            self.picked = Some((first, last));
        }
    }

    pub fn pick_all(&mut self) {
        self.picked = self.words.len().checked_sub(1).map(|last| (0, last));
    }

    pub fn clear(&mut self) {
        self.picked = None;
    }

    pub fn picked(&self) -> Range<usize> {
        self.picked.map_or(0..0, |(a, b)| a.min(b)..a.max(b) + 1)
    }

    /// Mots choisis, ou toute la page.
    pub fn to_copy(&self) -> String {
        let range = self.picked();
        if range.is_empty() {
            self.text()
        } else {
            join(&self.words[range])
        }
    }

    /// Toute la page.
    pub fn text(&self) -> String {
        join(&self.words)
    }
}

/// Un espace entre deux mots, un retour entre deux lignes.
fn join(words: &[Word]) -> String {
    let mut out = String::new();
    let mut line = None;
    for w in words {
        match line {
            None => {}
            Some(l) if l == w.line => out.push(' '),
            Some(_) => out.push('\n'),
        }
        line = Some(w.line);
        out.push_str(&w.text);
    }
    out
}

const MAGIC: &[u8; 4] = b"RQT1";

pub fn write(out: &mut impl Write, words: &[Word]) -> io::Result<()> {
    let words = &words[..words.len().min(MAX_WORDS)];
    out.write_all(MAGIC)?;
    out.write_all(&(words.len() as u32).to_le_bytes())?;
    for w in words {
        for v in [w.left, w.top, w.right, w.bottom] {
            out.write_all(&v.to_le_bytes())?;
        }
        out.write_all(&w.line.to_le_bytes())?;
        let mut end = w.text.len().min(MAX_WORD);
        while !w.text.is_char_boundary(end) {
            end -= 1;
        }
        out.write_all(&(end as u32).to_le_bytes())?;
        out.write_all(&w.text.as_bytes()[..end])?;
    }
    out.flush()
}

/// La réponse du processus isolé est considérée comme hostile : tout est borné.
pub fn read(input: &mut impl Read) -> Result<Vec<Word>, PreviewError> {
    fn array<const N: usize>(input: &mut impl Read) -> Result<[u8; N], PreviewError> {
        let mut bytes = [0; N];
        input
            .read_exact(&mut bytes)
            .map_err(|_| PreviewError::Corrupt(String::new()))?;
        Ok(bytes)
    }
    let broken = || PreviewError::Corrupt(String::new());
    if &array::<4>(input)? != MAGIC {
        return Err(broken());
    }
    let count = u32::from_le_bytes(array(input)?) as usize;
    if count > MAX_WORDS {
        return Err(broken());
    }
    let mut words = Vec::new();
    for _ in 0..count {
        let mut place = [0f32; 4];
        for v in &mut place {
            *v = f32::from_le_bytes(array(input)?);
            if !v.is_finite() {
                return Err(broken());
            }
            *v = v.clamp(0.0, 1.0);
        }
        let line = u32::from_le_bytes(array(input)?);
        let length = u32::from_le_bytes(array(input)?) as usize;
        if length > MAX_WORD {
            return Err(broken());
        }
        let mut text = vec![0; length];
        input.read_exact(&mut text).map_err(|_| broken())?;
        words.push(Word {
            left: place[0].min(place[2]),
            top: place[1].min(place[3]),
            right: place[0].max(place[2]),
            bottom: place[1].max(place[3]),
            line,
            text: crate::text::display_name(&String::from_utf8_lossy(&text)),
        });
    }
    Ok(words)
}
