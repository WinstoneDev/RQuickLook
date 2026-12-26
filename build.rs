//! Icône, informations de version et manifeste (échelle par écran, chemins longs).
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets");
    #[cfg(windows)]
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("assets/rquicklook.ico")
            .set_manifest_file("assets/rquicklook.manifest")
            .set("ProductName", "RQuickLook")
            .set("FileDescription", "RQuickLook")
            .set("LegalCopyright", "Licence MIT");
        // Sans SDK Windows, l'application reste utilisable avec une icône générique.
        if let Err(e) = resource.compile() {
            println!("cargo:warning=Ressources Windows non embarquées : {e}");
        }
    }
}
