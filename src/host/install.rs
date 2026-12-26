//! Installation par utilisateur, sans droits d'administrateur, entièrement réversible.
//!
//! Éléments créés, et tous retirés par `--uninstall` : le programme, un raccourci du
//! menu Démarrer, une entrée « Applications installées » et, si demandé, une valeur Run.
//!
//! ADAPTATEUR DE TEST : `RQUICKLOOK_TEST_ROOT` redirige fichiers et registre vers un
//! dossier et une clé jetables, pour que les tests ne touchent pas à la vraie session.
use crate::paint::wide;
use crate::window;
use rquicklook::config::Config;
use rquicklook::lang::{tr, Lang};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use std::{fs, io};
use windows::core::{w, Interface, HSTRING};
use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, FILETIME, LPARAM, SYSTEMTIME, WIN32_ERROR, WPARAM,
};
use windows::Win32::Globalization::{
    GetDateFormatEx, GetTimeFormatEx, GetUserDefaultUILanguage, DATE_SHORTDATE, TIME_NOSECONDS,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_APP};

pub const WM_QUIT_REQUEST: u32 = WM_APP + 10;
const NAME: &str = "RQuickLook";
const PROGRAM: &str = "RQuickLook.exe";

struct Places {
    program: PathBuf,
    config: PathBuf,
    shortcut: PathBuf,
    /// Préfixe de registre sous HKCU, terminé par `\`.
    registry: String,
    test: bool,
}

impl Places {
    fn current() -> Self {
        let test = std::env::var_os("RQUICKLOOK_TEST_ROOT").map(PathBuf::from);
        let folder = |variable: &str| {
            test.clone()
                .map(|root| root.join(variable))
                .or_else(|| std::env::var_os(variable).map(PathBuf::from))
                .unwrap_or_default()
        };
        let registry = match &test {
            Some(root) => {
                let id = root.file_name().unwrap_or_default().to_string_lossy();
                format!(r"Software\RQuickLook-Test\{id}\")
            }
            None => r"Software\Microsoft\Windows\CurrentVersion\".into(),
        };
        let roaming = folder("APPDATA");
        Self {
            program: folder("LOCALAPPDATA").join("Programs").join(NAME),
            config: roaming.join(NAME),
            shortcut: roaming
                .join(r"Microsoft\Windows\Start Menu\Programs")
                .join(format!("{NAME}.lnk")),
            registry,
            test: test.is_some(),
        }
    }
    fn run_key(&self) -> String {
        format!("{}Run", self.registry)
    }
    /// Où Windows note les programmes que l'utilisateur a désactivés au démarrage.
    fn approved_key(&self) -> String {
        format!(r"{}Explorer\StartupApproved\Run", self.registry)
    }
    fn uninstall_key(&self) -> String {
        format!(r"{}Uninstall\{NAME}", self.registry)
    }
}

/// Vrai quand fichiers et registre sont détournés pour un essai.
pub fn is_test() -> bool {
    Places::current().test
}

/// Langue choisie, ou celle de Windows.
pub fn language(config: &Config) -> Lang {
    const FRENCH: u16 = 0x0C;
    // SAFETY : lecture d'un réglage. Les dix bits bas désignent la langue, sans le pays.
    let system = unsafe { GetUserDefaultUILanguage() } & 0x3FF;
    config.language.resolve(system == FRENCH)
}

pub fn config_path() -> PathBuf {
    Places::current().config.join("config.txt")
}

fn check(code: WIN32_ERROR) -> io::Result<()> {
    if code == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    code.ok().map_err(io::Error::other)
}

fn set_text(key: &str, name: &str, value: &str) -> io::Result<()> {
    let data: Vec<u16> = value.encode_utf16().chain([0]).collect();
    // SAFETY : tampon terminé par zéro, taille donnée en octets.
    check(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &wide(key),
            &wide(name),
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            (data.len() * 2) as u32,
        )
    })
}

fn set_number(key: &str, name: &str, value: u32) -> io::Result<()> {
    // SAFETY : valeur DWORD de quatre octets.
    check(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &wide(key),
            &wide(name),
            REG_DWORD.0,
            Some((&raw const value).cast()),
            4,
        )
    })
}

/// Vrai si Windows lancera vraiment le programme.
pub fn autostart() -> bool {
    let places = Places::current();
    // SAFETY : test de présence, sans tampon.
    let declared = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &wide(&places.run_key()),
            &wide(NAME),
            RRF_RT_REG_SZ,
            None,
            None,
            None,
        )
    }
    .is_ok();
    declared && !disabled_by_windows(&places)
}

/// Désactivé dans les Paramètres ou le Gestionnaire des tâches : la valeur Run demeure,
/// mais le premier octet de cette marque devient impair.
fn disabled_by_windows(places: &Places) -> bool {
    let (mut mark, mut size) = ([0u8; 12], 12u32);
    // SAFETY : tampon local dont la taille est transmise.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &wide(&places.approved_key()),
            &wide(NAME),
            RRF_RT_REG_BINARY,
            None,
            Some(mark.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    read.is_ok() && mark[0] & 1 == 1
}

pub fn set_autostart(on: bool) -> io::Result<()> {
    let places = Places::current();
    // Sans marque, Windows suit la valeur Run. Une ancienne désactivation l'emporterait.
    let approved = wide(&places.approved_key());
    // SAFETY : suppression d'une valeur nommée ; son absence est acceptée.
    check(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &approved, &wide(NAME)) })?;
    if on {
        // La copie qui tourne : le dossier d'installation est au choix de l'utilisateur.
        let program = std::env::current_exe()?;
        return set_text(
            &places.run_key(),
            NAME,
            &format!("\"{}\"", program.display()),
        );
    }
    // SAFETY : suppression d'une valeur nommée ; son absence est acceptée.
    check(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &wide(&places.run_key()), &wide(NAME)) })
}

