//! Boîte « Ouvrir un fichier » : retrouver un chemin à partir de ce qu'elle affiche.
//!
//! Windows n'y donne que l'adresse du dossier et le nom affiché, parfois sans extension.
//! Au moindre doute, aucun fichier n'est désigné et la touche reste native.
use std::path::{Path, PathBuf};

/// Dossier écrit dans la barre d'adresse : « Adresse : C:\Images ».
pub fn folder(address: &str) -> Option<PathBuf> {
    let drive = address.char_indices().find_map(|(i, c)| {
        let path = &address[i..];
        let drive = c.is_ascii_alphabetic() && path.get(1..3) == Some(":\\");
        (drive || path.starts_with("\\\\")).then_some(path)
    })?;
    Some(PathBuf::from(drive.trim_end()))
}

/// Fichier désigné par le nom affiché, s'il est le seul possible.
///
/// `hidden` : Windows masque les extensions connues.
pub fn resolve(shown: &str, names: &[String], hidden: bool) -> Option<String> {
    let mut matching = names.iter().filter(|name| {
        name.as_str() == shown
            || hidden
                && Path::new(name.as_str())
                    .file_stem()
                    .is_some_and(|stem| stem == shown)
    });
    let found = matching.next()?;
    matching.next().is_none().then(|| found.clone())
}
