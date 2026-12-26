//! Sélection de texte dans l'aperçu : étendue, mots, lignes et copie.
use crate::layout::columns;
use std::ops::Range;

/// Pas de la sélection : clic simple, double ou triple.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Char,
    Word,
    Line,
}

/// Étendue choisie, en octets du texte. Les bornes tombent toujours entre deux caractères.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    unit: Unit,
    /// Élément du premier clic : il reste sélectionné quel que soit le sens du geste.
    origin: Range<usize>,
    range: Range<usize>,
    /// Extrémité mobile, déplacée par Maj + flèches.
    caret: usize,
}

/// Pas d'un déplacement au clavier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Char,
    Word,
    /// Bord de la ligne.
    Line,
    /// Bord du texte.
    Text,
}

/// Position atteinte depuis `at`. Un accent combiné reste avec sa lettre.
pub fn step(text: &str, at: usize, by: Step, forward: bool) -> usize {
    let at = floor(text, at);
    let (before, after) = text.split_at(at);
    match (by, forward) {
        (Step::Text, true) => text.len(),
        (Step::Text, false) => 0,
        (Step::Line, true) => after.find('\n').map_or(text.len(), |i| at + i),
        (Step::Line, false) => before.rfind('\n').map_or(0, |i| i + 1),
        (Step::Char, true) => {
            let mut next = after.char_indices().skip(1);
            next.find(|(_, c)| *c == '\n' || columns(*c, 0) > 0)
                .map_or(text.len(), |(i, _)| at + i)
        }
        (Step::Char, false) => before
            .char_indices()
            .rev()
            .find(|(_, c)| *c == '\n' || columns(*c, 0) > 0)
            .map_or(0, |(i, _)| i),
        // Comme les champs de Windows : le mot, puis les espaces qui le suivent.
        (Step::Word, true) => {
            let Some(first) = after.chars().next() else {
                return at;
            };
            let wanted = class(first);
            let rest = if wanted == Class::Space {
                after
            } else {
                after.trim_start_matches(|c| class(c) == wanted)
            };
            text.len() - rest.trim_start_matches(|c| class(c) == Class::Space).len()
        }
        (Step::Word, false) => {
            let word = before.trim_end_matches(|c| class(c) == Class::Space);
            let Some(last) = word.chars().next_back() else {
                return 0;
            };
            let wanted = class(last);
            word.trim_end_matches(|c| class(c) == wanted).len()
        }
    }
}

fn floor(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

impl Mark {
    pub fn new(text: &str, at: usize, unit: Unit) -> Self {
        let origin = around(text, at, unit);
        Self {
            unit,
            caret: origin.end,
            range: origin.clone(),
            origin,
        }
    }

    pub fn all(text: &str) -> Self {
        Self {
            origin: 0..0,
            ..Self::exactly(0..text.len())
        }
    }

    /// Étendue déjà connue, par exemple une occurrence trouvée.
    pub fn exactly(range: Range<usize>) -> Self {
        Self {
            unit: Unit::Char,
            origin: range.clone(),
            caret: range.end,
            range,
        }
    }

    /// Étend ou réduit la sélection jusqu'à `at`.
    pub fn extend(&mut self, text: &str, at: usize) {
        let reached = around(text, at, self.unit);
        self.range = self.origin.start.min(reached.start)..self.origin.end.max(reached.end);
        self.caret = if reached.start < self.origin.start {
            reached.start
        } else {
            self.range.end
        };
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    /// Déplace l'extrémité mobile ; l'autre bord ne bouge pas.
    pub fn move_caret(&mut self, text: &str, to: usize) {
        let anchor = if self.caret == self.range.start {
            self.range.end
        } else {
            self.range.start
        };
        self.caret = floor(text, to);
        self.unit = Unit::Char;
        self.origin = anchor..anchor;
        self.range = anchor.min(self.caret)..anchor.max(self.caret);
    }

    pub fn range(&self) -> Range<usize> {
        self.range.clone()
    }
}

#[derive(PartialEq)]
enum Class {
    Word,
    Space,
    Sign,
}

fn class(c: char) -> Class {
    if c.is_alphanumeric() || c == '_' || columns(c, 0) == 0 {
        Class::Word
    } else if c.is_whitespace() {
        Class::Space
    } else {
        Class::Sign
    }
}

fn around(text: &str, at: usize, unit: Unit) -> Range<usize> {
    let at = floor(text, at);
    let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    match unit {
        Unit::Char => at..at,
        Unit::Line => line_start..(line_end + 1).min(text.len()),
        Unit::Word => {
            // En fin de ligne, le mot désigné est celui qui précède.
            let (before, after) = (&text[line_start..at], &text[at..line_end]);
            let Some(c) = after.chars().next().or(before.chars().next_back()) else {
                return at..at;
            };
            let wanted = class(c);
            let same = |c: char| class(c) == wanted;
            let start = line_start + before.trim_end_matches(same).len();
            let end = line_end - after.trim_start_matches(same).len();
            start..end
        }
    }
}

/// Texte prêt pour le presse-papiers Windows : UTF-16, CRLF, zéro final.
pub fn clipboard(text: &str) -> Vec<u16> {
    let mut out = Vec::with_capacity(text.len() + 1);
    let mut previous = '\0';
    for c in text.chars() {
        match c {
            '\n' if previous != '\r' => out.extend([13, 10]),
            '\0' => out.push(0xFFFD),
            c => out.extend_from_slice(c.encode_utf16(&mut [0; 2])),
        }
        previous = c;
    }
    out.push(0);
    out
}
