//! Boîte « Ouvrir un fichier » : du texte affiché au chemin.
use rquicklook::dialog::{folder, resolve};
use std::path::PathBuf;

#[test]
fn the_folder_is_read_from_the_address() {
    let path = |t| folder(t).map(|p| p.to_string_lossy().into_owned());
    assert_eq!(path(r"Adresse : C:\Été 1").as_deref(), Some(r"C:\Été 1"));
    assert_eq!(
        path(r"Address: \\nas\photos").as_deref(),
        Some(r"\\nas\photos")
    );
    assert_eq!(folder(r"D:\"), Some(PathBuf::from(r"D:\")));
    for virtual_place in ["Adresse : Ce PC", "Adresse : Bibliothèques", "", "é:"] {
        assert_eq!(folder(virtual_place), None);
    }
}

#[test]
fn a_name_is_accepted_only_without_doubt() {
    let names = ["a.txt", "b.txt", "b.png", "c", "d.tar.gz"].map(String::from);
    let found = |shown, hidden| resolve(shown, &names, hidden);
    assert_eq!(found("a", true).as_deref(), Some("a.txt"));
    assert_eq!(found("a.txt", false).as_deref(), Some("a.txt"));
    // Extension non masquée : « a » ne désigne pas « a.txt ».
    assert_eq!(found("a", false), None);
    assert_eq!(found("b", true), None);
    assert_eq!(found("c", true).as_deref(), Some("c"));
    assert_eq!(found("d.tar", true).as_deref(), Some("d.tar.gz"));
    assert_eq!(found("z", true), None);
}
