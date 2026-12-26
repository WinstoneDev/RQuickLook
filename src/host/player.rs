//! Pilote du lecteur isolé : le lance, lit ses images, lui envoie les commandes.
use crate::sandbox::Child;
use rquicklook::playback::{Command, Update, SLOTS, SLOT_BYTES};
use rquicklook::preview::PreviewError;
use rquicklook::provider::{Budget, CancelToken};
use std::fs::File;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::core::{Owned, Result};
use windows::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, UnmapViewOfFile, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS,
    PAGE_READWRITE,
};

/// Mémoire partagée avec le lecteur. L'hôte ne fait que la lire.
struct Shared {
    handle: Owned<HANDLE>,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

// SAFETY : adresse valable dans tout le processus, libérée par le dernier détenteur.
unsafe impl Send for Shared {}

impl Shared {
    fn new() -> Result<Self> {
        let size = SLOTS * SLOT_BYTES;
        // SAFETY : section anonyme ; la vue est rendue par Drop.
        unsafe {
            let handle = Owned::new(CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                0,
                size as u32,
                None,
            )?);
            let view = MapViewOfFile(*handle, FILE_MAP_READ, 0, 0, size);
            if view.Value.is_null() {
                return Err(windows::core::Error::from_thread());
            }
            Ok(Self { handle, view })
        }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY : vue créée par `new`, plus utilisée.
        let _ = unsafe { UnmapViewOfFile(self.view) };
    }
}

#[derive(Default)]
struct Feed {
    latest: Mutex<Option<Update>>,
    /// Le processus s'est arrêté.
    closed: AtomicBool,
}

impl Feed {
    fn latest(&self) -> std::sync::MutexGuard<'_, Option<Update>> {
        self.latest.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Player {
    shared: Shared,
    feed: Arc<Feed>,
    commands: Sender<Command>,
    /// Emplacement affiché, gardé pour pouvoir redessiner.
    held: Option<u8>,
    state: Update,
    // Détruit en dernier : ferme le job, donc arrête le lecteur.
    _child: Child,
}

impl Player {
    /// Lance le lecteur et attend la première image, en pause.
    pub fn open(
        extension: &str,
        file: &File,
        edge: u32,
        budget: &Budget,
        cancel: &CancelToken,
        wake: fn(),
    ) -> std::result::Result<Self, PreviewError> {
        let other = |e: windows::core::Error| PreviewError::Other(e.message());
        let shared = Shared::new().map_err(other)?;
        let (mut child, mut pipe) =
            Child::start_player(extension, file, *shared.handle, edge).map_err(other)?;
        // Un tube plein ne doit jamais bloquer l'interface.
        let (commands, queue) = channel::<Command>();
        std::thread::spawn(move || {
            while let Ok(command) = queue.recv() {
                if command.write(&mut pipe).is_err() {
                    break;
                }
            }
        });
        let feed = Arc::new(Feed::default());
        let mut output = child
            .output
            .take()
            .ok_or_else(|| PreviewError::Corrupt(String::new()))?;
        let (sink, release) = (feed.clone(), commands.clone());
        std::thread::spawn(move || {
            while let Ok(mut update) = Update::read(&mut output) {
                {
                    let mut latest = sink.latest();
                    if let Some(skipped) = latest.as_ref().and_then(|u| u.slot) {
                        // Image jamais affichée : la rendre, ou la garder à montrer.
                        if update.slot.is_some() {
                            let _ = release.send(Command::Release(skipped));
                        } else if let Some(old) = latest.as_ref() {
                            (update.slot, update.size) = (old.slot, old.size);
                        }
                    }
                    *latest = Some(update);
                }
                wake();
            }
            sink.closed.store(true, Ordering::Relaxed);
            wake();
        });
        let deadline = Instant::now() + budget.time;
        loop {
            cancel.check()?;
            if let Some(state) = *feed.latest() {
                break Ok(Self {
                    shared,
                    commands,
                    held: None,
                    state,
                    _child: child,
                    feed: feed.clone(),
                });
            }
            if feed.closed.load(Ordering::Relaxed) {
                return Err(PreviewError::Corrupt("codec Windows absent".into()));
            }
            if Instant::now() > deadline {
                return Err(PreviewError::LimitReached);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    pub fn state(&self) -> &Update {
        &self.state
    }

    pub fn is_closed(&self) -> bool {
        self.feed.closed.load(Ordering::Relaxed)
    }

    /// Prend en compte le dernier message ; vrai si une nouvelle image est à afficher.
    pub fn refresh(&mut self) -> bool {
        let Some(update) = self.feed.latest().take() else {
            return false;
        };
        let size = self.state.size;
        self.state = update;
        match update.slot {
            Some(slot) => {
                if let Some(old) = self.held.replace(slot).filter(|old| *old != slot) {
                    self.send(Command::Release(old));
                }
                true
            }
            None => {
                self.state.size = size;
                false
            }
        }
    }

    /// Pixels de l'image tenue : adresse valable tant que `self` vit, et dimensions.
    pub fn frame(&self) -> Option<(*const u8, (u32, u32))> {
        // `Update::read` a borné l'emplacement et les dimensions.
        let start = usize::from(self.held?) * SLOT_BYTES;
        let base = self.view().cast::<u8>();
        // SAFETY : start < SLOTS * SLOT_BYTES, taille de la vue.
        Some((unsafe { base.add(start) }, self.state.size))
    }

    fn view(&self) -> *const core::ffi::c_void {
        self.shared.view.Value
    }
}
