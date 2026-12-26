//! Lot P5 : installation et désinstallation complètes dans une racine jetable.
//! `RQUICKLOOK_TEST_ROOT` détourne dossiers et registre ; la vraie session est intacte.
#![cfg(windows)]
mod common;

use common::TempDir;
use std::path::Path;
use std::process::{Command, Output};

fn host(program: &Path, root: &Path, args: &[&str]) -> Output {
    Command::new(program)
        .args(args)
        .env("RQUICKLOOK_TEST_ROOT", root)
        .env("TEMP", root)
        .env("TMP", root)
        .output()
        .unwrap()
}

fn registry(root: &Path) -> String {
    let key = format!(
        r"HKCU\Software\RQuickLook-Test\{}",
        root.file_name().unwrap().to_string_lossy()
    );
    let output = Command::new("reg")
        .args(["query", &key, "/s"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).into_owned()
}

struct Key(String);
impl Drop for Key {
    fn drop(&mut self) {
        let _ = Command::new("reg").args(["delete", &self.0, "/f"]).output();
    }
}

#[test]
fn uninstall_leaves_nothing_behind() {
    let dir = TempDir::new("installation");
    let root = dir.path();
    let _key = Key(format!(
        r"HKCU\Software\RQuickLook-Test\{}",
        root.file_name().unwrap().to_string_lossy()
    ));
    let built = Path::new(env!("CARGO_BIN_EXE_rquicklook-host"));
    let installed = root.join(r"LOCALAPPDATA\Programs\RQuickLook\RQuickLook.exe");
    let shortcut = root.join(r"APPDATA\Microsoft\Windows\Start Menu\Programs\RQuickLook.lnk");
    let config = root.join(r"APPDATA\RQuickLook\config.txt");

    let out = host(built, root, &["--install"]);
    assert!(out.status.success(), "{out:?}");
    assert!(installed.exists() && shortcut.exists());
    // Installer n'active pas le démarrage automatique.
    let values = registry(root);
    assert!(values.contains("UninstallString") && !values.contains(r"\Run"));

    assert!(host(&installed, root, &["--autostart", "on"])
        .status
        .success());
    assert!(registry(root).contains(r"Programs\RQuickLook\RQuickLook.exe"));
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(&config, "theme = dark\n").unwrap();

    // Le programme installé se désinstalle lui-même, comme depuis les Paramètres.
    let out = host(&installed, root, &["--uninstall"]);
    assert!(out.status.success(), "{out:?}");
    assert!(!installed.parent().unwrap().exists());
    assert!(!shortcut.exists());
    let values = registry(root);
    assert!(
        !values.contains("UninstallString") && !values.contains("RQuickLook.exe"),
        "{values}"
    );
    // La configuration n'est effacée que sur demande explicite.
    assert!(config.exists());
    let out = host(built, root, &["--uninstall", "--purge"]);
    assert!(out.status.success(), "{out:?}");
    assert!(!config.parent().unwrap().exists());
}

#[test]
fn unknown_arguments_are_refused() {
    let dir = TempDir::new("arguments");
    let built = Path::new(env!("CARGO_BIN_EXE_rquicklook-host"));
    let out = host(built, dir.path(), &["--formater"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--preview"));
}

#[test]
fn a_copy_managed_by_setup_is_left_alone() {
    let dir = TempDir::new("setup");
    let folder = dir.path().join(r"LOCALAPPDATA\Programs\RQuickLook");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("unins000.exe"), b"").unwrap();
    std::fs::write(folder.join("RQuickLook.exe"), b"x").unwrap();
    let built = Path::new(env!("CARGO_BIN_EXE_rquicklook-host"));
    for command in ["--install", "--uninstall"] {
        assert_eq!(
            host(built, dir.path(), &[command]).status.code(),
            Some(2),
            "{command}"
        );
    }
    assert_eq!(std::fs::read(folder.join("RQuickLook.exe")).unwrap(), b"x");
}

/// Le Gestionnaire des tâches désactive un programme par une marque à part.
#[test]
fn autostart_clears_the_mark_left_by_the_task_manager() {
    let dir = TempDir::new("demarrage");
    let built = Path::new(env!("CARGO_BIN_EXE_rquicklook-host"));
    let root = format!(
        r"HKCU\Software\RQuickLook-Test\{}",
        dir.path().file_name().unwrap().to_string_lossy()
    );
    let _cleanup = Key(root.clone());
    // Sans marque, activer puis désactiver ne laisse rien.
    assert!(host(built, dir.path(), &["--autostart", "on"])
        .status
        .success());
    assert!(registry(dir.path()).contains("rquicklook-host"));

    let approved = format!(r"{root}\Explorer\StartupApproved\Run");
    let marked = Command::new("reg")
        .args(["add", &approved, "/v", "RQuickLook", "/t", "REG_BINARY"])
        .args(["/d", "030000000000000000000000", "/f"])
        .output()
        .unwrap();
    assert!(marked.status.success());
    assert!(host(built, dir.path(), &["--autostart", "on"])
        .status
        .success());
    assert!(!registry(dir.path()).contains("0300000000"));
    assert!(host(built, dir.path(), &["--autostart", "off"])
        .status
        .success());
    assert!(!registry(dir.path()).contains("rquicklook-host"));
}
