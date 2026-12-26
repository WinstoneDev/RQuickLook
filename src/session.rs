//! Réducteur pur : événements → état + effets. Ni horloge, ni disque, ni fenêtre.
//!
//! Chaque demande reçoit une génération. Une réponse dont la génération n'est
//! pas celle attendue est ignorée, quel que soit son ordre d'arrivée.
use crate::preview::{Preview, PreviewError, Request};
use crate::selection::{Generation, Selection, SelectionError, WindowId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Closed,
    Loading,
    Visible,
    Failed,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Touche d'aperçu : ouvre ou ferme.
    Toggle,
    /// Ouverture directe d'une sélection connue (ligne de commande).
    Open(Selection),
    /// L'Explorateur signale un changement ; la sélection reste à lire.
    SelectionChanged,
    Resolved {
        generation: Generation,
        result: Result<Selection, SelectionError>,
    },
    Loaded {
        generation: Generation,
        result: Result<Preview, PreviewError>,
    },
    /// Le chargement dure : montrer l'attente plutôt que rien.
    StillLoading(Generation),
    ShowPage(u32),
    /// Le zoom réclame davantage de pixels.
    Refine(u32),
    AllowDownload,
    /// Relire le fichier sans changer de sélection.
    Reload,
    Close,
    SourceGone(WindowId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Resolve {
        generation: Generation,
        /// Aucun aperçu encore : voir `SelectionSource::current`.
        opening: bool,
    },
    Load {
        request: Request,
    },
    /// Interrompt le travail en cours, devenu inutile.
    Cancel,
    /// Affiche l'état courant de la session.
    Present,
    Hide,
    RestoreFocus(WindowId),
    /// Rend à l'Explorateur la touche retenue.
    ReplayKey,
}

#[derive(Debug)]
pub struct Shown {
    pub selection: Selection,
    pub page: u32,
    pub outcome: Result<Preview, PreviewError>,
}

#[derive(Debug)]
struct Loading {
    generation: Generation,
    selection: Selection,
    page: u32,
}

/// Lecture de la sélection et chargement avancent indépendamment : relire une
/// sélection inchangée n'interrompt ni n'efface rien.
#[derive(Debug, Default)]
pub struct Session {
    generation: Generation,
    resolving: Option<Generation>,
    loading: Option<Loading>,
    shown: Option<Shown>,
    max_edge: Option<u32>,
    allow_download: bool,
}

impl Session {
    pub fn phase(&self) -> Phase {
        if self.loading.is_some() {
            return Phase::Loading;
        }
        match (&self.shown, self.resolving) {
            (Some(Shown { outcome: Ok(_), .. }), _) => Phase::Visible,
            (Some(_), _) => Phase::Failed,
            (None, Some(_)) => Phase::Loading,
            (None, None) => Phase::Closed,
        }
    }

    pub fn shown(&self) -> Option<&Shown> {
        self.shown.as_ref()
    }

    /// Sélection visée : celle qui charge, sinon celle qui est affichée.
    pub fn target(&self) -> Option<&Selection> {
        self.loading
            .as_ref()
            .map(|l| &l.selection)
            .or(self.shown.as_ref().map(|s| &s.selection))
    }

    /// Génération du chargement en cours.
    pub fn loading_generation(&self) -> Option<Generation> {
        self.loading.as_ref().map(|l| l.generation)
    }

    pub fn apply(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Toggle if self.phase() == Phase::Closed => self.resolve(),
            Event::Toggle | Event::Close => self.close(true),
            Event::Open(selection) => {
                self.shown = None;
                self.load_new(selection)
            }
            Event::SelectionChanged if self.phase() == Phase::Closed => Vec::new(),
            Event::SelectionChanged => self.resolve(),
            Event::Resolved { generation, result } => self.resolved(generation, result),
            Event::Loaded { generation, result } => self.loaded(generation, result),
            Event::StillLoading(generation) => {
                if self
                    .loading
                    .as_ref()
                    .is_some_and(|l| l.generation == generation)
                {
                    vec![Effect::Present]
                } else {
                    Vec::new()
                }
            }
            Event::ShowPage(page) => self.reload(page),
            Event::Refine(max_edge) => {
                self.max_edge = Some(max_edge);
                self.reload(self.current_page())
            }
            Event::AllowDownload => {
                self.allow_download = true;
                self.reload(self.current_page())
            }
            Event::Reload => self.reload(self.current_page()),
            Event::SourceGone(window) if self.target().is_some_and(|s| s.window == window) => {
                self.close(false)
            }
            Event::SourceGone(_) => Vec::new(),
        }
    }

    fn current_page(&self) -> u32 {
        self.loading
            .as_ref()
            .map(|l| l.page)
            .or(self.shown.as_ref().map(|s| s.page))
            .unwrap_or(0)
    }

    fn next(&mut self) -> Generation {
        self.generation += 1;
        self.generation
    }

    fn resolve(&mut self) -> Vec<Effect> {
        let generation = self.next();
        self.resolving = Some(generation);
        vec![Effect::Resolve {
            generation,
            opening: self.target().is_none(),
        }]
    }

    fn resolved(
        &mut self,
        generation: Generation,
        result: Result<Selection, SelectionError>,
    ) -> Vec<Effect> {
        if self.resolving != Some(generation) {
            return Vec::new();
        }
        self.resolving = None;
        match result {
            Ok(selection) if !selection.editable => {
                let unchanged = self.target().is_some_and(|t| t.path == selection.path);
                if unchanged {
                    Vec::new()
                } else {
                    self.load_new(selection)
                }
            }
            // Pendant le suivi, une sélection vide ou multiple conserve l'aperçu.
            _ if self.target().is_some() => Vec::new(),
            _ => vec![Effect::ReplayKey],
        }
    }

    fn load_new(&mut self, selection: Selection) -> Vec<Effect> {
        self.allow_download = false;
        self.max_edge = None;
        self.load(selection, 0)
    }

    fn load(&mut self, selection: Selection, page: u32) -> Vec<Effect> {
        let generation = self.next();
        let work = selection.monitor.work;
        let request = Request {
            generation,
            path: selection.path.clone(),
            page,
            max_edge: self
                .max_edge
                .unwrap_or_else(|| work.width().max(work.height()).max(256) as u32),
            allow_download: self.allow_download,
        };
        self.loading = Some(Loading {
            generation,
            selection,
            page,
        });
        vec![Effect::Cancel, Effect::Load { request }]
    }

    fn reload(&mut self, page: u32) -> Vec<Effect> {
        match self.target().cloned() {
            Some(selection) => self.load(selection, page),
            None => Vec::new(),
        }
    }

    fn loaded(
        &mut self,
        generation: Generation,
        result: Result<Preview, PreviewError>,
    ) -> Vec<Effect> {
        let consistent = result.as_ref().map_or(true, |p| p.generation == generation);
        match self.loading.take() {
            Some(l) if l.generation == generation && consistent => {
                self.shown = Some(Shown {
                    selection: l.selection,
                    page: l.page,
                    outcome: result,
                });
                vec![Effect::Present]
            }
            other => {
                self.loading = other;
                Vec::new()
            }
        }
    }

    fn close(&mut self, restore_focus: bool) -> Vec<Effect> {
        if self.phase() == Phase::Closed {
            return Vec::new();
        }
        let window = self.target().map(|s| s.window);
        self.resolving = None;
        self.loading = None;
        self.shown = None;
        let mut effects = vec![Effect::Cancel];
        // Avant de masquer : Windows n'accorde ce droit qu'à la fenêtre active.
        if let (true, Some(window)) = (restore_focus, window) {
            effects.push(Effect::RestoreFocus(window));
        }
        effects.push(Effect::Hide);
        effects
    }
}
