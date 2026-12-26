//! Lecture de la sélection de l'Explorateur, du bureau et des boîtes « Ouvrir ».
//! Les deux premiers passent par les interfaces Shell, les boîtes par UI Automation.
//!
//! Tout se passe sur un thread COM dédié : un Explorateur bloqué ne fige ni le
//! clavier ni la fenêtre. Le presse-papiers n'est jamais utilisé.
use rquicklook::dialog;
use rquicklook::keys::Surface;
use rquicklook::selection::{
    Generation, Monitor, Rect, Selection, SelectionError, SelectionSource, WindowId,
};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use windows::core::{w, Interface, Result, BOOL, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IServiceProvider, CLSCTX_ALL};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_SelectionItemIsSelectedPropertyId,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures,
    FOLDERID_Videos, IFolderView, IShellBrowser, IShellItem, IShellItemArray, IShellView,
    IShellWindows, IWebBrowserApp, SHGetKnownFolderItem, SID_STopLevelBrowser, ShellWindows,
    CSIDL_DESKTOP, KF_FLAG_DEFAULT, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, SVGIO_SELECTION,
    SVSI_ENSUREVISIBLE, SVSI_FOCUSED, SVSI_SELECT, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, FindWindowExW, GetClassNameW, GetDlgCtrlID, GetForegroundWindow,
    GetGUIThreadInfo, GetParent, GetWindowThreadProcessId, SendMessageTimeoutW, GUITHREADINFO,
    GUI_INMENUMODE, GUI_INMOVESIZE, GUI_POPUPMENUMODE, SMTO_ABORTIFHUNG, WM_GETTEXT,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Host {
    Folder,
    Desktop,
    /// « Ouvrir » ou « Enregistrer sous » d'une application.
    Dialog,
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
    } else if class_is(window, &["#32770"]) && file_dialog(window) {
        Some(Host::Dialog)
    } else {
        None
    }
}

fn child(parent: HWND, class: PCWSTR) -> Option<HWND> {
    // SAFETY : recherche d'une fenêtre enfant par sa classe.
    unsafe { FindWindowExW(Some(parent), None, class, PCWSTR::null()) }.ok()
}

/// Les boîtes de dialogue ordinaires ont la même classe : seules celles-ci ont cette vue.
fn file_dialog(window: HWND) -> bool {
    child(window, w!("DUIViewWndClassName")).is_some()
}

/// Vrai pour une fenêtre de dossier, le bureau ou une boîte « Ouvrir ».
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
        let Some(host) = host_of(window) else {
            return Surface::Other;
        };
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
        let list = class_is(info.hwndFocus, &["DirectUIHWND", "SysListView32"]);
        // Dans une boîte, d'autres zones ont la même classe que la liste.
        let listed = host != Host::Dialog
            || GetParent(info.hwndFocus).is_ok_and(|p| class_is(p, &["SHELLDLL_DefView"]));
        if list && listed {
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
            Host::Dialog => {
                return Ok(Selection {
                    generation,
                    path: dialog_path(window)?,
                    editable,
                    monitor: monitor_of(window),
                    window: WindowId(window.0 as isize),
                })
            }
        }
        .ok_or(SelectionError::NotFileSystem)?;
        let path = selected_path(&view, opening && !editable)?;
        let monitor = match host {
            Host::Folder | Host::Dialog => None,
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

/// Première fenêtre de cette classe, à n'importe quelle profondeur.
fn descendant(parent: HWND, class: &str, id: Option<i32>) -> Option<HWND> {
    struct Search<'a> {
        class: &'a str,
        id: Option<i32>,
        found: Option<HWND>,
    }
    unsafe extern "system" fn visit(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY : adresse de la structure locale ci-dessous, le temps de l'énumération.
        let search = unsafe { &mut *(search.0 as *mut Search) };
        let right_id = || unsafe { search.id.is_none_or(|id| GetDlgCtrlID(window) == id) };
        if class_is(window, &[search.class]) && right_id() {
            search.found = Some(window);
        }
        search.found.is_none().into()
    }
    let mut search = Search {
        class,
        id,
        found: None,
    };
    // SAFETY : `search` survit à l'appel, synchrone.
    let _ = unsafe {
        EnumChildWindows(
            Some(parent),
            Some(visit),
            LPARAM((&raw mut search) as isize),
        )
    };
    search.found
}

