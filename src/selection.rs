//! Contrat de sélection : ce que l'Explorateur désigne au moment de l'appui.
use std::collections::VecDeque;
use std::fmt;
use std::path::PathBuf;

/// Numéro croissant attribué à chaque demande ; seule la plus récente compte.
pub type Generation = u64;

/// Identifiant opaque de la fenêtre d'où vient la sélection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowId(pub isize);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

/// Écran qui porte la fenêtre source. `work` exclut la barre des tâches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub work: Rect,
    pub dpi: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub generation: Generation,
    pub path: PathBuf,
    /// Vrai quand une saisie est en cours (renommage, recherche, adresse).
    pub editable: bool,
    pub monitor: Monitor,
    pub window: WindowId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectionError {
    /// La fenêtre active n'est pas une vue de fichiers.
    NotExplorer,
    Empty,
    Multiple,
    /// Élément virtuel sans chemin : Ce PC, téléphone, panneau de configuration.
    NotFileSystem,
    /// L'Explorateur n'a pas répondu ou a fermé la fenêtre.
    Unavailable(String),
}

impl fmt::Display for SelectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotExplorer => f.write_str("La fenêtre active n’est pas l’Explorateur"),
            Self::Empty => f.write_str("Aucun fichier sélectionné"),
            Self::Multiple => f.write_str("Plusieurs fichiers sélectionnés"),
            Self::NotFileSystem => f.write_str("Élément sans fichier associé"),
            Self::Unavailable(e) => write!(f, "Explorateur indisponible : {e}"),
        }
    }
}

/// Port vers l'environnement de bureau.
pub trait SelectionSource {
    /// Lit la sélection actuelle et la marque avec `generation`.
    ///
    /// `opening` : l'utilisateur vient de demander un aperçu. Si rien n'est sélectionné,
    /// la source sélectionne alors l'élément qui a le focus, comme le ferait Espace.
    fn current(
        &mut self,
        generation: Generation,
        opening: bool,
    ) -> Result<Selection, SelectionError>;
}

/// ADAPTATEUR DE TEST : rejoue des réponses préparées, sans Explorateur ni Windows.
#[derive(Default)]
pub struct FakeSelectionSource {
    answers: VecDeque<Result<Selection, SelectionError>>,
    /// Élément mis en évidence sans être sélectionné.
    pub focused: Option<Selection>,
}

impl FakeSelectionSource {
    pub fn push(&mut self, answer: Result<Selection, SelectionError>) {
        self.answers.push_back(answer);
    }
}

impl SelectionSource for FakeSelectionSource {
    fn current(
        &mut self,
        generation: Generation,
        opening: bool,
    ) -> Result<Selection, SelectionError> {
        let answer = self
            .answers
            .pop_front()
            .unwrap_or(Err(SelectionError::Empty));
        let mut selection = match (answer, &self.focused) {
            (Err(SelectionError::Empty), Some(focused)) if opening => focused.clone(),
            (answer, _) => answer?,
        };
        selection.generation = generation;
        Ok(selection)
    }
}
