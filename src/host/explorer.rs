//! Lecture de la sélection de l'Explorateur et du bureau par les interfaces Shell.
//!
//! Tout se passe sur un thread COM dédié : un Explorateur bloqué ne fige ni le
//! clavier ni la fenêtre. Le presse-papiers n'est jamais utilisé.
use rquicklook::keys::Surface;
use rquicklook::selection::{
    Generation, Monitor, Rect, Selection, SelectionError, SelectionSource, WindowId,
};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use windows::core::{w, Interface, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IServiceProvider, CLSCTX_ALL};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    IFolderView, IShellBrowser, IShellItemArray, IShellView, IShellWindows, IWebBrowserApp,
    SID_STopLevelBrowser, ShellWindows, CSIDL_DESKTOP, SIGDN_FILESYSPATH, SVGIO_SELECTION,
    SVSI_ENSUREVISIBLE, SVSI_FOCUSED, SVSI_SELECT, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId,
    GUITHREADINFO, GUI_INMENUMODE, GUI_INMOVESIZE, GUI_POPUPMENUMODE,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Host {
    Folder,
    Desktop,
}

/// Compare la classe d'une fenêtre sans allocation : appelé à chaque touche utile.
fn class_is(window: HWND, names: &[&str]) -> bool {
    let mut buffer = [0u16; 64];
    // SAFETY : tampon local dont la longueur est transmise.
    let length = unsafe { GetClassNameW(window, &mut buffer) } as usize;
    names
        .iter()
        .any(|n| n.len() == length && n.bytes().zip(buffer).all(|(a, b)| u16::from(a) == b))
}

fn host_of(window: HWND) -> Option<Host> {
    if class_is(window, &["CabinetWClass", "ExploreWClass"]) {
        Some(Host::Folder)
    } else if class_is(window, &["Progman", "WorkerW"]) {
        Some(Host::Desktop)
    } else {
        None
    }
}

/// Vrai pour une fenêtre de dossier ou le bureau.
pub fn is_explorer(window: HWND) -> bool {
    host_of(window).is_some()
}

/// Identifie ce qui reçoit la frappe. Liste blanche : tout doute donne `Other`.
pub fn surface(preview: HWND) -> Surface {
    // SAFETY : lectures d'état du système, sans effet de bord.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return Surface::Other;
        }
        if window == preview {
            return Surface::Preview;
        }
        if host_of(window).is_none() {
            return Surface::Other;
        }
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        let thread = GetWindowThreadProcessId(window, None);
        if GetGUIThreadInfo(thread, &mut info).is_err() {
            return Surface::Other;
        }
        let busy = GUI_INMENUMODE | GUI_POPUPMENUMODE | GUI_INMOVESIZE;
        if info.flags.0 & busy.0 != 0 {
            return Surface::Other;
        }
        // Un curseur de saisie visible signale un renommage, quelle que soit la classe.
        if !info.hwndCaret.is_invalid() || class_is(info.hwndFocus, &["Edit", "RichEditD2DPT"]) {
            return Surface::TextField;
        }
        if class_is(info.hwndFocus, &["DirectUIHWND", "SysListView32"]) {
            return Surface::FileList;
        }
        Surface::Other
    }
}

/// Écran d'une fenêtre, avec sa zone de travail et son échelle.
pub fn monitor_of(window: HWND) -> Monitor {
    // SAFETY : une fenêtre invalide donne l'écran le plus proche, donc principal.
    describe(unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) })
}

fn describe(handle: HMONITOR) -> Monitor {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut x, mut y) = (96, 96);
    // SAFETY : structures locales initialisées.
    unsafe {
        let _ = GetMonitorInfoW(handle, &mut info);
        let _ = GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    }
    let RECT {
        left,
        top,
        right,
        bottom,
    } = info.rcWork;
    Monitor {
        work: if right > left && bottom > top {
            Rect::new(left, top, right, bottom)
        } else {
            Rect::new(0, 0, 1280, 720)
        },
        dpi: x.max(96),
    }
}

/// Source réelle. À créer et utiliser sur un thread COM initialisé.
pub struct ExplorerSource {
    pub preview: HWND,
}

impl SelectionSource for ExplorerSource {
    fn current(
        &mut self,
        generation: Generation,
        opening: bool,
    ) -> std::result::Result<Selection, SelectionError> {
        // SAFETY : simple lecture de la fenêtre active.
        let window = unsafe { GetForegroundWindow() };
        let host = host_of(window).ok_or(SelectionError::NotExplorer)?;
        let editable = surface(self.preview) == Surface::TextField;
        let lost = |e: windows::core::Error| SelectionError::Unavailable(e.message());
        let view = match host {
            Host::Folder => folder_view(window).map_err(lost)?,
            Host::Desktop => desktop_view().map_err(lost)?,
        }
        .ok_or(SelectionError::NotFileSystem)?;
        let path = selected_path(&view, opening && !editable)?;
        let monitor = match host {
            Host::Folder => None,
            // La fenêtre du bureau couvre tous les écrans : suivre l'icône.
            Host::Desktop => icon_monitor(&view).ok(),
        };
        Ok(Selection {
            generation,
            path,
            editable,
            monitor: monitor.unwrap_or_else(|| monitor_of(window)),
            window: WindowId(window.0 as isize),
        })
    }
}

