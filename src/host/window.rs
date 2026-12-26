//! Fenêtre d'aperçu : traduit les messages Windows en événements et exécute les effets.
//!
//! La fenêtre s'affiche sans prendre le focus : l'Explorateur garde le clavier,
//! donc les flèches continuent d'y déplacer la sélection.
use crate::content::{glyph, Content, MediaView};
use crate::explorer::{self, ExplorerSource};
use crate::paint::{area, wide, Align, Area, Canvas, Painter, Palette, Style};
use crate::player::Player;
use crate::sandbox::Sandbox;
use crate::update::{self, Found};
use crate::{accessibility, clipboard, install, keyboard, tray};
use rquicklook::config::{Config, Language, Theme, Updates};
use rquicklook::keys::{KeyAction, Shortcut};
use rquicklook::lang::{self, plural, tr, Lang};
use rquicklook::layout::{human_size, window_rect};
use rquicklook::marking::{Step, Unit};
use rquicklook::page::{PageText, Word};
use rquicklook::playback::{clock, rate_label, Command};
use rquicklook::preview::{Kind, Payload, Preview, PreviewError, Request};
use rquicklook::provider::{Budget, CancelToken, Engine};
use rquicklook::search::{Search, MAX_QUERY};
use rquicklook::selection::{Generation, Monitor, Rect, Selection, SelectionSource, WindowId};
use rquicklook::session::{Effect, Event, Phase, Session};
use rquicklook::update::Version;
use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Instant;
use windows::core::{w, Result, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{InvalidateRect, ScreenToClient, ValidateRect};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::SystemServices::{
    HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, HEAP_OPTIMIZE_RESOURCES_INFORMATION,
};
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_SHIFT};
use windows::Win32::UI::Accessibility::{
    SetWinEventHook, UnhookWinEvent, HCF_HIGHCONTRASTON, HIGHCONTRASTW, HWINEVENTHOOK,
};
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{ITaskbarList, TaskbarList};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("RQuickLook.Preview");
const HEADER: f32 = 56.0;
const NOTICE: f32 = 30.0;
/// Barre de lecture des vidéos.
const CONTROLS: f32 = 48.0;
/// Saut des flèches gauche et droite, en secondes.
const JUMP: f64 = 5.0;
/// Des événements attendent dans la file.
const WM_WAKE: u32 = WM_APP + 1;
pub const WM_TRAY: u32 = WM_APP + 2;
const WM_FOREGROUND: u32 = WM_APP + 3;
const WM_FOLLOW: u32 = WM_APP + 4;
const WM_SOURCE_GONE: u32 = WM_APP + 5;
/// Le lecteur vidéo a envoyé une image ou changé d'état.
const WM_MEDIA: u32 = WM_APP + 6;
/// Demandes d'un lecteur d'écran : voir `accessibility`.
const WM_INVOKE: u32 = WM_APP + 7;
const WM_FOCUS: u32 = WM_APP + 8;
const WM_SLIDE: u32 = WM_APP + 9;
const TIMER_SLOW: usize = 1;
const TIMER_FOLLOW: usize = 2;
const TIMER_REFINE: usize = 3;
const TIMER_PURGE: usize = 4;
const TIMER_SCROLL: usize = 5;
const TIMER_COPIED: usize = 6;
/// Recherche périodique d'une nouvelle version.
const TIMER_CHECK: usize = 7;
/// Installation reportée à la fin de l'aperçu.
const TIMER_INSTALL: usize = 8;
/// Reconnaissance du texte, une fois la page restée affichée.
const TIMER_WORDS: usize = 9;
/// Réglage à écrire une fois stabilisé.
const TIMER_SAVE: usize = 10;
const WORDS_MS: u32 = 250;
const SAVE_MS: u32 = 600;
const FIRST_CHECK_MS: u32 = 60_000;
const CHECK_MS: u32 = 24 * 3600 * 1000;
const INSTALL_MS: u32 = 30_000;
const SCROLL_MS: u32 = 40;
/// Durée de la coche qui confirme une copie.
const COPIED_MS: u32 = 1500;
/// Un fichier affiché plus vite n'a pas besoin d'état d'attente.
const SLOW_MS: u32 = 150;
const FOLLOW_MS: u32 = 30;
/// Le cache est rendu au système après ce délai sans aperçu.
const PURGE_MS: u32 = 60_000;
const MAX_LOADS: usize = 8;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static SOURCE: AtomicIsize = AtomicIsize::new(0);
/// Une relecture de la sélection est déjà programmée.
static FOLLOWING: AtomicBool = AtomicBool::new(false);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

pub enum Mode {
    /// Attend la touche d'aperçu dans l'Explorateur.
    /// La version précédente est donnée au retour d'une mise à jour.
    Resident(Option<Version>),
    /// Affiche un fichier puis s'arrête.
    Once(PathBuf),
}

/// Génération demandée, et vrai s'il s'agit d'ouvrir un aperçu.
type Query = (Generation, bool);

enum Input {
    Event(Event),
    Key(KeyAction, Instant),
    /// Résultat d'une recherche de mise à jour, et vrai si l'utilisateur l'a demandée.
    Update(std::io::Result<Found>, bool),
    /// Mots reconnus sur une page.
    Words(PathBuf, u32, Vec<Word>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Close,
    Theme,
    Wrap,
    Copy,
    Find,
    FindPrevious,
    FindNext,
    FindClose,
    ZoomIn,
    ZoomOut,
    Rotate,
    PreviousPage,
    NextPage,
    Download,
    Play,
    Mute,
    /// Vitesse suivante, puis retour à la plus lente : pour le bouton.
    Speed,
    Faster,
    Slower,
    Captions,
}

/// Curseurs exposés aux lecteurs d'écran.
const SLIDER_TIME: u32 = 0;
const SLIDER_VOLUME: u32 = 1;

struct Button {
    action: Action,
    rect: Area,
    glyph: &'static str,
    label: &'static str,
    enabled: bool,
}

#[derive(Default)]
struct Header {
    title: String,
    subtitle: String,
    glyph: &'static str,
}

enum Drag {
    /// Écart entre la souris et le haut du curseur de défilement.
    Scroll(f32),
    Pan((f32, f32)),
    /// Dernière position de la souris pendant une sélection de texte.
    Select((f32, f32)),
    /// Déplacement dans une vidéo.
    Seek,
    Volume,
    /// Sélection dans une page de document.
    Words,
}

struct App {
    window: HWND,
    once: bool,
    session: Session,
    engine: Arc<Engine>,
    sandbox: Arc<Sandbox>,
    /// Lecteur de la vidéo sur le point d'être affichée.
    arriving: Option<Player>,
    /// Mise à jour téléchargée, installée dès que l'aperçu est fermé.
    update: Option<(PathBuf, Version)>,
    inbox: Receiver<Input>,
    outbox: Sender<Input>,
    shell: Sender<Query>,
    cancel: CancelToken,
    painter: Painter,
    palette: Palette,
    content: Content,
    header: Header,
    truncated: bool,
    /// Fichier et page du contenu affiché, pour conserver zoom et rotation.
    current: Option<(PathBuf, u32)>,
    buttons: Vec<Button>,
    hover: Option<Action>,
    focus: Option<Action>,
    drag: Option<Drag>,
    /// Heure et lieu du dernier double-clic, pour reconnaître le troisième.
    double_click: Option<(Instant, (f32, f32))>,
    /// Résultat de la dernière copie, affiché un instant sur le bouton.
    copied: Option<bool>,
    high_surrogate: Option<u16>,
    config: Config,
    config_path: PathBuf,
    /// La configuration a changé sans être encore écrite.
    unsaved: bool,
    captions: bool,
    /// Animation suspendue par l'utilisateur.
    paused: bool,
    /// Reconnaissance de texte en cours.
    reading: CancelToken,
    /// L'utilisateur a déplacé la fenêtre : ne plus la recentrer.
    placed: bool,
    hooks: Vec<HWINEVENTHOOK>,
    pressed_at: Option<Instant>,
    trace: Option<PathBuf>,
}

pub fn run(mode: Mode, trace: Option<PathBuf>) -> Result<()> {
    // SAFETY : création classique de fenêtre ; le thread pompe ensuite ses messages.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: tray::icon(false),
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!("RQuickLook"),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            100,
            100,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        WINDOW.store(window.0 as isize, Ordering::Relaxed);
        let app = App::new(window, &mode, trace)?;
        APP.set(Some(app));
        match mode {
            Mode::Resident(previous) => {
                let sender = with_app(|app| app.outbox.clone()).ok_or(E_FAIL)?;
                keyboard::start(window, move |action| {
                    let _ = sender.send(Input::Key(action, Instant::now()));
                    wake();
                })?;
                tray::add(window);
                if previous.is_some_and(|from| from < Version::current()) {
                    let done = tr("Mise à jour installée : version ", "Updated to version ");
                    tray::notify(window, &format!("{done}{}", Version::current()));
                }
                // Laisser le démarrage de Windows se terminer.
                SetTimer(Some(window), TIMER_CHECK, FIRST_CHECK_MS, None);
            }
            Mode::Once(path) => {
                let monitor = explorer::monitor_of(GetForegroundWindow());
                with_app(|app| {
                    app.pressed_at = Some(Instant::now());
                    app.handle(Event::Open(Selection {
                        generation: 0,
                        path,
                        editable: false,
                        monitor,
                        window: WindowId(0),
                    }))
                });
            }
        }
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        tray::remove(window);
        APP.set(None);
    }
    Ok(())
}

fn wake() {
    post(WM_WAKE, 0);
}

/// Appelé par le fil qui écoute le lecteur vidéo.
pub fn wake_media() {
    post(WM_MEDIA, 0);
}

pub fn invoke_control(id: u32) {
    post(WM_INVOKE, id as isize);
}

pub fn focus_control(id: u32) {
    post(WM_FOCUS, id as isize);
}

pub fn set_slider(id: u32, value: f64) {
    post_two(WM_SLIDE, id as usize, (value * 1000.0) as isize);
}

fn post(message: u32, value: isize) {
    post_two(message, 0, value);
}

fn post_two(message: u32, first: usize, second: isize) {
    let window = HWND(WINDOW.load(Ordering::Relaxed) as *mut _);
    // SAFETY : envoi asynchrone ; une fenêtre détruite renvoie une erreur ignorée.
    let _ = unsafe { PostMessageW(Some(window), message, WPARAM(first), LPARAM(second)) };
}

/// Les messages envoyés pendant un traitement (déplacement, activation) reviennent
/// ici alors que l'état est emprunté : ils prennent alors leur chemin par défaut.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Un thread COM par application : il sérialise les lectures de sélection.
fn start_shell(window: HWND, events: Sender<Input>) -> Sender<Query> {
    let (send, receive) = channel::<Query>();
    let window = window.0 as isize;
    std::thread::spawn(move || {
        // SAFETY : initialisation COM propre à ce thread.
        if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
            return;
        }
        let mut source = ExplorerSource {
            preview: HWND(window as *mut _),
        };
        while let Ok(mut query) = receive.recv() {
            // Seule la dernière demande compte.
            while let Ok(newer) = receive.try_recv() {
                query = newer;
            }
            let (generation, opening) = query;
            let result = source.current(generation, opening);
            let _ = events.send(Input::Event(Event::Resolved { generation, result }));
            wake();
        }
    });
    send
}

