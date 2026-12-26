//! Mise à jour depuis les publications GitHub, par WinHTTP et en HTTPS seulement.
//!
//! Aucune donnée n'est envoyée hors de la requête elle-même. Le programme téléchargé
//! n'est lancé que si son empreinte est celle publiée avec la version.
use crate::install;
use crate::paint::wide;
use rquicklook::lang::tr;
use rquicklook::update::{checksum, latest, may_attempt, Attempt, Version, PROJECT};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};
use std::{fs, io};
use windows::core::{w, PCWSTR};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};

#[cfg(target_arch = "x86_64")]
const ARCH: &str = "x64";
#[cfg(target_arch = "aarch64")]
const ARCH: &str = "arm64";
#[cfg(target_arch = "x86")]
const ARCH: &str = "x86";

const HOST: &str = "https://github.com";
/// Le programme d'installation pèse environ 3 Mo.
const MAX_SETUP: usize = 64 * 1024 * 1024;
const MAX_SUMS: usize = 64 * 1024;

pub enum Found {
    UpToDate,
    /// Version disponible, à installer soi-même (copie portable ou simple avis demandé).
    Available(Version),
    /// Programme d'installation vérifié, prêt à être lancé.
    Ready(PathBuf, Version),
}

/// Une copie portable n'a pas de programme d'installation à relancer.
fn is_installed() -> bool {
    std::env::current_exe().is_ok_and(|p| p.with_file_name("unins000.exe").exists())
}

fn download_folder() -> PathBuf {
    std::env::temp_dir().join("RQuickLook-update")
}

fn state_path() -> PathBuf {
    install::config_path().with_file_name("update.txt")
}

fn now() -> Duration {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
}

/// Retient l'essai avant de le faire : un échec ne doit pas se répéter à chaque lancement.
fn remember(version: Version) -> io::Result<()> {
    let path = state_path();
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let attempt = Attempt { version, at: now() };
    fs::write(path, attempt.to_string())
}

/// Dernière version publiée.
pub fn published() -> io::Result<Version> {
    let response = get("/WinstoneDev/RQuickLook/releases/latest", false, MAX_SUMS)?;
    response
        .location
        .as_deref()
        .and_then(latest)
        .ok_or_else(|| {
            io::Error::other(tr(
                "réponse inattendue de GitHub",
                "unexpected reply from GitHub",
            ))
        })
}

/// Cherche et, si `install`, télécharge. `asked` : à la demande de l'utilisateur.
pub fn check(install: bool, asked: bool) -> io::Result<Found> {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::Acquire) {
        return Ok(Found::UpToDate);
    }
    let result = search(install, asked);
    BUSY.store(false, Ordering::Release);
    result
}

fn search(install: bool, asked: bool) -> io::Result<Found> {
    // Reste de la mise à jour précédente.
    let _ = fs::remove_dir_all(download_folder());
    let version = published()?;
    if version <= Version::current() {
        return Ok(Found::UpToDate);
    }
    let last = fs::read_to_string(state_path())
        .ok()
        .and_then(|text| Attempt::parse(&text));
    if !asked && !may_attempt(last, version, now()) {
        return Ok(Found::UpToDate);
    }
    if !install || !is_installed() {
        remember(version)?;
        return Ok(Found::Available(version));
    }
    download(version).map(|path| Found::Ready(path, version))
}

fn download(version: Version) -> io::Result<PathBuf> {
    let name = format!("RQuickLook-{version}-setup-{ARCH}.exe");
    let base = format!("/WinstoneDev/RQuickLook/releases/download/v{version}");
    let sums = get(&format!("{base}/SHA256SUMS.txt"), true, MAX_SUMS)?.body;
    let refused = || {
        io::Error::other(tr(
            "empreinte du téléchargement incorrecte",
            "the download does not match its checksum",
        ))
    };
    let expected = checksum(&String::from_utf8_lossy(&sums), &name).ok_or_else(refused)?;
    let setup = get(&format!("{base}/{name}"), true, MAX_SETUP)?.body;
    if sha256(&setup)? != expected {
        return Err(refused());
    }
    let folder = download_folder();
    fs::create_dir_all(&folder)?;
    let path = folder.join(name);
    fs::write(&path, setup)?;
    Ok(path)
}

fn sha256(data: &[u8]) -> io::Result<[u8; 32]> {
    let mut hash = [0; 32];
    // SAFETY : tampons locaux, algorithme fourni par Windows.
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash) }.ok()?;
    Ok(hash)
}

/// Lance l'installation silencieuse. Elle ferme cette instance puis en ouvre une neuve.
pub fn launch(setup: &PathBuf, version: Version) -> io::Result<()> {
    remember(version)?;
    std::process::Command::new(setup)
        .args([
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            // Garder les choix faits depuis l'installation.
            "/MERGETASKS=!autostart,!desktop",
            &format!("/UPDATEFROM={}", Version::current()),
        ])
        .spawn()
        .map(drop)
}

/// Ouvre la page de la dernière version dans le navigateur.
pub fn open_page() {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let address = wide(&format!("{PROJECT}/releases/latest"));
    // SAFETY : chaînes valides pendant l'appel ; adresse constante.
    unsafe { ShellExecuteW(None, w!("open"), &address, None, None, SW_SHOWNORMAL) };
}

struct Handle(*mut core::ffi::c_void);

impl Handle {
    fn new(raw: *mut core::ffi::c_void) -> io::Result<Self> {
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(raw))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY : poignée WinHTTP valide, fermée une seule fois.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

struct Response {
    location: Option<String>,
    body: Vec<u8>,
}

/// `follow` : suivre les redirections (toujours en HTTPS) et exiger un succès.
fn get(path: &str, follow: bool, limit: usize) -> io::Result<Response> {
    let agent = wide(concat!("RQuickLook/", env!("CARGO_PKG_VERSION")));
    let host = wide(HOST.trim_start_matches("https://"));
    // SAFETY : poignées détenues par `Handle`, fermées dans l'ordre inverse ; tampons locaux.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            &agent,
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            None,
            None,
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 15_000, 30_000)?;
        let server = Handle::new(WinHttpConnect(session.0, &host, 443, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            server.0,
            w!("GET"),
            &wide(path),
            None,
            None,
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        // Aucun cookie ni identifiant Windows envoyé.
        let mut disabled = WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        if !follow {
            disabled |= WINHTTP_DISABLE_REDIRECTS;
        }
        let option = disabled.to_le_bytes();
        WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&option),
        )?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut size,
            std::ptr::null_mut(),
        )?;
        if follow && status != 200 {
            return Err(io::Error::other(format!("GitHub : {status}")));
        }
        let mut text = [0u16; 512];
        let mut size = size_of_val(&text) as u32;
        let location = WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_LOCATION,
            PCWSTR::null(),
            Some(text.as_mut_ptr().cast()),
            &mut size,
            std::ptr::null_mut(),
        )
        .ok()
        .map(|()| String::from_utf16_lossy(&text[..size as usize / 2]));
        let mut body = Vec::new();
        let mut buffer = vec![0u8; 64 * 1024];
        if !follow {
            return Ok(Response { location, body });
        }
        loop {
            let mut read = 0;
            let length = buffer.len() as u32;
            WinHttpReadData(request.0, buffer.as_mut_ptr().cast(), length, &mut read)?;
            if read == 0 {
                break;
            }
            if body.len() + read as usize > limit {
                return Err(io::Error::other(tr(
                    "réponse trop grande",
                    "reply too large",
                )));
            }
            body.extend_from_slice(&buffer[..read as usize]);
        }
        Ok(Response { location, body })
    }
}
