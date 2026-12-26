//! Icône et menu de la zone de notification.
use crate::paint::wide;
use crate::{install, keyboard, window};
use rquicklook::lang::tr;
use std::sync::OnceLock;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::PtInRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconGetRect, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP,
    NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER,
};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy)]
pub enum Command {
    Pause = 1,
    ThemeAuto,
    Language,
    EditConfig,
    ReloadConfig,
    Autostart,
    AutoUpdate,
    CheckUpdate,
    Quit,
}

const COMMANDS: [Command; 9] = [
    Command::Pause,
    Command::ThemeAuto,
    Command::Language,
    Command::EditConfig,
    Command::ReloadConfig,
    Command::Autostart,
    Command::AutoUpdate,
    Command::CheckUpdate,
    Command::Quit,
];

/// Icône embarquée par build.rs, sinon celle de Windows.
pub fn icon(small: bool) -> HICON {
    let metric = if small { SM_CXSMICON } else { SM_CXICON };
    // SAFETY : ressource du module courant, partagée et donc jamais libérée.
    unsafe {
        let size = GetSystemMetrics(metric);
        GetModuleHandleW(None)
            .and_then(|module| {
                LoadImageW(
                    Some(module.into()),
                    PCWSTR(1 as _),
                    IMAGE_ICON,
                    size,
                    size,
                    LR_SHARED,
                )
            })
            .map(|handle| HICON(handle.0))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))
            .unwrap_or_default()
    }
}

/// L'Explorateur diffuse ce message quand il redémarre : l'icône est à remettre.
pub fn taskbar_created() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    // SAFETY : enregistrement idempotent d'un nom de message.
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

fn data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        ..Default::default()
    }
}

/// Texte de longueur fixe terminé par zéro. Renvoyé par valeur : en 32 bits, la
/// structure de Windows est compactée et interdit d'emprunter ses champs.
fn fixed<const N: usize>(text: &str) -> [u16; N] {
    let mut out = [0; N];
    for (slot, unit) in out[..N - 1].iter_mut().zip(text.encode_utf16()) {
        *slot = unit;
    }
    out
}

pub fn add(window: HWND) {
    let mut d = data(window);
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    d.uCallbackMessage = window::WM_TRAY;
    d.hIcon = icon(true);
    d.szTip = fixed("RQuickLook");
    // SAFETY : structure locale complète.
    let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &d) };
}

pub fn remove(window: HWND) {
    // SAFETY : structure locale complète.
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data(window)) };
}

pub fn notify(window: HWND, text: &str) {
    let mut d = data(window);
    d.uFlags = NIF_INFO;
    d.dwInfoFlags = NIIF_INFO;
    d.szInfoTitle = fixed("RQuickLook");
    d.szInfo = fixed(text);
    // SAFETY : structure locale complète.
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
}

/// Sous la souris, ou sur l'icône si le menu est demandé au clavier.
fn menu_corner(window: HWND) -> POINT {
    let mut at = POINT::default();
    let icon = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: window,
        uID: 1,
        ..Default::default()
    };
    // SAFETY : structures locales.
    unsafe {
        let _ = GetCursorPos(&mut at);
        match Shell_NotifyIconGetRect(&icon) {
            Ok(r) if !PtInRect(&r, at).as_bool() => POINT {
                x: (r.left + r.right) / 2,
                y: (r.top + r.bottom) / 2,
            },
            _ => at,
        }
    }
}

/// Ouvre le menu sur clic. Bloque jusqu'au choix en pompant les messages.
/// `auto_update` : état de la case correspondante.
pub fn on_message(window: HWND, lparam: LPARAM, auto_update: bool) -> Option<Command> {
    if !matches!(
        lparam.0 as u32,
        WM_RBUTTONUP | WM_LBUTTONUP | WM_CONTEXTMENU
    ) {
        return None;
    }
    // SAFETY : le menu est détruit après usage.
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for command in COMMANDS {
            let (label, checked) = match command {
                Command::Pause => (
                    tr(
                        "Aperçu actif dans l’Explorateur",
                        "Preview active in Explorer",
                    ),
                    keyboard::is_enabled(),
                ),
                Command::ThemeAuto => (
                    tr("Suivre le thème de Windows", "Follow the Windows theme"),
                    false,
                ),
                // Écrit dans la langue visée, pour qui ne lit pas l'autre.
                Command::Language => (tr("Display in English", "Afficher en français"), false),
                Command::EditConfig => (
                    tr("Modifier la configuration…", "Edit configuration…"),
                    false,
                ),
                Command::AutoUpdate => (
                    tr("Mises à jour automatiques", "Automatic updates"),
                    auto_update,
                ),
                Command::CheckUpdate => {
                    (tr("Rechercher une mise à jour", "Check for updates"), false)
                }
                Command::ReloadConfig => (
                    tr("Recharger la configuration", "Reload configuration"),
                    false,
                ),
                Command::Autostart => (
                    tr("Lancer au démarrage de Windows", "Start with Windows"),
                    install::autostart(),
                ),
                Command::Quit => (tr("Quitter", "Quit"), false),
            };
            if matches!(command, Command::ThemeAuto | Command::Quit) {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            }
            let flags = if checked { MF_CHECKED } else { MF_UNCHECKED };
            let _ = AppendMenuW(menu, MF_STRING | flags, command as usize, &wide(label));
        }
        let at = menu_corner(window);
        // Sans activation préalable, un clic ailleurs ne fermerait pas le menu.
        let _ = SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, flags, at.x, at.y, None, window, None);
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        COMMANDS.into_iter().find(|c| *c as i32 == chosen.0)
    }
}