impl App {
    fn new(window: HWND, mode: &Mode, trace: Option<PathBuf>) -> Result<Self> {
        let config_path = install::config_path();
        let (config, _) = Config::load(&config_path);
        lang::set(install::language(&config));
        let (outbox, inbox) = channel();
        let sandbox = Arc::new(Sandbox::default());
        let engine = Engine::new(
            sandbox.clone(),
            Budget::default(),
            config.cache_mb as usize * 1024 * 1024,
        );
        engine.set_excluded(config.excluded.clone());
        keyboard::set_shortcut(config.shortcut);
        let mut app = Self {
            window,
            once: matches!(mode, Mode::Once(_)),
            session: Session::default(),
            engine: Arc::new(engine),
            sandbox,
            arriving: None,
            update: None,
            inbox,
            shell: start_shell(window, outbox.clone()),
            outbox,
            cancel: CancelToken::default(),
            painter: Painter::new(window)?,
            palette: Palette::DARK,
            content: Content::Empty,
            header: Header::default(),
            truncated: false,
            current: None,
            buttons: Vec::new(),
            hover: None,
            focus: None,
            drag: None,
            double_click: None,
            copied: None,
            high_surrogate: None,
            config,
            config_path,
            unsaved: false,
            captions: true,
            paused: false,
            reading: CancelToken::default(),
            placed: false,
            hooks: Vec::new(),
            pressed_at: None,
            trace,
        };
        app.apply_theme();
        // SAFETY : attributs DWM sur notre fenêtre ; ignorés par les anciens Windows.
        unsafe {
            let round = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                window,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const round).cast(),
                size_of_val(&round) as u32,
            );
            // Une marge conserve l'ombre système malgré l'en-tête dessiné par nos soins.
            let margins = MARGINS {
                cyTopHeight: 1,
                ..Default::default()
            };
            let _ = DwmExtendFrameIntoClientArea(window, &margins);
            SetWindowPos(
                window,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )?;
        }
        Ok(app)
    }

    fn apply_theme(&mut self) {
        self.palette = if high_contrast() {
            Palette::high_contrast()
        } else {
            match self.config.theme {
                Theme::Dark => Palette::DARK,
                Theme::Light => Palette::LIGHT,
                Theme::Auto if system_is_light() => Palette::LIGHT,
                Theme::Auto => Palette::DARK,
            }
        };
        let dark = BOOL::from(self.palette.dark);
        let border = self.palette.border();
        // SAFETY : attributs DWM lus immédiatement.
        unsafe {
            for (attribute, value) in [
                (DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast()),
                (DWMWA_BORDER_COLOR, (&raw const border).cast()),
            ] {
                let _ = DwmSetWindowAttribute(self.window, attribute, value, 4);
            }
        }
        self.redraw();
    }

    fn redraw(&self) {
        // SAFETY : fenêtre détenue par l'application.
        let _ = unsafe { InvalidateRect(Some(self.window), None, false) };
    }

    fn scale(&self) -> f32 {
        // SAFETY : fenêtre détenue par l'application.
        unsafe { GetDpiForWindow(self.window).max(96) as f32 / 96.0 }
    }

    fn client(&self) -> (f32, f32) {
        let mut rect = RECT::default();
        // SAFETY : structure locale.
        let _ = unsafe { GetClientRect(self.window, &mut rect) };
        (rect.right as f32, rect.bottom as f32)
    }

    fn view(&self) -> Area {
        let (w, h) = self.client();
        let s = self.scale();
        area(0.0, HEADER * s, w, h - self.footer() * s)
    }

    /// Hauteur réservée en bas : avertissement d'extrait ou barre de lecture.
    fn footer(&self) -> f32 {
        match &self.content {
            Content::Media(_) => CONTROLS,
            _ if self.truncated => NOTICE,
            _ => 0.0,
        }
    }

    fn cell(&mut self) -> (f32, f32) {
        let scale = self.scale();
        self.painter.cell(scale).unwrap_or((8.0, 18.0))
    }

    // --- Événements et effets ------------------------------------------------

    fn drain(&mut self) {
        while let Ok(input) = self.inbox.try_recv() {
            match input {
                Input::Event(event) => {
                    // Un lecteur dont la réponse arrive trop tard s'arrête ici.
                    if let Event::Loaded { generation, .. } = &event {
                        self.arriving = self.sandbox.take(*generation);
                    }
                    self.handle(event);
                    self.arriving = None;
                }
                Input::Update(result, asked) => self.on_update(result, asked),
                Input::Words(path, page, words) => {
                    let wanted = self.current.as_ref() == Some(&(path, page));
                    if let Content::Bitmap(b) = &mut self.content {
                        if wanted && !words.is_empty() {
                            b.words = Some(PageText::new(words));
                            self.expose("");
                            self.redraw();
                        }
                    }
                }
                Input::Key(KeyAction::Close, _) => self.handle(Event::Close),
                Input::Key(_, at) => {
                    self.pressed_at = Some(at);
                    self.handle(Event::Toggle);
                }
            }
        }
    }

    fn handle(&mut self, event: Event) {
        for effect in self.session.apply(event) {
            match effect {
                Effect::Resolve {
                    generation,
                    opening,
                } => {
                    let _ = self.shell.send((generation, opening));
                }
                Effect::Cancel => self.cancel.cancel(),
                Effect::Load { request } => self.load(request),
                Effect::Present => self.present(),
                Effect::Hide => self.hide(),
                Effect::RestoreFocus(id) => self.restore_focus(id),
                Effect::ReplayKey => keyboard::replay(self.window),
            }
        }
        keyboard::set_preview_open(self.session.phase() != Phase::Closed);
    }

    fn load(&mut self, request: Request) {
        static RUNNING: AtomicUsize = AtomicUsize::new(0);
        self.cancel = CancelToken::default();
        let (cancel, engine) = (self.cancel.clone(), self.engine.clone());
        let events = self.outbox.clone();
        let generation = request.generation;
        // SAFETY : minuteurs de notre fenêtre.
        unsafe {
            let _ = KillTimer(Some(self.window), TIMER_PURGE);
            SetTimer(Some(self.window), TIMER_SLOW, SLOW_MS, None);
        }
        // Un partage réseau muet peut retenir un thread : en borner le nombre.
        if RUNNING.fetch_add(1, Ordering::Relaxed) >= MAX_LOADS {
            RUNNING.fetch_sub(1, Ordering::Relaxed);
            let result = Err(PreviewError::Other(
                tr(
                    "Trop de lectures en attente. Un disque ou un réseau ne répond plus.",
                    "Too many pending reads. A disk or network is not responding.",
                )
                .into(),
            ));
            let _ = events.send(Input::Event(Event::Loaded { generation, result }));
            wake();
            return;
        }
        std::thread::spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(|| engine.preview(&request, &cancel)))
                .unwrap_or_else(|_| Err(PreviewError::Corrupt("erreur interne".into())));
            RUNNING.fetch_sub(1, Ordering::Relaxed);
            let _ = events.send(Input::Event(Event::Loaded { generation, result }));
            wake();
        });
    }

    /// Reflète l'état de la session dans la fenêtre.
    fn present(&mut self) {
        // SAFETY : minuteur de notre fenêtre.
        let _ = unsafe { KillTimer(Some(self.window), TIMER_SLOW) };
        let Some(target) = self.session.target() else {
            return;
        };
        let (monitor, path, source) = (target.monitor, target.path.clone(), target.window);
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy();
        let name = rquicklook::text::display_name(&name);
        self.truncated = false;
        self.reading.cancel();
        let mut same_file = false;
        if self.session.phase() == Phase::Loading {
            // Une page ou une finesse en cours garde l'ancien rendu à l'écran.
            same_file = self.current.as_ref().is_some_and(|(p, _)| *p == path);
            if !same_file {
                self.drag = None;
                self.content = Content::Loading;
                self.current = None;
                self.header = Header {
                    title: name,
                    subtitle: tr("Chargement…", "Loading…").into(),
                    glyph: "\u{E8A5}",
                };
            }
        } else if let Some(shown) = self.session.shown() {
            match &shown.outcome {
                Ok(preview) => {
                    self.header = describe(preview);
                    self.truncated = preview.truncated;
                    let mut content = Content::new(preview, details(preview));
                    if let Some((_, page)) = self.current.as_ref().filter(|(p, _)| *p == path) {
                        same_file = true;
                        content.inherit(&self.content, *page == shown.page);
                    }
                    if let Some(player) = self.arriving.take() {
                        self.paused = false;
                        match (&mut content, &preview.payload) {
                            (Content::Bitmap(b), _) => b.animate(player),
                            (_, Payload::Media(media)) => {
                                player.send(Command::Volume(self.loudness()));
                                player.send(Command::Play);
                                let view = MediaView::new(player, media.clone());
                                content = Content::Media(Box::new(view));
                            }
                            _ => {}
                        }
                    }
                    let unread = matches!(&content, Content::Bitmap(b) if b.words.is_none());
                    if unread && preview.kind == Kind::Pdf {
                        // SAFETY : minuteur de notre fenêtre.
                        unsafe { SetTimer(Some(self.window), TIMER_WORDS, WORDS_MS, None) };
                    }
                    self.content = content;
                }
                Err(error) => {
                    self.content = Content::Failed(error.to_string());
                    self.header = Header {
                        title: name,
                        subtitle: tr("Aperçu impossible", "Preview unavailable").into(),
                        glyph: "\u{E7BA}",
                    };
                }
            }
            self.current = Some((path, shown.page));
        }
        self.show(monitor, source, same_file);
        self.announce();
    }

    fn show(&mut self, monitor: Monitor, source: WindowId, same_file: bool) {
        // SAFETY : opérations sur notre fenêtre.
        unsafe {
            let hidden = !IsWindowVisible(self.window).as_bool();
            if hidden {
                self.placed = false;
            }
            if !(self.placed || same_file) {
                let rect = self.wanted_rect(&monitor);
                // Masquée par DWM tant que son contenu n'est pas dessiné : pas d'éclair vide.
                if hidden {
                    self.cloak(true);
                }
                let flags = if self.once {
                    SWP_SHOWWINDOW
                } else {
                    SWP_SHOWWINDOW | SWP_NOACTIVATE
                };
                let after = if self.once { HWND_TOP } else { HWND_TOPMOST };
                // Deux appels : le premier peut changer d'écran, donc d'échelle.
                for _ in 0..2 {
                    let _ = SetWindowPos(
                        self.window,
                        Some(after),
                        rect.left,
                        rect.top,
                        rect.width(),
                        rect.height(),
                        flags,
                    );
                }
            }
            self.paint();
            if hidden {
                self.cloak(false);
                if self.once {
                    let _ = SetForegroundWindow(self.window);
                } else {
                    self.follow(source);
                    self.leave_taskbar();
                }
            }
        }
        self.trace();
    }

    fn wanted_rect(&mut self, monitor: &Monitor) -> Rect {
        let s = monitor.dpi as f32 / 96.0;
        let cell = self.painter.cell(s).unwrap_or((8.0, 18.0));
        let most = (
            monitor.work.width() as f32 * 0.85,
            monitor.work.height() as f32 * 0.85 - (HEADER + self.footer()) * s,
        );
        let (w, h) = self.content.wanted(s, cell, most);
        let notice = self.footer() * s;
        // Les commandes de page et de zoom doivent laisser place au titre.
        let narrowest = match &self.content {
            Content::Bitmap(b) if b.bitmap.pages > 1 => 680.0,
            Content::Media(_) => 600.0,
            _ => 480.0,
        };
        window_rect((w, h + HEADER * s + notice), (narrowest, 260.0), monitor)
    }

    fn cloak(&self, on: bool) {
        let value = BOOL::from(on);
        // SAFETY : attribut lu immédiatement.
        let _ = unsafe {
            DwmSetWindowAttribute(self.window, DWMWA_CLOAK, (&raw const value).cast(), 4)
        };
    }

    fn hide(&mut self) {
        // SAFETY : opérations sur notre fenêtre et nos abonnements.
        unsafe {
            let _ = ShowWindow(self.window, SW_HIDE);
            for hook in self.hooks.drain(..) {
                let _ = UnhookWinEvent(hook);
            }
            for timer in [
                TIMER_SLOW,
                TIMER_FOLLOW,
                TIMER_REFINE,
                TIMER_SCROLL,
                TIMER_COPIED,
                TIMER_WORDS,
            ] {
                let _ = KillTimer(Some(self.window), timer);
            }
            SetTimer(Some(self.window), TIMER_PURGE, PURGE_MS, None);
            if self.once {
                PostQuitMessage(0);
            }
        }
        self.reading.cancel();
        self.save_pending();
        SOURCE.store(0, Ordering::Relaxed);
        FOLLOWING.store(false, Ordering::Relaxed);
        self.content = Content::Empty;
        self.current = None;
        self.hover = None;
        self.focus = None;
        self.drag = None;
        self.double_click = None;
        self.copied = None;
        self.pressed_at = None;
        self.painter.release();
    }

    /// Longue inactivité : rendre au système cache, fabriques graphiques et tas.
    fn rest(&mut self) {
        self.engine.clear_cache();
        if let Ok(painter) = Painter::new(self.window) {
            self.painter = painter;
        }
        let info = HEAP_OPTIMIZE_RESOURCES_INFORMATION {
            Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION,
            Flags: 0,
        };
        // SAFETY : sans tas désigné, l'appel vise tous ceux du processus.
        let _ = unsafe {
            HeapSetInformation(
                None,
                HeapOptimizeResources,
                Some((&raw const info).cast()),
                size_of_val(&info),
            )
        };
    }

    fn restore_focus(&self, id: WindowId) {
        let source = HWND(id.0 as *mut _);
        // SAFETY : vérifications puis activation d'une fenêtre existante.
        unsafe {
            // Si l'aperçu n'a jamais pris le focus, l'Explorateur l'a toujours.
            if GetForegroundWindow() == self.window && IsWindow(Some(source)).as_bool() {
                let _ = SetForegroundWindow(source);
            }
        }
    }

    /// Un aperçu furtif n'a pas de bouton dans la barre des tâches, mais reste
    /// accessible au clavier par Alt+Tab.
    fn leave_taskbar(&self) {
        // SAFETY : COM est initialisé sur ce thread.
        unsafe {
            let bar: Result<ITaskbarList> =
                CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER);
            if let Ok(bar) = bar {
                let _ = bar.HrInit().and_then(|()| bar.DeleteTab(self.window));
            }
        }
    }

    /// S'abonne aux changements de sélection de l'Explorateur : aucune scrutation.
    fn follow(&mut self, source: WindowId) {
        SOURCE.store(source.0, Ordering::Relaxed);
        let mut process = 0;
        // SAFETY : la fonction de rappel est statique et ne fait que poster un message.
        unsafe {
            GetWindowThreadProcessId(HWND(source.0 as *mut _), Some(&mut process));
            for (first, last, process) in [
                (EVENT_OBJECT_FOCUS, EVENT_OBJECT_SELECTIONWITHIN, process),
                (EVENT_OBJECT_DESTROY, EVENT_OBJECT_DESTROY, process),
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, 0),
            ] {
                let hook = SetWinEventHook(
                    first,
                    last,
                    None,
                    Some(on_event),
                    process,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                );
                if !hook.is_invalid() {
                    self.hooks.push(hook);
                }
            }
        }
    }

    /// Reste au-dessus de l'Explorateur, mais passe derrière les autres applications.
    fn on_foreground(&mut self, window: HWND) {
        if self.once || self.session.phase() == Phase::Closed || window == self.window {
            return;
        }
        let explorer = explorer::is_explorer(window);
        let after = if explorer { HWND_TOPMOST } else { window };
        // SAFETY : change uniquement l'ordre d'empilement de notre fenêtre.
        let _ = unsafe {
            SetWindowPos(
                self.window,
                Some(after),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        };
        if explorer {
            self.handle(Event::SelectionChanged);
        }
    }

    fn trace(&mut self) {
        let Some(start) = self.pressed_at.take() else {
            return;
        };
        if self.session.phase() == Phase::Loading {
            self.pressed_at = Some(start);
            return;
        }
        // Durées seulement : ni nom ni chemin de fichier.
        if let Some(path) = &self.trace {
            use std::io::Write;
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
            {
                let _ = writeln!(file, "{:.1}", start.elapsed().as_secs_f64() * 1000.0);
            }
        }
    }

    fn announce(&self) {
        let title = format!("{} – {}", self.header.title, self.header.subtitle);
        // SAFETY : chaîne valide pendant l'appel.
        let _ = unsafe { SetWindowTextW(self.window, &wide(&title)) };
        let body: String = self.lines().join("\n").chars().take(4000).collect();
        self.expose(&format!(
            "{}. {}. {body}",
            self.header.title, self.header.subtitle
        ));
    }

    /// Met à jour ce que lit un lecteur d'écran, et annonce `said`.
    fn expose(&self, said: &str) {
        let title = format!("{}. {}", self.header.title, self.header.subtitle);
        accessibility::content(self.window, title, self.lines(), said);
    }

    /// Contenu sous forme de lignes de texte.
    fn lines(&self) -> Vec<String> {
        const WIDEST: usize = 2000;
        let most = accessibility::MAX_LINES;
        let short = |line: &str| line.chars().take(WIDEST).collect::<String>();
        let split = |text: &str| -> Vec<String> {
            let lines = text.lines().filter(|l| !l.trim().is_empty());
            lines.take(most).map(short).collect()
        };
        if let Content::Bitmap(b) = &self.content {
            return b.words.as_ref().map_or(Vec::new(), |w| split(&w.text()));
        }
        match self.session.shown().map(|s| &s.outcome) {
            _ if self.session.phase() == Phase::Loading => Vec::new(),
            Some(Ok(p)) => match &p.payload {
                Payload::Text(t) => split(&t.text),
                Payload::Info(i) => std::iter::once(i.message.clone())
                    .chain(
                        i.rows
                            .iter()
                            .map(|(name, value)| format!("{name} : {value}")),
                    )
                    .collect(),
                Payload::Listing(l) => {
                    let names = l.entries.iter().map(|e| e.name.clone());
                    names.take(most).collect()
                }
                Payload::Bitmap(_) | Payload::Media(_) => Vec::new(),
            },
            Some(Err(e)) => vec![e.to_string()],
            None => Vec::new(),
        }
    }

    /// Lit le texte de la page affichée, dans un autre thread et le processus isolé.
    fn read_words(&mut self) {
        let (Some((path, page)), Some(shown)) = (self.current.clone(), self.session.shown()) else {
            return;
        };
        self.reading = CancelToken::default();
        let (cancel, engine) = (self.reading.clone(), self.engine.clone());
        let events = self.outbox.clone();
        let request = Request {
            generation: shown.selection.generation,
            path,
            page,
            max_edge: 0,
            allow_download: false,
        };
        std::thread::spawn(move || {
            // Une page sans texte lisible garde simplement son comportement d'image.
            if let Ok(words) = engine.words(&request, &cancel) {
                if !cancel.is_cancelled() {
                    let _ = events.send(Input::Words(request.path, page, words));
                    wake();
                }
            }
        });
    }

    // --- Commandes -----------------------------------------------------------

    fn act(&mut self, action: Action) {
        let view = self.view();
        match action {
            Action::Close => self.handle(Event::Close),
            Action::Theme => {
                self.config.theme = if self.palette.dark {
                    Theme::Light
                } else {
                    Theme::Dark
                };
                self.save_config();
                self.apply_theme();
            }
            Action::Wrap => {
                self.config.wrap = !self.config.wrap;
                self.save_config();
            }
            Action::Copy => self.copy(),
            Action::Find => {
                if let Content::Text(t) = &mut self.content {
                    if t.search.is_none() {
                        t.open_search();
                        accessibility::notify(self.window, tr("Rechercher", "Search"));
                    }
                    t.replace_query = true;
                }
            }
            Action::FindPrevious | Action::FindNext => {
                if let Content::Text(t) = &mut self.content {
                    t.step_search(action == Action::FindNext);
                }
                self.announce_search();
            }
            Action::FindClose => {
                if let Content::Text(t) = &mut self.content {
                    t.search = None;
                }
                self.focus = None;
            }
            Action::ZoomIn => self.zoom(1.25, (0.0, 0.0)),
            Action::ZoomOut => self.zoom(0.8, (0.0, 0.0)),
            Action::Rotate => {
                if let Content::Bitmap(b) = &mut self.content {
                    b.viewport.rotate();
                    b.pan((0.0, 0.0), view);
                    self.schedule_refine();
                }
            }
            Action::PreviousPage | Action::NextPage => {
                if let Content::Bitmap(b) = &self.content {
                    let (page, last) = (b.bitmap.page, b.bitmap.pages - 1);
                    let wanted = if action == Action::NextPage {
                        (page + 1).min(last)
                    } else {
                        page.saturating_sub(1)
                    };
                    if wanted != page {
                        self.handle(Event::ShowPage(wanted));
                    }
                }
            }
            Action::Download => self.handle(Event::AllowDownload),
            Action::Play => {
                if let Content::Media(v) = &self.content {
                    let state = v.player.state();
                    let resume = state.paused || state.ended;
                    v.player.send(if resume {
                        Command::Play
                    } else {
                        Command::Pause
                    });
                    let said = if resume {
                        tr("Lecture", "Playing")
                    } else {
                        tr("Pause", "Paused")
                    };
                    accessibility::notify(self.window, said);
                }
            }
            Action::Mute => {
                // Rétablir un son réglé à zéro n'aurait aucun effet audible.
                let volume = match self.config.volume {
                    0 if !self.audible() => 50,
                    volume => volume,
                };
                self.set_volume(volume, !self.audible());
            }
            Action::Speed | Action::Faster | Action::Slower => {
                if let Content::Media(v) = &mut self.content {
                    v.change_rate(action != Action::Slower, action == Action::Speed);
                    accessibility::notify(self.window, rate_label(v.rate));
                }
            }
            Action::Captions => {
                self.captions = !self.captions;
                let said = if self.captions {
                    tr("Sous-titres affichés", "Subtitles shown")
                } else {
                    tr("Sous-titres masqués", "Subtitles hidden")
                };
                accessibility::notify(self.window, said);
            }
        }
        self.redraw();
    }

    fn audible(&self) -> bool {
        self.config.sound && self.config.volume > 0
    }

    /// Volume transmis au lecteur, de 0 à 1.
    fn loudness(&self) -> f64 {
        if self.config.sound {
            f64::from(self.config.volume) / 100.0
        } else {
            0.0
        }
    }

    fn set_volume(&mut self, volume: u32, sound: bool) {
        self.config.volume = volume.min(100);
        self.config.sound = sound;
        self.unsaved = true;
        // SAFETY : minuteur de notre fenêtre.
        unsafe { SetTimer(Some(self.window), TIMER_SAVE, SAVE_MS, None) };
        if let Content::Media(v) = &self.content {
            v.player.send(Command::Volume(self.loudness()));
        }
        self.redraw();
    }

    /// Monte ou baisse le son d'un pas, et le rétablit s'il était coupé.
    fn turn_volume(&mut self, by: i32) {
        let volume = self.config.volume.saturating_add_signed(by);
        self.set_volume(volume, by > 0 || self.config.sound);
    }

    fn save_pending(&mut self) {
        if std::mem::take(&mut self.unsaved) {
            self.save_config();
        }
    }

    /// Cherche une nouvelle version sans bloquer l'interface.
    fn check_update(&self, asked: bool) {
        // SAFETY : minuteur de notre fenêtre.
        unsafe { SetTimer(Some(self.window), TIMER_CHECK, CHECK_MS, None) };
        let automatic = self.config.updates == Updates::Auto;
        if !asked && (self.config.updates == Updates::Off || install::is_test()) {
            return;
        }
        let events = self.outbox.clone();
        std::thread::spawn(move || {
            let result = update::check(automatic || asked, asked);
            let _ = events.send(Input::Update(result, asked));
            wake();
        });
    }

    fn on_update(&mut self, result: std::io::Result<Found>, asked: bool) {
        let text = match result {
            // Réglage coupé pendant le téléchargement.
            Ok(Found::Ready(..)) if !asked && self.config.updates != Updates::Auto => return,
            Ok(Found::Ready(setup, version)) => {
                self.update = Some((setup, version));
                self.install_update();
                return;
            }
            Ok(Found::Available(version)) => {
                if asked {
                    update::open_page();
                }
                format!(
                    "{}{version}",
                    tr("Nouvelle version disponible : ", "New version available: ")
                )
            }
            // Une vérification de fond sans résultat ne dérange personne.
            _ if !asked => return,
            Ok(Found::UpToDate) => format!(
                "{} ({})",
                tr("RQuickLook est à jour", "RQuickLook is up to date"),
                Version::current()
            ),
            Err(e) => format!("{}{e}", tr("Mise à jour impossible : ", "Update failed: ")),
        };
        tray::notify(self.window, &text);
    }

    /// Installe la mise à jour prête, ou attend la fermeture de l'aperçu.
    fn install_update(&mut self) {
        if self.session.phase() != Phase::Closed {
            // SAFETY : minuteur de notre fenêtre.
            unsafe { SetTimer(Some(self.window), TIMER_INSTALL, INSTALL_MS, None) };
            return;
        }
        if let Some((setup, version)) = self.update.take() {
            if let Err(e) = update::launch(&setup, version) {
                self.on_update(Err(e), true);
            }
        }
    }

    /// Nouvelle image, ou arrêt du lecteur.
    fn on_media(&mut self) {
        if let Content::Bitmap(b) = &mut self.content {
            b.refresh();
            self.redraw();
            return;
        }
        let Content::Media(v) = &mut self.content else {
            return;
        };
        if v.player.is_closed() {
            self.content = Content::Failed(
                tr(
                    "La lecture de ce fichier s’est interrompue.",
                    "Playback of this file stopped.",
                )
                .into(),
            );
            self.drag = None;
        } else {
            v.refresh();
        }
        self.redraw();
    }

    /// Piste de la barre de lecture.
    fn track(&self) -> Option<Area> {
        let Content::Media(v) = &self.content else {
            return None;
        };
        let s = self.scale();
        let (w, h) = self.client();
        let time = Self::time_width(v.player.state().duration) * s;
        // Vitesse, puis sous-titres et son s'il y en a : voir `arrange`.
        let captions = if v.media.cues.is_empty() { 0.0 } else { 38.0 };
        let sound = if v.player.state().audio { 126.0 } else { 0.0 };
        let left = 52.0 * s + time;
        let right = w - (52.0 + captions + sound) * s - time;
        (right > left).then(|| area(left, h - CONTROLS * s, right, h))
    }

    /// Piste du volume, à droite de la barre de lecture.
    fn volume_track(&self) -> Option<Area> {
        let sound = matches!(&self.content, Content::Media(v) if v.player.state().audio);
        let s = self.scale();
        let (w, h) = self.client();
        sound.then(|| area(w - 90.0 * s, h - CONTROLS * s, w - 18.0 * s, h))
    }

    fn drag_volume(&mut self, x: f32) {
        if let Some(track) = self.volume_track() {
            let share = (x - track.left) / (track.right - track.left);
            self.set_volume((share.clamp(0.0, 1.0) * 100.0).round() as u32, true);
        }
    }

    /// Place d'une durée écrite, marges comprises.
    fn time_width(duration: f64) -> f32 {
        14.0 + 7.5 * clock(duration).len() as f32
    }

    fn seek_to(&mut self, x: f32) {
        let track = self.track();
        if let (Content::Media(v), Some(track)) = (&mut self.content, track) {
            let share = (x - track.left) / (track.right - track.left);
            let duration = v.player.state().duration;
            v.seek(f64::from(share.clamp(0.0, 1.0)) * duration);
            self.redraw();
        }
    }

    fn search(&self) -> Option<&Search> {
        match &self.content {
            Content::Text(t) => t.search.as_ref(),
            _ => None,
        }
    }

    fn announce_search(&self) {
        if let Some(search) = self.search() {
            accessibility::notify(self.window, &search.label());
        }
    }

    /// Texte tapé dans la barre de recherche.
    fn type_query(&mut self, c: char) {
        let replace = matches!(&self.content, Content::Text(t) if t.replace_query);
        let mut query = match self.search() {
            Some(search) if !replace => search.query().to_string(),
            _ => String::new(),
        };
        match c {
            '\u{8}' => {
                query.pop();
            }
            // Ctrl + Retour arrière : effacer le dernier mot.
            '\u{7F}' => {
                let kept = query.trim_end().rfind(' ').map_or(0, |i| i + 1);
                query.truncate(kept);
            }
            c if c.is_control() || query.chars().count() >= MAX_QUERY => return,
            c => query.push(c),
        }
        self.focus = None;
        if let Content::Text(t) = &mut self.content {
            t.search_for(query);
        }
        self.announce_search();
        self.redraw();
    }

    /// Barre de recherche, sous l'en-tête à droite.
    fn find_bar(&self) -> Option<Area> {
        self.search()?;
        let s = self.scale();
        let (width, _) = self.client();
        let right = width - 18.0 * s;
        let top = (HEADER + 8.0) * s;
        Some(area(
            (right - 380.0 * s).max(8.0 * s),
            top,
            right,
            top + 44.0 * s,
        ))
    }

    fn copy(&mut self) {
        let text = match &self.content {
            Content::Text(t) => t.to_copy(),
            Content::Bitmap(b) => match &b.words {
                Some(words) => &words.to_copy(),
                None => return,
            },
            _ => return,
        };
        let done = clipboard::copy(self.window, text).is_ok();
        self.copied = Some(done);
        accessibility::notify(
            self.window,
            if done {
                tr("Texte copié", "Text copied")
            } else {
                tr("Copie impossible", "Copy failed")
            },
        );
        // SAFETY : minuteur de notre fenêtre.
        unsafe { SetTimer(Some(self.window), TIMER_COPIED, COPIED_MS, None) };
        self.redraw();
    }

    fn save_config(&self) {
        // Un disque plein ou protégé ne doit pas empêcher de changer de thème.
        let _ = self.config.save(&self.config_path);
    }

    fn zoom(&mut self, factor: f32, anchor: (f32, f32)) {
        let view = self.view();
        if let Content::Bitmap(b) = &mut self.content {
            b.zoom(factor, anchor, view);
            self.schedule_refine();
            self.redraw();
        }
    }

    /// Redemande des pixels une fois le zoom stabilisé.
    fn schedule_refine(&self) {
        // SAFETY : minuteur de notre fenêtre.
        unsafe { SetTimer(Some(self.window), TIMER_REFINE, 180, None) };
    }

    /// Les fiches déjà préparées gardent leur langue : fermer l'aperçu et vider le cache.
    fn apply_language(&mut self) {
        let wanted = install::language(&self.config);
        if wanted != lang::get() {
            lang::set(wanted);
            self.handle(Event::Close);
            self.engine.clear_cache();
        }
    }

    pub fn tray_command(&mut self, command: tray::Command) {
        match command {
            tray::Command::Pause => keyboard::set_enabled(!keyboard::is_enabled()),
            tray::Command::ThemeAuto => {
                self.config.theme = Theme::Auto;
                self.save_config();
                self.apply_theme();
            }
            tray::Command::Language => {
                self.config.language = match lang::get() {
                    Lang::French => Language::English,
                    Lang::English => Language::French,
                };
                // Avant d'écrire : les commentaires du fichier suivent la langue.
                self.apply_language();
                self.save_config();
            }
            tray::Command::EditConfig => {
                if !self.config_path.exists() {
                    self.save_config();
                }
                let _ = std::process::Command::new("notepad.exe")
                    .arg(&self.config_path)
                    .spawn();
            }
            tray::Command::ReloadConfig => {
                let (config, warnings) = Config::load(&self.config_path);
                keyboard::set_shortcut(config.shortcut);
                self.engine.set_excluded(config.excluded.clone());
                self.config = config;
                self.apply_language();
                self.apply_theme();
                let text = if warnings.is_empty() {
                    tr("Configuration rechargée.", "Configuration reloaded.").to_string()
                } else {
                    warnings.join("\n")
                };
                tray::notify(self.window, &text);
            }
            tray::Command::AutoUpdate => {
                self.config.updates = match self.config.updates {
                    Updates::Auto => Updates::Off,
                    _ => Updates::Auto,
                };
                self.save_config();
            }
            tray::Command::CheckUpdate => self.check_update(true),
            tray::Command::Autostart => {
                let wanted = !install::autostart();
                if let Err(e) = install::set_autostart(wanted) {
                    tray::notify(
                        self.window,
                        &format!(
                            "{}{e}",
                            tr("Démarrage non modifié : ", "Startup not changed: ")
                        ),
                    );
                }
            }
            // SAFETY : termine la boucle de messages de ce thread.
            tray::Command::Quit => unsafe { PostQuitMessage(0) },
        }
    }

    // --- Clavier et souris ---------------------------------------------------

    fn key(&mut self, key: VIRTUAL_KEY) -> bool {
        // SAFETY : lecture de l'état des modificateurs pour le message courant.
        let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(i32::from(k.0)) < 0 };
        let pressed = Shortcut {
            key: key.0,
            ctrl: down(VK_CONTROL),
            alt: down(VK_MENU),
            shift: down(VK_SHIFT),
        };
        if key == VK_TAB {
            self.cycle_focus(pressed.shift);
            return true;
        }
        let text = matches!(self.content, Content::Text(_));
        if text && (key == VK_F3 || key == VK_F && pressed.ctrl && !pressed.alt) {
            let step = if pressed.shift {
                Action::FindPrevious
            } else {
                Action::FindNext
            };
            let open = self.search().is_some() && key == VK_F3;
            self.act(if open { step } else { Action::Find });
            return true;
        }
        if self.search().is_some() && self.focus.is_none() {
            match key {
                VK_ESCAPE => {
                    self.act(Action::FindClose);
                    return true;
                }
                VK_RETURN => {
                    self.act(if pressed.shift {
                        Action::FindPrevious
                    } else {
                        Action::FindNext
                    });
                    return true;
                }
                // Ces touches écrivent dans la barre : voir `character`.
                VK_SPACE => return true,
                _ => {}
            }
        }
        if matches!(key, VK_RETURN | VK_SPACE) {
            if let Some(action) = self.focus {
                self.act(action);
                return true;
            }
            if key == VK_RETURN {
                if matches!(self.content, Content::Media(_)) {
                    self.act(Action::Play);
                }
                self.toggle_animation();
                if matches!(&self.content, Content::Info(i) if i.download) {
                    self.act(Action::Download);
                }
                return true;
            }
        }
        if key == VK_ESCAPE || key == VK_SPACE || pressed == self.config.shortcut {
            self.act(Action::Close);
            return true;
        }
        if pressed.ctrl && !pressed.alt && !pressed.shift {
            match (&mut self.content, key) {
                (Content::Text(t), VK_A) => {
                    t.mark_all();
                    self.redraw();
                    return true;
                }
                (Content::Text(_) | Content::Bitmap(_), VK_C | VK_INSERT) => {
                    self.copy();
                    return true;
                }
                (Content::Bitmap(b), VK_A) => {
                    if let Some(words) = &mut b.words {
                        words.pick_all();
                        self.redraw();
                    }
                    return true;
                }
                _ => {}
            }
        }
        let (view, cell, scale) = (self.view(), self.cell(), self.scale());
        if pressed.shift && !pressed.alt && self.extend_by_key(key, pressed.ctrl) {
            return true;
        }
        if let Content::Bitmap(b) = &mut self.content {
            let step = 60.0 * scale;
            let zoomed = b.viewport.zoom > 1.0;
            match key {
                VK_NEXT => self.act(Action::NextPage),
                VK_PRIOR => self.act(Action::PreviousPage),
                VK_RIGHT if !zoomed => self.act(Action::NextPage),
                VK_LEFT if !zoomed => self.act(Action::PreviousPage),
                VK_RIGHT => b.pan((-step, 0.0), view),
                VK_LEFT => b.pan((step, 0.0), view),
                VK_DOWN => b.pan((0.0, -step), view),
                VK_UP => b.pan((0.0, step), view),
                _ => return false,
            }
            self.redraw();
            return true;
        }
        if let Content::Media(v) = &mut self.content {
            let to = match key {
                VK_RIGHT => v.position() + JUMP,
                VK_LEFT => v.position() - JUMP,
                VK_HOME => 0.0,
                VK_UP | VK_DOWN => {
                    self.turn_volume(if key == VK_UP { 5 } else { -5 });
                    return true;
                }
                VK_MEDIA_PLAY_PAUSE => {
                    self.act(Action::Play);
                    return true;
                }
                _ => return false,
            };
            v.seek(to);
            self.redraw();
            return true;
        }
        let page = self.content.page_rows(view, cell, scale);
        let rows = match key {
            VK_DOWN => 1.0,
            VK_UP => -1.0,
            VK_NEXT => page,
            VK_PRIOR => -page,
            VK_HOME => f32::NEG_INFINITY,
            VK_END => f32::MAX,
            VK_RIGHT | VK_LEFT => {
                let columns = if key == VK_RIGHT { 8.0 } else { -8.0 };
                if !self.config.wrap && self.content.shift_by(columns) {
                    self.redraw();
                }
                return true;
            }
            _ => return false,
        };
        if self.content.scroll_by(rows, view, cell, scale) {
            self.redraw();
        }
        true
    }

    /// Maj + flèches, Origine, Fin ou page : étend la sélection du texte.
    fn extend_by_key(&mut self, key: VIRTUAL_KEY, ctrl: bool) -> bool {
        let (view, cell, scale) = (self.view(), self.cell(), self.scale());
        let page = self.content.page_rows(view, cell, scale) as isize;
        let Content::Text(t) = &mut self.content else {
            return false;
        };
        let across = if ctrl { Step::Word } else { Step::Char };
        let edge = if ctrl { Step::Text } else { Step::Line };
        match key {
            VK_RIGHT | VK_LEFT => t.step_mark(across, key == VK_RIGHT),
            VK_HOME | VK_END => t.step_mark(edge, key == VK_END),
            VK_DOWN => t.move_mark_rows(1),
            VK_UP => t.move_mark_rows(-1),
            VK_NEXT => t.move_mark_rows(page),
            VK_PRIOR => t.move_mark_rows(-page),
            _ => return false,
        }
        accessibility::selected(self.window, t.marked());
        self.redraw();
        true
    }

    fn toggle_animation(&mut self) {
        if let Content::Bitmap(b) = &mut self.content {
            if let Some(resumed) = b.toggle(&mut self.paused) {
                let said = if resumed {
                    tr("Lecture", "Playing")
                } else {
                    tr("Pause", "Paused")
                };
                accessibility::notify(self.window, said);
            }
        }
    }

    /// Commandes désignées par leur caractère, donc indépendantes de la disposition.
    fn character(&mut self, c: char) {
        if self.search().is_some() {
            // Espace vient d'actionner le bouton choisi avec Tab.
            if !(c == ' ' && self.focus.is_some()) {
                self.type_query(c);
            }
            return;
        }
        let bitmap = matches!(self.content, Content::Bitmap(_));
        match c.to_ascii_lowercase() {
            '+' | '=' if bitmap => self.act(Action::ZoomIn),
            '-' if bitmap => self.act(Action::ZoomOut),
            '0' if bitmap => self.zoom(0.0, (0.0, 0.0)),
            'r' if bitmap => self.act(Action::Rotate),
            'w' if matches!(self.content, Content::Text(_)) => self.act(Action::Wrap),
            'k' if matches!(self.content, Content::Media(_)) => self.act(Action::Play),
            'm' if matches!(self.content, Content::Media(_)) => self.act(Action::Mute),
            '>' if matches!(self.content, Content::Media(_)) => self.act(Action::Faster),
            '<' if matches!(self.content, Content::Media(_)) => self.act(Action::Slower),
            's' if matches!(&self.content, Content::Media(v) if !v.media.cues.is_empty()) => {
                self.act(Action::Captions);
            }
            'k' if bitmap => self.toggle_animation(),
            't' => self.act(Action::Theme),
            _ => {}
        }
    }

    fn cycle_focus(&mut self, back: bool) {
        let actions: Vec<_> = self
            .buttons
            .iter()
            .filter(|b| b.enabled)
            .map(|b| b.action)
            .collect();
        if actions.is_empty() {
            return;
        }
        let count = actions.len();
        let at = self
            .focus
            .and_then(|f| actions.iter().position(|a| *a == f));
        let next = match (at, back) {
            (None, false) => 0,
            (None, true) => count - 1,
            (Some(i), false) => (i + 1) % count,
            (Some(i), true) => (i + count - 1) % count,
        };
        // Annoncé au prochain dessin, avec les autres commandes.
        self.focus = Some(actions[next]);
        self.redraw();
    }

    fn button_at(&self, x: f32, y: f32) -> Option<Action> {
        self.buttons
            .iter()
            .find(|b| b.enabled && inside(&b.rect, x, y))
            .map(|b| b.action)
    }

    fn mouse_move(&mut self, x: f32, y: f32) {
        let (view, cell, scale) = (self.view(), self.cell(), self.scale());
        match self.drag {
            Some(Drag::Scroll(grip)) => {
                if let Some(bar) = self.content.scrollbar(view, cell, scale) {
                    let free =
                        (bar.track.bottom - bar.track.top) - (bar.thumb.bottom - bar.thumb.top);
                    let position = (y - grip - bar.track.top) / free.max(1.0) * bar.max;
                    self.content.scroll_to(position, view, cell, scale);
                    self.redraw();
                }
            }
            Some(Drag::Pan(last)) => {
                if let Content::Bitmap(b) = &mut self.content {
                    b.pan((x - last.0, y - last.1), view);
                }
                self.drag = Some(Drag::Pan((x, y)));
                self.redraw();
            }
            Some(Drag::Seek) => self.seek_to(x),
            Some(Drag::Volume) => self.drag_volume(x),
            Some(Drag::Words) => {
                if let Content::Bitmap(b) = &mut self.content {
                    b.extend_words(view, x, y);
                    self.redraw();
                }
            }
            Some(Drag::Select(_)) => {
                self.drag = Some(Drag::Select((x, y)));
                self.extend_selection();
            }
            None => {
                let hover = self.button_at(x, y);
                if hover != self.hover {
                    self.hover = hover;
                    self.redraw();
                }
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.window,
                    dwHoverTime: 0,
                };
                // SAFETY : structure locale.
                let _ = unsafe { TrackMouseEvent(&mut track) };
            }
        }
    }

    /// Suit la souris ; au-delà d'un bord, fait défiler tant que le bouton est tenu.
    fn extend_selection(&mut self) {
        let Some(Drag::Select((x, y))) = self.drag else {
            return;
        };
        let (view, cell, scale) = (self.view(), self.cell(), self.scale());
        let beyond = |v: f32, low: f32, high: f32| (v - v.clamp(low, high)) / cell.1;
        let rows = beyond(y, view.top, view.bottom).clamp(-6.0, 6.0);
        let columns = beyond(x, view.left, view.right).clamp(-6.0, 6.0);
        let mut moved = rows != 0.0 && self.content.scroll_by(rows, view, cell, scale);
        if columns != 0.0 && !self.config.wrap {
            moved |= self.content.shift_by(columns);
        }
        if let Content::Text(t) = &mut self.content {
            let at = (x, y.clamp(view.top, view.bottom - 1.0));
            t.extend_mark(&mut self.painter, at, scale);
        }
        if moved {
            // SAFETY : minuteur de notre fenêtre.
            unsafe { SetTimer(Some(self.window), TIMER_SCROLL, SCROLL_MS, None) };
        }
        self.redraw();
    }

    /// Clic simple, double ou triple dans le texte.
    fn click_unit(&mut self, x: f32, y: f32, double: bool) -> Unit {
        if double {
            self.double_click = Some((Instant::now(), (x, y)));
            return Unit::Word;
        }
        // SAFETY : lecture d'un réglage système.
        let delay = u128::from(unsafe { GetDoubleClickTime() });
        let near = 4.0 * self.scale();
        match self.double_click.take() {
            Some((at, p))
                if at.elapsed().as_millis() <= delay
                    && (p.0 - x).abs() <= near
                    && (p.1 - y).abs() <= near =>
            {
                Unit::Line
            }
            _ => Unit::Char,
        }
    }

    /// Commence une sélection dans un document ; faux s'il n'y a pas de mot sous la souris.
    fn begin_words(&mut self, x: f32, y: f32) -> bool {
        let view = self.view();
        match &mut self.content {
            Content::Bitmap(b) if inside(&view, x, y) => b.begin_words(view, x, y),
            _ => false,
        }
    }

    fn over_text(&self, x: f32, y: f32) -> bool {
        let mut text = self.view();
        if let Content::Bitmap(b) = &self.content {
            return inside(&text, x, y) && b.over_word(text, x, y);
        }
        text.right -= 12.0 * self.scale();
        matches!(self.content, Content::Text(_))
            && inside(&text, x, y)
            && self.button_at(x, y).is_none()
            && !self.find_bar().is_some_and(|bar| inside(&bar, x, y))
    }

    fn mouse_down(&mut self, x: f32, y: f32, double: bool, shift: bool) {
        self.focus = None;
        if let Some(action) = self.button_at(x, y) {
            self.act(action);
            return;
        }
        let (view, cell, scale) = (self.view(), self.cell(), self.scale());
        let bar = self.content.scrollbar(view, cell, scale);
        if let Some(bar) = bar.filter(|b| inside(&b.track, x, y)) {
            let grip = if inside(&bar.thumb, x, y) {
                y - bar.thumb.top
            } else {
                (bar.thumb.bottom - bar.thumb.top) / 2.0
            };
            self.drag = Some(Drag::Scroll(grip));
            self.mouse_move(x, y);
        } else if self.begin_words(x, y) {
            self.drag = Some(Drag::Words);
            self.redraw();
        } else if self.over_text(x, y) {
            let unit = self.click_unit(x, y, double);
            if let Content::Text(t) = &mut self.content {
                if shift {
                    t.extend_mark(&mut self.painter, (x, y), scale);
                } else {
                    t.begin_mark(&mut self.painter, (x, y), scale, unit);
                }
            }
            self.drag = Some(Drag::Select((x, y)));
            self.redraw();
        } else if self.track().is_some_and(|t| inside(&t, x, y)) {
            self.drag = Some(Drag::Seek);
            self.seek_to(x);
        } else if self.volume_track().is_some_and(|t| inside(&t, x, y)) {
            self.drag = Some(Drag::Volume);
            self.drag_volume(x);
        } else if matches!(self.content, Content::Media(_)) && inside(&view, x, y) {
            self.act(Action::Play);
        } else if matches!(self.content, Content::Bitmap(_)) && inside(&view, x, y) {
            self.drag = Some(Drag::Pan((x, y)));
            // `begin_words` vient d'effacer la sélection.
            self.redraw();
        }
        if self.drag.is_some() {
            // SAFETY : capture libérée au relâchement du bouton.
            unsafe { SetCapture(self.window) };
        }
    }

    fn wheel(&mut self, notches: f32, x: f32, y: f32, flags: u32) {
        let (view, cell, scale) = (self.view(), self.cell(), self.scale());
        let ctrl = flags & MK_CONTROL.0 != 0;
        let shift = flags & MK_SHIFT.0 != 0;
        if matches!(self.content, Content::Media(_)) {
            self.turn_volume((notches * 5.0).round() as i32);
            return;
        }
        if let Content::Bitmap(b) = &mut self.content {
            let document = b.bitmap.pages > 1;
            if ctrl || !document {
                let anchor = (
                    x - (view.left + view.right) / 2.0,
                    y - (view.top + view.bottom) / 2.0,
                );
                self.zoom(1.2f32.powf(notches), anchor);
            } else if b.viewport.zoom > 1.0 {
                b.pan((0.0, notches * 90.0 * scale), view);
                self.redraw();
            } else if notches.abs() >= 1.0 {
                self.act(if notches < 0.0 {
                    Action::NextPage
                } else {
                    Action::PreviousPage
                });
            }
            return;
        }
        let moved = if shift && !self.config.wrap {
            self.content.shift_by(-notches * 8.0)
        } else {
            let mut lines = 3u32;
            // SAFETY : lit un réglage système dans une variable locale.
            let _ = unsafe {
                SystemParametersInfoW(
                    SPI_GETWHEELSCROLLLINES,
                    0,
                    Some((&raw mut lines).cast()),
                    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                )
            };
            let page = self.content.page_rows(view, cell, scale);
            let rows = (lines as f32).min(page);
            self.content.scroll_by(-notches * rows, view, cell, scale)
        };
        if moved {
            self.redraw();
        }
    }

    /// Zones de redimensionnement et de déplacement d'une fenêtre sans barre de titre.
    fn hit_test(&self, x: f32, y: f32) -> u32 {
        let (w, h) = self.client();
        let s = self.scale();
        let edge = 6.0 * s;
        // SAFETY : lecture de l'état de notre fenêtre.
        if !unsafe { IsZoomed(self.window) }.as_bool() {
            let horizontal = if x < edge {
                1
            } else if x >= w - edge {
                2
            } else {
                0
            };
            let vertical = if y < edge {
                3
            } else if y >= h - edge {
                6
            } else {
                0
            };
            // HTLEFT = 10, HTRIGHT = 11, HTTOP = 12 … HTBOTTOMRIGHT = 17.
            if horizontal + vertical > 0 {
                return 9 + horizontal + vertical;
            }
        }
        if y < HEADER * s && self.button_at(x, y).is_none() {
            HTCAPTION
        } else {
            HTCLIENT
        }
    }

    // --- Dessin --------------------------------------------------------------

    /// Boutons de l'en-tête, de droite à gauche, puis bouton central éventuel.
    fn arrange(&mut self) -> Option<(Area, String)> {
        let s = self.scale();
        let (width, _) = self.client();
        let mut x = width - 10.0 * s;
        let mut buttons = Vec::new();
        let mut add = |action, glyph, label, enabled| {
            let size = 36.0 * s;
            let top = (HEADER * s - size) / 2.0;
            buttons.push(Button {
                action,
                rect: area(x - size, top, x, top + size),
                glyph,
                label,
                enabled,
            });
            x -= size + 2.0 * s;
            x
        };
        add(
            Action::Close,
            "\u{E8BB}",
            tr("Fermer (Échap)", "Close (Esc)"),
            true,
        );
        add(
            Action::Theme,
            "\u{E793}",
            tr("Changer de thème (T)", "Change theme (T)"),
            true,
        );
        let mut pages = None;
        let copy = || match self.copied {
            None => ("\u{E8C8}", tr("Copier (Ctrl+C)", "Copy (Ctrl+C)")),
            Some(true) => ("\u{E73E}", tr("Copié", "Copied")),
            Some(false) => (
                "\u{E7BA}",
                tr(
                    "Copie impossible : presse-papiers occupé",
                    "Copy failed: clipboard is busy",
                ),
            ),
        };
        match &self.content {
            Content::Text(_) => {
                add(
                    Action::Wrap,
                    "\u{E751}",
                    tr("Retour à la ligne (W)", "Wrap lines (W)"),
                    true,
                );
                let (glyph, label) = copy();
                add(Action::Copy, glyph, label, true);
                add(
                    Action::Find,
                    "\u{E721}",
                    tr("Rechercher (Ctrl+F)", "Search (Ctrl+F)"),
                    true,
                );
            }
            Content::Bitmap(b) => {
                if b.words.is_some() {
                    let (glyph, label) = copy();
                    add(Action::Copy, glyph, label, true);
                }
                add(
                    Action::Rotate,
                    "\u{E7AD}",
                    tr("Pivoter (R)", "Rotate (R)"),
                    true,
                );
                let max = rquicklook::layout::Viewport::MAX_ZOOM;
                let zoom = b.viewport.zoom;
                add(
                    Action::ZoomIn,
                    "\u{E8A3}",
                    tr("Agrandir (+)", "Zoom in (+)"),
                    zoom < max,
                );
                let left = add(
                    Action::ZoomOut,
                    "\u{E71F}",
                    tr("Réduire (-)", "Zoom out (-)"),
                    zoom > 1.0,
                );
                let (page, count) = (b.bitmap.page, b.bitmap.pages);
                if count > 1 {
                    add(
                        Action::NextPage,
                        "\u{E76C}",
                        tr("Page suivante (→)", "Next page (→)"),
                        page + 1 < count,
                    );
                    let text = format!("{} / {count}", page + 1);
                    let room = (16.0 + 8.0 * text.len() as f32) * s;
                    // Le numéro occupe la place entre les deux flèches.
                    let right = left - 38.0 * s;
                    pages = Some((area(right - room, 0.0, right, HEADER * s), text));
                }
            }
            _ => {}
        }
        if let Some((label, _)) = &pages {
            let size = 36.0 * s;
            let top = (HEADER * s - size) / 2.0;
            buttons.push(Button {
                action: Action::PreviousPage,
                rect: area(label.left - size, top, label.left, top + size),
                glyph: "\u{E76B}",
                label: tr("Page précédente (←)", "Previous page (←)"),
                enabled: matches!(&self.content, Content::Bitmap(b) if b.bitmap.page > 0),
            });
        }
        // Ordre de tabulation : de gauche à droite.
        buttons.reverse();
        if matches!(&self.content, Content::Info(i) if i.download) {
            let view = self.view();
            let middle = view.right / 2.0;
            buttons.insert(
                0,
                Button {
                    action: Action::Download,
                    rect: area(
                        middle - 120.0 * s,
                        view.bottom - 56.0 * s,
                        middle + 120.0 * s,
                        view.bottom - 18.0 * s,
                    ),
                    glyph: "",
                    label: tr("Télécharger et afficher", "Download and show"),
                    enabled: true,
                },
            );
        }
        if let Some(bar) = self.find_bar() {
            let any = self.search().is_some_and(|s| !s.hits().is_empty());
            let size = 32.0 * s;
            let top = (bar.top + bar.bottom - size) / 2.0;
            for (place, action, glyph, label, enabled) in [
                (
                    3.0,
                    Action::FindPrevious,
                    "\u{E70E}",
                    tr("Précédent (Maj+F3)", "Previous (Shift+F3)"),
                    any,
                ),
                (
                    2.0,
                    Action::FindNext,
                    "\u{E70D}",
                    tr("Suivant (F3)", "Next (F3)"),
                    any,
                ),
                (
                    1.0,
                    Action::FindClose,
                    "\u{E8BB}",
                    tr("Fermer la recherche (Échap)", "Close search (Esc)"),
                    true,
                ),
            ] {
                let left = bar.right - 6.0 * s - place * size;
                buttons.push(Button {
                    action,
                    rect: area(left, top, left + size, top + size),
                    glyph,
                    label,
                    enabled,
                });
            }
        }
        if let Content::Media(v) = &self.content {
            let state = v.player.state();
            let (width, height) = self.client();
            let size = 36.0 * s;
            let top = height - (CONTROLS * s + size) / 2.0;
            let mut place = |action, left: f32, glyph, label| {
                buttons.push(Button {
                    action,
                    rect: area(left, top, left + size, top + size),
                    glyph,
                    label,
                    enabled: true,
                });
            };
            let (glyph, label) = if state.paused || state.ended {
                ("\u{E768}", tr("Lire (Entrée)", "Play (Enter)"))
            } else {
                ("\u{E769}", tr("Pause (Entrée)", "Pause (Enter)"))
            };
            place(Action::Play, 10.0 * s, glyph, label);
            // De droite à gauche : volume, son, sous-titres, vitesse.
            let mut right = width - 10.0 * s;
            if state.audio {
                right -= 88.0 * s;
                let (glyph, label) = if self.audible() {
                    ("\u{E767}", tr("Couper le son (M)", "Mute (M)"))
                } else {
                    ("\u{E74F}", tr("Rétablir le son (M)", "Unmute (M)"))
                };
                right -= size;
                place(Action::Mute, right, glyph, label);
                right -= 2.0 * s;
            }
            if !v.media.cues.is_empty() {
                right -= size;
                let label = if self.captions {
                    tr("Masquer les sous-titres (S)", "Hide subtitles (S)")
                } else {
                    tr("Afficher les sous-titres (S)", "Show subtitles (S)")
                };
                place(Action::Captions, right, "\u{E7F0}", label);
                right -= 2.0 * s;
            }
            let label = tr("Vitesse de lecture (< et >)", "Playback speed (< and >)");
            place(Action::Speed, right - size, rate_label(v.rate), label);
        }
        self.buttons = buttons;
        if self
            .focus
            .is_some_and(|f| !self.buttons.iter().any(|b| b.action == f && b.enabled))
        {
            self.focus = None;
        }
        pages
    }

    /// Donne aux lecteurs d'écran les commandes telles qu'elles sont dessinées.
    fn expose_controls(&self) {
        let place = |r: Area| (r.left, r.top, r.right, r.bottom);
        let controls = self.buttons.iter().map(|b| accessibility::Control {
            id: b.action as u32,
            label: b.label,
            place: place(b.rect),
            enabled: b.enabled,
        });
        let mut sliders = Vec::new();
        if let (Content::Media(v), Some(track)) = (&self.content, self.track()) {
            sliders.push(accessibility::Slider {
                id: SLIDER_TIME,
                label: tr("Position, en secondes", "Position, in seconds"),
                place: place(track),
                value: v.position(),
                max: v.player.state().duration,
                step: JUMP,
            });
        }
        if let Some(track) = self.volume_track() {
            sliders.push(accessibility::Slider {
                id: SLIDER_VOLUME,
                label: "Volume",
                place: place(track),
                value: self.loudness() * 100.0,
                max: 100.0,
                step: 5.0,
            });
        }
        let shown = accessibility::Controls {
            view: place(self.view()),
            controls: controls.collect(),
            sliders,
            focus: self.focus.map(|a| a as u32),
        };
        accessibility::controls(self.window, shown);
    }

    /// Commande encore présente et utilisable, d'après son numéro.
    fn control(&self, id: isize) -> Option<Action> {
        let mut usable = self.buttons.iter().filter(|b| b.enabled);
        usable.find(|b| b.action as isize == id).map(|b| b.action)
    }

    fn slide(&mut self, id: u32, value: f64) {
        match (id, &mut self.content) {
            (SLIDER_TIME, Content::Media(v)) => v.seek(value),
            (SLIDER_VOLUME, _) => self.set_volume(value.round() as u32, true),
            _ => {}
        }
        self.redraw();
    }

    fn paint(&mut self) {
        let pages = self.arrange();
        self.expose_controls();
        let view = self.view();
        let (volume, captions) = (self.volume_track(), self.captions);
        let level = self.loudness() as f32;
        let (scale, palette, wrap) = (self.scale(), self.palette, self.config.wrap);
        let track = self.track();
        let find = self.find_bar().zip(self.search().map(|s| {
            let missing = s.hits().is_empty() && !s.query().is_empty();
            (s.query().to_string(), s.label(), missing)
        }));
        let replace = matches!(&self.content, Content::Text(t) if t.replace_query);
        let Self {
            painter,
            content,
            header,
            buttons,
            hover,
            focus,
            truncated,
            ..
        } = self;
        let zoom = match content {
            Content::Bitmap(b) => format!("{}{} · ", b.percent(view), tr(" %", "%")),
            _ => String::new(),
        };
        painter.moving = matches!(content, Content::Media(v) if v.media.size.is_some());
        let result = painter.frame(palette, scale, |c| {
            content.draw(c, view, wrap, captions)?;
            draw_header(c, header, &zoom, buttons, pages.as_ref());
            if let Content::Media(v) = &*content {
                draw_controls(c, v, track);
                if let Some(volume) = volume {
                    draw_slider(c, volume, level);
                }
            }
            if *truncated {
                let (w, h) = c.size();
                let bar = area(0.0, h - NOTICE * scale, w, h);
                c.fill(bar, palette.header);
                let text = tr(
                    "Extrait : la suite du contenu n’est pas affichée.",
                    "Excerpt: the rest of the content is not shown.",
                );
                c.text(text, bar, Style::Small, Align::Center, palette.muted);
            }
            if let Some((bar, (query, label, missing))) = &find {
                draw_find(c, *bar, (query, replace), label, *missing);
            }
            for button in buttons.iter() {
                let hovered = *hover == Some(button.action);
                draw_button(c, button, hovered, *focus == Some(button.action));
            }
            let hint = buttons
                .iter()
                .find(|b| !b.glyph.is_empty() && *hover == Some(b.action));
            if let Some(button) = hint {
                draw_hint(c, button);
            }
            Ok(())
        });
        // Une cible graphique perdue deux fois de suite : réessayer au prochain dessin.
        if result.is_err() {
            self.painter.release();
        }
        // SAFETY : la zone vient d'être dessinée.
        let _ = unsafe { ValidateRect(Some(self.window), None) };
    }
}

