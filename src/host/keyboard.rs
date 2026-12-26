//! Crochet clavier : écoute la touche d'aperçu quand une liste de fichiers a le focus.
//!
//! Aucune frappe n'est enregistrée. Le crochet ne retient que l'instant de la
//! dernière lettre, pour ne pas gêner la recherche d'un fichier par son nom.
//! Il tourne sur son propre thread : Windows retire un crochet trop lent.
use crate::explorer;
use rquicklook::keys::{decide, KeyAction, KeyContext, Shortcut, Surface, VK_ESCAPE, VK_SPACE};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::OnceLock;
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, HC_ACTION, KBDLLHOOKSTRUCT,
    MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
};

/// Marque les touches que nous rendons à l'Explorateur, pour ne pas les reprendre.
const REPLAY_MARK: usize = 0x5251_4C31;
/// Délai après lequel l'Explorateur recommence une recherche par nom.
const TYPE_AHEAD_MS: u64 = 1000;

static ACTIVATION: AtomicU32 = AtomicU32::new(VK_SPACE as u32);
static ENABLED: AtomicBool = AtomicBool::new(true);
static PREVIEW_OPEN: AtomicBool = AtomicBool::new(false);
static PREVIEW: AtomicIsize = AtomicIsize::new(0);
static LAST_TYPED: AtomicU64 = AtomicU64::new(0);
/// Touche retenue à l'appui, dont le relâchement doit l'être aussi.
static HELD: AtomicU32 = AtomicU32::new(0);
static NOTIFY: OnceLock<Box<dyn Fn(KeyAction) + Send + Sync>> = OnceLock::new();

pub fn set_shortcut(s: Shortcut) {
    let bits = u32::from(s.key)
        | u32::from(s.ctrl) << 16
        | u32::from(s.alt) << 17
        | u32::from(s.shift) << 18;
    ACTIVATION.store(bits, Relaxed);
}

fn shortcut() -> Shortcut {
    let bits = ACTIVATION.load(Relaxed);
    Shortcut {
        key: bits as u16,
        ctrl: bits & 1 << 16 != 0,
        alt: bits & 1 << 17 != 0,
        shift: bits & 1 << 18 != 0,
    }
}

pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Relaxed);
}

pub fn is_enabled() -> bool {
    ENABLED.load(Relaxed)
}

/// Vrai en mode résident.
pub fn is_running() -> bool {
    NOTIFY.get().is_some()
}

pub fn set_preview_open(open: bool) {
    PREVIEW_OPEN.store(open, Relaxed);
}

/// Installe le crochet sur un thread dédié. `notify` doit rendre la main aussitôt.
pub fn start(preview: HWND, notify: impl Fn(KeyAction) + Send + Sync + 'static) -> Result<()> {
    PREVIEW.store(preview.0 as isize, Relaxed);
    let _ = NOTIFY.set(Box::new(notify));
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // SAFETY : le thread qui installe le crochet pompe ses messages jusqu'à la fin.
        unsafe {
            let hook = GetModuleHandleW(None)
                .and_then(|m| SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), Some(m.into()), 0));
            let installed = hook.is_ok();
            let _ = send.send(hook.map(|_| ()));
            if !installed {
                return;
            }
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                DispatchMessageW(&message);
            }
        }
    });
    receive
        .recv()
        .unwrap_or_else(|_| Err(windows::core::Error::empty()))
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && ENABLED.load(Relaxed) {
        // SAFETY : Windows garantit cette structure pour HC_ACTION.
        let event = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        if handle(event, down) {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Renvoie vrai si la touche doit être retenue.
fn handle(event: &KBDLLHOOKSTRUCT, down: bool) -> bool {
    let key = event.vkCode as u16;
    if !down {
        // Le relâchement simulé ne doit pas libérer la touche que l'utilisateur tient encore.
        return event.dwExtraInfo != REPLAY_MARK
            && HELD
                .compare_exchange(event.vkCode, 0, Relaxed, Relaxed)
                .is_ok();
    }
    let activation = shortcut();
    if key != activation.key && key != VK_ESCAPE {
        note_typing(key);
        return false;
    }
    let pressed = Shortcut {
        key,
        ctrl: is_down(VK_CONTROL),
        alt: is_down(VK_MENU),
        shift: is_down(VK_SHIFT),
    };
    if is_down(VK_LWIN) || is_down(VK_RWIN) {
        return false;
    }
    // SAFETY : lecture de l'horloge système.
    let now = unsafe { GetTickCount64() };
    let context = KeyContext {
        surface: explorer::surface(HWND(PREVIEW.load(Relaxed) as *mut _)),
        preview_open: PREVIEW_OPEN.load(Relaxed),
        replayed: event.dwExtraInfo == REPLAY_MARK,
        repeat: HELD.load(Relaxed) == event.vkCode,
        typing: now.saturating_sub(LAST_TYPED.load(Relaxed)) < TYPE_AHEAD_MS,
    };
    let action = decide(&activation, pressed, context);
    match action {
        KeyAction::Pass => {
            // Un espace natif prolonge la recherche par nom en cours.
            if context.typing && key == VK_SPACE {
                LAST_TYPED.store(now, Relaxed);
            }
            return false;
        }
        KeyAction::Swallow => {}
        KeyAction::Toggle | KeyAction::Close => {
            if let Some(notify) = NOTIFY.get() {
                notify(action);
            }
        }
    }
    HELD.store(event.vkCode, Relaxed);
    true
}

/// Retient l'instant d'une frappe de caractère ; toute autre touche l'annule.
fn note_typing(key: u16) {
    let printable = matches!(key, 0x30..=0x39 | 0x41..=0x5A | 0x60..=0x6F | 0xBA..=0xE2);
    let modifier = matches!(key, 0x10..=0x12 | 0x14 | 0xA0..=0xA5);
    if modifier {
        return;
    }
    let typed = printable && !is_down(VK_CONTROL) && !is_down(VK_MENU);
    // SAFETY : lecture de l'horloge système.
    LAST_TYPED.store(
        if typed {
            unsafe { GetTickCount64() }
        } else {
            0
        },
        Relaxed,
    );
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY : lecture de l'état d'une touche.
    unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
}

/// Rend la touche à l'Explorateur, seulement s'il a toujours le focus.
pub fn replay(preview: HWND) {
    let s = shortcut();
    if explorer::surface(preview) != Surface::FileList {
        return;
    }
    let input = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(s.key),
                dwFlags: flags,
                dwExtraInfo: REPLAY_MARK,
                ..Default::default()
            },
        },
    };
    let inputs = [input(KEYBD_EVENT_FLAGS(0)), input(KEYEVENTF_KEYUP)];
    // SAFETY : tableau local de structures initialisées.
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
}