fn shell_windows() -> Result<IShellWindows> {
    // SAFETY : COM est initialisé sur ce thread.
    unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_ALL) }
}

fn view_of(dispatch: &impl Interface) -> Result<(HWND, IShellView)> {
    // SAFETY : interfaces valides ; les erreurs COM sont propagées.
    unsafe {
        let provider: IServiceProvider = dispatch.cast()?;
        let browser: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser)?;
        Ok((browser.GetWindow()?, browser.QueryActiveShellView()?))
    }
}

/// Vue de l'onglet actif. Chaque onglet est une entrée distincte de même fenêtre.
fn folder_view(window: HWND) -> Result<Option<IShellView>> {
    // SAFETY : énumération COM ; une fenêtre fermée entre-temps donne une erreur ou None.
    unsafe {
        // Le premier enfant dans l'ordre d'empilement est l'onglet affiché.
        let active = FindWindowExW(
            Some(window),
            None,
            w!("ShellTabWindowClass"),
            PCWSTR::null(),
        )
        .unwrap_or_default();
        let windows = shell_windows()?;
        for index in 0..windows.Count()? {
            let Ok(item) = windows.Item(&VARIANT::from(index)) else {
                continue;
            };
            let Ok(app) = item.cast::<IWebBrowserApp>() else {
                continue;
            };
            if app.HWND().map(|h| h.0) != Ok(window.0 as isize) {
                continue;
            }
            let Ok((tab, view)) = view_of(&item) else {
                continue;
            };
            if active.is_invalid() || tab == active || tab == window {
                return Ok(Some(view));
            }
        }
    }
    Ok(None)
}

fn desktop_view() -> Result<Option<IShellView>> {
    // SAFETY : appel documenté pour obtenir la vue du bureau.
    unsafe {
        let mut handle = 0;
        let dispatch = shell_windows()?.FindWindowSW(
            &VARIANT::from(CSIDL_DESKTOP as i32),
            &VARIANT::default(),
            SWC_DESKTOP,
            &mut handle,
            SWFO_NEEDDISPATCH,
        )?;
        view_of(&dispatch).map(|(_, view)| Some(view))
    }
}

fn selected_path(
    view: &IShellView,
    adopt_focused: bool,
) -> std::result::Result<PathBuf, SelectionError> {
    let lost = |e: windows::core::Error| SelectionError::Unavailable(e.message());
    // SAFETY : la chaîne allouée par le Shell est libérée après copie.
    unsafe {
        let folder: IFolderView = view.cast().map_err(lost)?;
        match folder.ItemCount(SVGIO_SELECTION).map_err(lost)? {
            0 if adopt_focused => {
                // Windows met en évidence un élément sans le sélectionner à l'ouverture d'un
                // dossier. Espace le sélectionnerait : faire de même avant de l'afficher.
                let index = folder
                    .GetFocusedItem()
                    .ok()
                    .filter(|i| *i >= 0)
                    .ok_or(SelectionError::Empty)?;
                let flags = SVSI_SELECT.0 | SVSI_FOCUSED.0 | SVSI_ENSUREVISIBLE.0;
                folder.SelectItem(index, flags as u32).map_err(lost)?;
                if folder.ItemCount(SVGIO_SELECTION).map_err(lost)? != 1 {
                    return Err(SelectionError::Empty);
                }
            }
            0 => return Err(SelectionError::Empty),
            1 => {}
            _ => return Err(SelectionError::Multiple),
        }
        let items: IShellItemArray = folder.Items(SVGIO_SELECTION).map_err(lost)?;
        let name = items
            .GetItemAt(0)
            .map_err(lost)?
            .GetDisplayName(SIGDN_FILESYSPATH)
            .map_err(|_| SelectionError::NotFileSystem)?;
        let path = PathBuf::from(OsString::from_wide(name.as_wide()));
        CoTaskMemFree(Some(name.0.cast()));
        Ok(path)
    }
}

fn icon_monitor(view: &IShellView) -> Result<Monitor> {
    // SAFETY : l'identifiant d'élément est libéré après lecture de sa position.
    unsafe {
        let folder: IFolderView = view.cast()?;
        let item = folder.Item(folder.GetFocusedItem()?)?;
        let position = folder.GetItemPosition(item);
        CoTaskMemFree(Some(item.cast()));
        let mut point: POINT = position?;
        let _ = ClientToScreen(view.GetWindow()?, &mut point);
        Ok(describe(MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST)))
    }
}