fn inside(r: &Area, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn draw_header(
    c: &Canvas,
    header: &Header,
    zoom: &str,
    buttons: &[Button],
    pages: Option<&(Area, String)>,
) {
    let s = c.scale;
    let (w, _) = c.size();
    c.fill(area(0.0, 0.0, w, HEADER * s), c.palette.header);
    let edge = HEADER * s;
    c.fill(area(0.0, edge - 1.0, w, edge), c.palette.line);
    let icon = area(18.0 * s, 0.0, 42.0 * s, edge);
    c.text(
        header.glyph,
        icon,
        Style::Icon,
        Align::Left,
        c.palette.accent,
    );
    // Les boutons de l'en-tête bornent le titre à droite.
    let right = buttons
        .iter()
        .filter(|b| !b.glyph.is_empty() && b.rect.top < edge)
        .map(|b| b.rect.left)
        .fold(w, f32::min)
        - 10.0 * s;
    let left = 48.0 * s;
    let title = area(left, 9.0 * s, right, 31.0 * s);
    c.text(
        &header.title,
        title,
        Style::Title,
        Align::Left,
        c.palette.text,
    );
    let subtitle = format!("{zoom}{}", header.subtitle);
    let below = area(left, 30.0 * s, right, 48.0 * s);
    c.text(&subtitle, below, Style::Small, Align::Left, c.palette.muted);
    if let Some((rect, text)) = pages {
        c.text(text, *rect, Style::Small, Align::Center, c.palette.text);
    }
}

/// Fond, temps écoulé, piste et durée de la barre de lecture.
fn draw_controls(c: &Canvas, video: &MediaView, track: Option<Area>) {
    let s = c.scale;
    let p = &c.palette;
    let (w, h) = c.size();
    let top = h - CONTROLS * s;
    c.fill(area(0.0, top, w, h), p.header);
    c.fill(area(0.0, top, w, top + 1.0), p.line);
    let Some(track) = track else { return };
    let duration = video.player.state().duration;
    let position = video.position().min(duration);
    let width = App::time_width(duration) * s;
    for (text, left) in [
        (clock(position), track.left - width),
        (clock(duration), track.right),
    ] {
        let place = area(left, top, left + width, h);
        c.text(&text, place, Style::Small, Align::Center, p.muted);
    }
    if duration > 0.0 {
        draw_slider(c, track, (position / duration) as f32);
    } else {
        draw_track(c, track);
    }
}

fn draw_track(c: &Canvas, track: Area) {
    let s = c.scale;
    let middle = ((track.top + track.bottom) / 2.0).round();
    let line = area(track.left, middle - 2.0 * s, track.right, middle + 2.0 * s);
    c.round(line, 2.0 * s, c.palette.line);
}

/// Piste et curseur ; `share` va de 0 à 1.
fn draw_slider(c: &Canvas, track: Area, share: f32) {
    let s = c.scale;
    let color = c.palette.accent;
    let middle = ((track.top + track.bottom) / 2.0).round();
    let at = track.left + (track.right - track.left) * share.clamp(0.0, 1.0);
    draw_track(c, track);
    let done = area(track.left, middle - 2.0 * s, at, middle + 2.0 * s);
    c.round(done, 2.0 * s, color);
    let r = 6.0 * s;
    c.round(area(at - r, middle - r, at + r, middle + r), r, color);
}

fn draw_button(c: &Canvas, button: &Button, hovered: bool, focused: bool) {
    let s = c.scale;
    let p = &c.palette;
    if button.glyph.is_empty() {
        c.round(button.rect, 8.0 * s, p.accent);
        c.text(
            button.label,
            button.rect,
            Style::Body,
            Align::Center,
            p.background,
        );
    } else {
        if hovered {
            c.round(button.rect, 6.0 * s, p.hover);
        }
        let color = match (button.enabled, hovered) {
            (false, _) => p.disabled,
            (_, true) => p.hovered_text,
            _ => p.text,
        };
        // Les pictogrammes occupent la zone privée d'Unicode ; le reste est du texte.
        let picture = button
            .glyph
            .starts_with(|c| ('\u{E000}'..'\u{F900}').contains(&c));
        let style = if picture { Style::Icon } else { Style::Small };
        c.text(button.glyph, button.rect, style, Align::Center, color);
    }
    if focused {
        let r = button.rect;
        let ring = area(r.left + s, r.top + s, r.right - s, r.bottom - s);
        let color = if button.glyph.is_empty() {
            p.text
        } else {
            p.accent
        };
        c.outline(ring, 6.0 * s, 2.0 * s, color);
    }
}

fn draw_hint(c: &Canvas, button: &Button) {
    let s = c.scale;
    let (w, h) = c.size();
    let width = c.measure(button.label, Style::Small) + 20.0 * s;
    let middle = (button.rect.left + button.rect.right) / 2.0;
    let left = (middle - width / 2.0).min(w - width - 6.0 * s).max(0.0);
    let mut top = button.rect.bottom.max(HEADER * s) + 6.0 * s;
    if top + 26.0 * s > h {
        top = button.rect.top - 38.0 * s;
    }
    let rect = area(left, top, left + width, top + 26.0 * s);
    c.round(rect, 6.0 * s, c.palette.header);
    c.outline(rect, 6.0 * s, s, c.palette.line);
    c.text(
        button.label,
        rect,
        Style::Small,
        Align::Center,
        c.palette.text,
    );
}

/// `query` : texte cherché, et vrai si la prochaine frappe le remplace.
fn draw_find(c: &Canvas, bar: Area, query: (&str, bool), label: &str, missing: bool) {
    let (query, replace) = query;
    let s = c.scale;
    let p = &c.palette;
    c.round(bar, 8.0 * s, p.header);
    c.outline(bar, 8.0 * s, s, p.line);
    let line = |left: f32, right: f32| area(left, bar.top, right, bar.bottom);
    let buttons = bar.right - (6.0 + 3.0 * 32.0) * s;
    let count = c.measure(label, Style::Small) + 12.0 * s;
    let color = if missing { p.accent } else { p.muted };
    let counter = line(buttons - count, buttons - 4.0 * s);
    c.text(label, counter, Style::Small, Align::Right, color);
    let left = bar.left + 14.0 * s;
    let right = buttons - count - 8.0 * s;
    // Une requête trop large montre sa fin : c'est là qu'on écrit.
    let mut shown = query;
    while c.measure(shown, Style::Body) > right - left && !shown.is_empty() {
        let mut chars = shown.chars();
        chars.next();
        shown = chars.as_str();
    }
    let caret = left + c.measure(shown, Style::Body) + s;
    if query.is_empty() {
        let hint = line(left + 6.0 * s, right);
        c.text(
            tr("Rechercher", "Search"),
            hint,
            Style::Body,
            Align::Left,
            p.muted,
        );
    } else {
        let field = line(left, right + 4.0 * s);
        let mut color = p.text;
        if replace {
            let (top, bottom) = (bar.top + 11.0 * s, bar.bottom - 11.0 * s);
            c.fill(area(left - s, top, caret, bottom), p.selection);
            color = p.selected_text;
        }
        c.text(shown, field, Style::Body, Align::Left, color);
    }
    let caret = area(
        caret,
        bar.top + 12.0 * s,
        caret + 1.5 * s,
        bar.bottom - 12.0 * s,
    );
    c.fill(caret, p.accent);
}

fn describe(preview: &Preview) -> Header {
    let mut parts: Vec<String> = Vec::new();
    match &preview.payload {
        Payload::Text(t) => {
            parts.push(t.language.label().into());
            parts.push(t.encoding.into());
        }
        Payload::Bitmap(b) => match preview.kind {
            Kind::Pdf => parts.push(format!("PDF · {} page{}", b.pages, plural(b.pages.into()))),
            Kind::Thumbnail => parts.push(tr("Vignette", "Thumbnail").into()),
            _ => parts.push(format!("{} × {}", b.source.0, b.source.1)),
        },
        Payload::Listing(l) => {
            parts.push(format!(
                "{} {}{}",
                l.total,
                tr("élément", "item"),
                plural(l.total)
            ));
        }
        Payload::Media(m) => {
            if let Some((w, h)) = m.size {
                parts.push(format!("{w} × {h}"));
            }
        }
        Payload::Info(_) => {}
    }
    if let Some(size) = preview.details.size {
        parts.push(human_size(size));
    }
    if let Some(date) = preview.details.modified.and_then(install::local_date) {
        parts.push(date);
    }
    Header {
        title: preview.details.name.clone(),
        subtitle: parts.join(" · "),
        glyph: glyph(preview.kind),
    }
}

fn details(preview: &Preview) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    if let Some(size) = preview.details.size {
        rows.push((tr("Taille", "Size").into(), human_size(size)));
    }
    if let Some(date) = preview.details.modified.and_then(install::local_date) {
        rows.push((tr("Modifié", "Modified").into(), date));
    }
    rows
}