pub fn install() -> io::Result<()> {
    let places = Places::current();
    refuse_setup(&places)?;
    stop_running(&places)?;
    fs::create_dir_all(&places.program)?;
    let target = places.program.join(PROGRAM);
    let source = std::env::current_exe()?;
    if source != target {
        fs::copy(source, &target)?;
    }
    create_shortcut(&places.shortcut, &target)?;
    let key = places.uninstall_key();
    let quoted = format!("\"{}\"", target.display());
    set_text(&key, "DisplayName", NAME)?;
    set_text(&key, "DisplayVersion", env!("CARGO_PKG_VERSION"))?;
    set_text(&key, "DisplayIcon", &quoted)?;
    set_text(&key, "InstallLocation", &places.program.to_string_lossy())?;
    set_text(&key, "UninstallString", &format!("{quoted} --uninstall"))?;
    set_number(&key, "NoModify", 1)?;
    set_number(&key, "NoRepair", 1)
}

/// Retire tout, même après une installation partielle. `purge` efface aussi la configuration.
pub fn uninstall(purge: bool) -> io::Result<()> {
    let places = Places::current();
    refuse_setup(&places)?;
    stop_running(&places)?;
    let mut first_error = Ok(());
    let mut keep = |result: io::Result<()>| {
        if first_error.is_ok() {
            first_error = result;
        }
    };
    keep(set_autostart(false));
    keep(absent_ok(fs::remove_file(&places.shortcut)));
    // SAFETY : suppression de notre propre clé.
    keep(check(unsafe {
        RegDeleteTreeW(HKEY_CURRENT_USER, &wide(&places.uninstall_key()))
    }));
    keep(remove_program(&places.program));
    if !places.test {
        keep(clean());
    }
    if purge {
        keep(absent_ok(fs::remove_dir_all(&places.config)));
    }
    first_error
}

/// Retire ce que Windows garde pour le décodage isolé.
pub fn clean() -> io::Result<()> {
    crate::sandbox::remove_profile().map_err(io::Error::other)
}

/// Ferme l'instance résidente. Utilisé par le programme d'installation.
pub fn quit() -> io::Result<()> {
    stop_running(&Places::current())
}

/// Une copie gérée par le programme d'installation a son propre désinstalleur :
/// la modifier d'ici laisserait une entrée orpheline dans les Paramètres.
fn refuse_setup(places: &Places) -> io::Result<()> {
    let running = std::env::current_exe()?;
    let folders = [Some(places.program.as_path()), running.parent()];
    if folders
        .into_iter()
        .flatten()
        .any(|folder| folder.join("unins000.exe").exists())
    {
        return Err(io::Error::other(tr(
            "RQuickLook a été installé par son programme d’installation. \
                 Utilisez Paramètres > Applications.",
            "RQuickLook was installed by its setup program. \
                 Use Settings > Apps.",
        )));
    }
    Ok(())
}

fn absent_ok(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Un programme en cours ne peut pas s'effacer mais peut être déplacé : il part dans le
/// dossier temporaire, que Windows nettoie, et le dossier d'installation disparaît.
fn remove_program(folder: &Path) -> io::Result<()> {
    let program = folder.join(PROGRAM);
    if fs::remove_file(&program).is_err() && program.exists() {
        let aside = format!("{NAME}-{}.old", std::process::id());
        fs::rename(&program, std::env::temp_dir().join(aside))?;
    }
    absent_ok(fs::remove_dir(folder))
}

/// Demande à l'instance résidente de se fermer et attend la fin de sa fenêtre.
fn stop_running(places: &Places) -> io::Result<()> {
    if places.test {
        return Ok(());
    }
    let limit = Instant::now() + Duration::from_secs(5);
    // SAFETY : recherche de notre classe de fenêtre et message sans pointeur.
    while let Ok(window) = unsafe { FindWindowW(window::CLASS, None) } {
        let _ = unsafe { PostMessageW(Some(window), WM_QUIT_REQUEST, WPARAM(0), LPARAM(0)) };
        if Instant::now() > limit {
            return Err(io::Error::other(tr(
                "RQuickLook ne se ferme pas",
                "RQuickLook does not close",
            )));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

fn create_shortcut(path: &Path, target: &Path) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    // SAFETY : objets COM locaux et chaînes valides pendant les appels.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(target.as_os_str()))?;
        link.SetDescription(tr(
            w!("Aperçu instantané depuis l’Explorateur"),
            w!("Instant preview from Explorer"),
        ))?;
        link.cast::<IPersistFile>()?
            .Save(&HSTRING::from(path.as_os_str()), true)?;
    }
    Ok(())
}

/// Date et heure courtes selon les réglages régionaux.
pub fn local_date(time: SystemTime) -> Option<String> {
    /// Secondes entre 1601 (Windows) et 1970 (Unix).
    const EPOCH: u64 = 11_644_473_600;
    let unix = time.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    let ticks = (unix.as_secs() + EPOCH) * 10_000_000;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let (mut date, mut clock) = ([0u16; 64], [0u16; 64]);
    // SAFETY : structures et tampons locaux.
    let (d, t) = unsafe {
        FileTimeToSystemTime(&file, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
        (
            GetDateFormatEx(
                None,
                DATE_SHORTDATE,
                Some(&local),
                None,
                Some(&mut date),
                None,
            ),
            GetTimeFormatEx(None, TIME_NOSECONDS, Some(&local), None, Some(&mut clock)),
        )
    };
    let text = |buffer: &[u16], length: i32| {
        String::from_utf16_lossy(&buffer[..(length.max(1) - 1) as usize])
    };
    Some(format!("{} {}", text(&date, d), text(&clock, t)))
}