/// Texte d'un contrôle d'une autre application, sans attendre une application bloquée.
fn text_of(window: HWND) -> String {
    let mut buffer = [0u16; 1024];
    let mut length = 0;
    // SAFETY : tampon local dont la taille est transmise ; Windows copie le texte.
    unsafe {
        SendMessageTimeoutW(
            window,
            WM_GETTEXT,
            WPARAM(buffer.len()),
            LPARAM(buffer.as_mut_ptr() as isize),
            SMTO_ABORTIFHUNG,
            500,
            Some(&mut length),
        )
    };
    String::from_utf16_lossy(&buffer[..length.min(buffer.len())])
}

/// Dossier dont la barre d'adresse n'écrit que le nom, comme « Bureau ».
fn known_folder(address: &str) -> Option<PathBuf> {
    [
        FOLDERID_Desktop,
        FOLDERID_Documents,
        FOLDERID_Downloads,
        FOLDERID_Pictures,
        FOLDERID_Music,
        FOLDERID_Videos,
    ]
    .iter()
    .find_map(|id| {
        // SAFETY : chaînes allouées par le Shell, libérées après copie.
        unsafe {
            let item: IShellItem = SHGetKnownFolderItem(id, KF_FLAG_DEFAULT, None).ok()?;
            let text = |form| {
                let name = item.GetDisplayName(form).ok()?;
                let copy = OsString::from_wide(name.as_wide());
                CoTaskMemFree(Some(name.0.cast()));
                Some(copy)
            };
            let name = text(SIGDN_NORMALDISPLAY)?;
            let same = address.rsplit(": ").next() == name.to_str();
            same.then(|| text(SIGDN_FILESYSPATH)).flatten()
        }
    })
    .map(PathBuf::from)
}

fn extensions_hidden() -> bool {
    let (mut value, mut size) = (1u32, 4u32);
    // SAFETY : tampon de quatre octets pour une valeur DWORD.
    let _ = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
            w!("HideFileExt"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    value != 0
}

/// Élément choisi dans une boîte « Ouvrir ». Les interfaces Shell n'y sont accessibles que
/// de l'intérieur : lire l'adresse et le nom affichés évite d'injecter du code.
fn dialog_path(window: HWND) -> std::result::Result<PathBuf, SelectionError> {
    const ADDRESS: i32 = 1001;
    const MAX_NAMES: usize = 20_000;
    let lost = |e: windows::core::Error| SelectionError::Unavailable(e.message());
    let address = descendant(window, "ToolbarWindow32", Some(ADDRESS))
        .map(text_of)
        .unwrap_or_default();
    let folder = dialog::folder(&address)
        .or_else(|| known_folder(&address))
        .ok_or(SelectionError::NotFileSystem)?;
    let list = descendant(window, "SHELLDLL_DefView", None)
        .and_then(|view| child(view, w!("DirectUIHWND")))
        .ok_or(SelectionError::NotFileSystem)?;
    // SAFETY : interfaces COM valides sur ce thread ; les erreurs sont propagées.
    let shown = unsafe {
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL).map_err(lost)?;
        let root = automation.ElementFromHandle(list).map_err(lost)?;
        let selected = automation
            .CreatePropertyCondition(UIA_SelectionItemIsSelectedPropertyId, &VARIANT::from(true))
            .map_err(lost)?;
        let found = root
            .FindAll(TreeScope_Descendants, &selected)
            .map_err(lost)?;
        match found.Length().map_err(lost)? {
            0 => return Err(SelectionError::Empty),
            1 => {}
            _ => return Err(SelectionError::Multiple),
        }
        let name = found.GetElement(0).and_then(|e| e.CurrentName());
        name.map_err(lost)?.to_string()
    };
    let names: Vec<String> = std::fs::read_dir(&folder)
        .map_err(|e| SelectionError::Unavailable(e.to_string()))?
        .take(MAX_NAMES)
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    dialog::resolve(&shown, &names, extensions_hidden())
        .map(|name| folder.join(name))
        .ok_or(SelectionError::NotFileSystem)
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