fn high_contrast() -> bool {
    let mut info = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY : structure locale de la taille annoncée.
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            info.cbSize,
            Some((&raw mut info).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok()
        && info.dwFlags.contains(HCF_HIGHCONTRASTON)
}

/// Réglage « Effets d'animation » de Windows, que suivent les GIF.
pub fn animations_wanted() -> bool {
    let mut wanted = BOOL::from(true);
    // SAFETY : lit un réglage système dans une variable locale.
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut wanted).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    wanted.as_bool()
}

fn system_is_light() -> bool {
    let (mut value, mut size) = (0u32, 4u32);
    // SAFETY : tampon de quatre octets pour une valeur DWORD.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    result.is_ok() && value != 0
}

/// Notifications de l'Explorateur : relayées sans lire quoi que ce soit ici.
unsafe extern "system" fn on_event(
    _: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    match event {
        EVENT_SYSTEM_FOREGROUND => post(WM_FOREGROUND, window.0 as isize),
        EVENT_OBJECT_DESTROY => {
            let source = SOURCE.load(Ordering::Relaxed);
            if object == OBJID_WINDOW.0 && window.0 as isize == source {
                post(WM_SOURCE_GONE, source);
            }
        }
        _ => post(WM_FOLLOW, 0),
    }
}

