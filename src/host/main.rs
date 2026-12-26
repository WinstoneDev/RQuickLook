//! Application Windows : résidente par défaut, ou commande ponctuelle.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod accessibility;
#[cfg(windows)]
mod animation;
#[cfg(windows)]
mod clipboard;
#[cfg(windows)]
mod content;
#[cfg(windows)]
mod explorer;
#[cfg(windows)]
mod install;
#[cfg(windows)]
mod keyboard;
#[cfg(windows)]
mod paint;
#[cfg(windows)]
mod player;
#[cfg(windows)]
mod sandbox;
#[cfg(windows)]
mod selftest;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod update;
#[cfg(windows)]
mod video;
#[cfg(windows)]
mod window;
#[cfg(windows)]
mod worker;

#[cfg(windows)]
use rquicklook::{lang::tr, update::Version};

#[cfg(windows)]
const HELP: &str = "\
rquicklook-host                    rester en attente de la touche d’aperçu
rquicklook-host --preview FICHIER  afficher un fichier puis quitter
rquicklook-host --install          installer pour l’utilisateur courant
rquicklook-host --uninstall [--purge]
rquicklook-host --autostart on|off
rquicklook-host --quit             fermer l’instance active
rquicklook-host --check-update     comparer avec la dernière version publiée
rquicklook-host --self-test        vérifier l’isolation du décodage
Option : --trace FICHIER           noter les latences en millisecondes";

#[cfg(windows)]
const HELP_EN: &str = "\
rquicklook-host                    wait for the preview key
rquicklook-host --preview FILE     show one file, then quit
rquicklook-host --install          install for the current user
rquicklook-host --uninstall [--purge]
rquicklook-host --autostart on|off
rquicklook-host --quit             close the running instance
rquicklook-host --check-update     compare with the latest published version
rquicklook-host --self-test        check that decoding is isolated
Option: --trace FILE               record latencies in milliseconds";

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let mut args: Vec<&str> = args.iter().map(String::as_str).collect();
    // Le processus de décodage ne doit rien initialiser d'autre.
    match args[..] {
        ["--worker", "probe", target, readable, port] => {
            std::process::exit(selftest::probe(target, readable, port))
        }
        ["--worker", "hang"] => loop {
            std::thread::park();
        },
        ["--worker", "play", ref rest @ ..] => std::process::exit(video::main(rest)),
        ["--worker", "animate", ref rest @ ..] => std::process::exit(animation::main(rest)),
        ["--worker", "words", page] => std::process::exit(worker::words(page)),
        ["--worker", ref rest @ ..] => std::process::exit(worker::main(rest)),
        _ => {}
    }
    let (config, _) = rquicklook::config::Config::load(&install::config_path());
    rquicklook::lang::set(install::language(&config));
    let help = tr(HELP, HELP_EN);
    let mut trace = None;
    if let Some(at) = args.iter().position(|a| *a == "--trace") {
        trace = args.get(at + 1).map(std::path::PathBuf::from);
        args.drain(at..args.len().min(at + 2));
    }
    let io = |result: std::io::Result<()>| result.map_err(|e| e.to_string());
    let ui = |mode| window::run(mode, trace.clone()).map_err(|e| e.to_string());
    let result = match args[..] {
        [] => match already_running() {
            true => Err(tr(
                "RQuickLook est déjà actif dans la zone de notification.",
                "RQuickLook is already running in the notification area.",
            )
            .into()),
            false => ui(window::Mode::Resident(None)),
        },
        // Lancé par le programme d'installation après une mise à jour silencieuse.
        ["--updated", from] => match already_running() {
            true => Ok(()),
            false => ui(window::Mode::Resident(Version::parse(from))),
        },
        ["--check-update"] => io(update::published().map(|version| {
            message(&format!("{} / {version}", Version::current()), false);
        })),
        ["--preview", path] => std::path::absolute(path)
            .map_err(|e| e.to_string())
            .and_then(|path| ui(window::Mode::Once(path))),
        ["--install"] => io(install::install()),
        ["--uninstall"] => io(install::uninstall(false)),
        ["--uninstall", "--purge"] => io(install::uninstall(true)),
        ["--quit"] => io(install::quit()),
        // Appelé par le désinstalleur.
        ["--clean"] => io(install::clean()),
        ["--autostart", "on"] => io(install::set_autostart(true)),
        ["--autostart", "off"] => io(install::set_autostart(false)),
        ["--self-test"] => std::process::exit(selftest::main()),
        ["--help"] => {
            message(help, false);
            Ok(())
        }
        _ => Err(format!(
            "{}\n\n{help}",
            tr("Arguments non reconnus.", "Unknown arguments.")
        )),
    };
    if let Err(text) = result {
        message(&text, true);
        std::process::exit(2);
    }
}

/// Une seule instance résidente par session ; le verrou vit autant que le processus.
#[cfg(windows)]
fn already_running() -> bool {
    // Un essai cohabite avec la copie installée sur la machine de développement.
    if install::is_test() {
        return false;
    }
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;
    // SAFETY : mutex nommé, volontairement jamais libéré avant la fin du processus.
    unsafe {
        let mutex = CreateMutexW(None, false, windows::core::w!(r"Local\RQuickLook.Resident"));
        mutex.is_ok() && GetLastError() == ERROR_ALREADY_EXISTS
    }
}

/// Texte vers la sortie redirigée si elle existe, sinon dans une boîte de dialogue.
#[cfg(windows)]
fn message(text: &str, error: bool) {
    use std::io::Write;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, MB_ICONERROR, MB_ICONINFORMATION, MB_OK,
    };
    let mut out = std::io::stderr();
    if !out.as_raw_handle().is_null() && writeln!(out, "{text}").is_ok() {
        return;
    }
    let icon = if error {
        MB_ICONERROR
    } else {
        MB_ICONINFORMATION
    };
    // SAFETY : chaînes valides pendant l'appel.
    unsafe {
        MessageBoxW(
            None,
            &paint::wide(text),
            windows::core::w!("RQuickLook"),
            MB_OK | icon,
        )
    };
}

#[cfg(not(windows))]
fn main() {
    eprintln!(
        "L’application d’aperçu exige Windows. Le diagnostic reste disponible : rquicklook --help"
    );
    std::process::exit(2);
}