fn point(lparam: LPARAM) -> (f32, f32) {
    (
        f32::from(lparam.0 as i16),
        f32::from((lparam.0 >> 16) as i16),
    )
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let default = || unsafe { DefWindowProcW(window, message, wparam, lparam) };
    let to_client = |x: f32, y: f32| {
        let mut p = POINT {
            x: x as i32,
            y: y as i32,
        };
        // SAFETY : structure locale.
        let _ = unsafe { ScreenToClient(window, &mut p) };
        (p.x as f32, p.y as f32)
    };
    let handled = match message {
        WM_NCCALCSIZE if wparam.0 != 0 => {
            // Toute la fenêtre devient zone cliente. Agrandie, elle déborde de
            // l'écran de l'épaisseur du cadre : la retirer.
            unsafe {
                if IsZoomed(window).as_bool() {
                    let dpi = GetDpiForWindow(window);
                    let frame = GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi)
                        + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                    let rect = &mut (*(lparam.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0];
                    rect.left += frame;
                    rect.top += frame;
                    rect.right -= frame;
                    rect.bottom -= frame;
                }
            }
            return LRESULT(0);
        }
        WM_NCACTIVATE => {
            // -1 : ne pas laisser Windows redessiner une bordure par-dessus la nôtre.
            return unsafe { DefWindowProcW(window, message, wparam, LPARAM(-1)) };
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_NCHITTEST => {
            let (x, y) = point(lparam);
            let (x, y) = to_client(x, y);
            return with_app(|app| LRESULT(app.hit_test(x, y) as isize)).unwrap_or_else(default);
        }
        WM_GETOBJECT => {
            return accessibility::answer(window, wparam, lparam).unwrap_or_else(default)
        }
        WM_PAINT => with_app(App::paint),
        WM_WAKE => with_app(App::drain),
        WM_MEDIA => with_app(App::on_media),
        WM_INVOKE => with_app(|app| {
            if let Some(action) = app.control(lparam.0) {
                app.act(action);
            }
        }),
        WM_FOCUS => with_app(|app| {
            app.focus = app.control(lparam.0);
            app.redraw();
        }),
        WM_SLIDE => with_app(|app| app.slide(wparam.0 as u32, lparam.0 as f64 / 1000.0)),
        WM_FOLLOW => {
            // Une lecture déjà prévue absorbe la rafale ; la reporter figerait
            // l'aperçu tant qu'une flèche reste enfoncée.
            if !FOLLOWING.swap(true, Ordering::Relaxed) {
                unsafe { SetTimer(Some(window), TIMER_FOLLOW, FOLLOW_MS, None) };
            }
            Some(())
        }
        WM_FOREGROUND => with_app(|app| app.on_foreground(HWND(lparam.0 as *mut _))),
        WM_SOURCE_GONE => with_app(|app| app.handle(Event::SourceGone(WindowId(lparam.0)))),
        WM_TIMER => {
            if wparam.0 != 0 {
                let _ = unsafe { KillTimer(Some(window), wparam.0) };
            }
            with_app(|app| match wparam.0 {
                TIMER_SLOW => app.handle_slow(),
                TIMER_FOLLOW => {
                    FOLLOWING.store(false, Ordering::Relaxed);
                    app.handle(Event::SelectionChanged);
                }
                TIMER_PURGE => app.rest(),
                TIMER_CHECK => app.check_update(false),
                TIMER_INSTALL => app.install_update(),
                TIMER_SCROLL => app.extend_selection(),
                TIMER_WORDS => app.read_words(),
                TIMER_SAVE => app.save_pending(),
                TIMER_COPIED => {
                    app.copied = None;
                    app.redraw();
                }
                TIMER_REFINE => {
                    let view = app.view();
                    if let Content::Bitmap(b) = &mut app.content {
                        if let Some(edge) = b.refinement(view) {
                            app.handle(Event::Refine(edge));
                        }
                    }
                }
                _ => {}
            })
        }
        WM_KEYDOWN => match with_app(|app| app.key(VIRTUAL_KEY(wparam.0 as u16))) {
            Some(true) => Some(()),
            _ => None,
        },
        WM_CHAR => with_app(|app| {
            // Un émoji arrive en deux messages, une moitié de paire chacun.
            let unit = wparam.0 as u16;
            if (0xD800..0xDC00).contains(&unit) {
                app.high_surrogate = Some(unit);
                return;
            }
            let units = [app.high_surrogate.take().unwrap_or(unit), unit];
            let units = if units[0] == unit {
                &units[1..]
            } else {
                &units[..]
            };
            if let Some(Ok(c)) = char::decode_utf16(units.iter().copied()).next() {
                app.character(c);
            }
        }),
        WM_MOUSEMOVE => {
            let (x, y) = point(lparam);
            with_app(|app| app.mouse_move(x, y))
        }
        WM_MOUSELEAVE => with_app(|app| {
            if app.hover.take().is_some() {
                app.redraw();
            }
        }),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let (x, y) = point(lparam);
            let double = message == WM_LBUTTONDBLCLK;
            let shift = wparam.0 as u32 & MK_SHIFT.0 != 0;
            with_app(|app| app.mouse_down(x, y, double, shift))
        }
        WM_LBUTTONUP => {
            with_app(|app| app.drag = None);
            let _ = unsafe { ReleaseCapture() };
            Some(())
        }
        WM_SETCURSOR if lparam.0 as u32 & 0xFFFF == HTCLIENT => {
            let mut p = POINT::default();
            // SAFETY : structure locale et curseur partagé du système.
            let _ = unsafe { GetCursorPos(&mut p) };
            let (x, y) = to_client(p.x as f32, p.y as f32);
            match with_app(|app| app.over_text(x, y)) {
                Some(true) => unsafe {
                    if let Ok(beam) = LoadCursorW(None, IDC_IBEAM) {
                        SetCursor(Some(beam));
                    }
                    return LRESULT(1);
                },
                _ => None,
            }
        }
        WM_CAPTURECHANGED => with_app(|app| app.drag = None),
        WM_MOUSEWHEEL => {
            let (x, y) = point(lparam);
            let (x, y) = to_client(x, y);
            let notches = f32::from((wparam.0 >> 16) as i16) / WHEEL_DELTA as f32;
            with_app(|app| app.wheel(notches, x, y, wparam.0 as u32 & 0xFFFF))
        }
        WM_EXITSIZEMOVE => with_app(|app| {
            app.placed = true;
            app.schedule_refine();
        }),
        WM_DPICHANGED => {
            // SAFETY : Windows fournit le rectangle conseillé pour la nouvelle échelle.
            unsafe {
                let r = &*(lparam.0 as *const RECT);
                let _ = SetWindowPos(
                    window,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            with_app(|app| app.redraw())
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => with_app(App::apply_theme),
        WM_CLOSE => with_app(|app| app.handle(Event::Close)),
        install::WM_QUIT_REQUEST => {
            unsafe { PostQuitMessage(0) };
            Some(())
        }
        WM_TRAY => {
            // Le menu pompe des messages : ne rien emprunter pendant qu'il est ouvert.
            let automatic = with_app(|app| app.config.updates == Updates::Auto).unwrap_or(false);
            if let Some(command) = tray::on_message(window, lparam, automatic) {
                with_app(|app| app.tray_command(command));
            }
            Some(())
        }
        m if m == tray::taskbar_created() => {
            if keyboard::is_running() {
                tray::add(window);
            }
            Some(())
        }
        _ => None,
    };
    match handled {
        Some(()) => LRESULT(0),
        None => default(),
    }
}

impl App {
    fn handle_slow(&mut self) {
        if let Some(generation) = self.session.loading_generation() {
            self.handle(Event::StillLoading(generation));
        }
    }
}
