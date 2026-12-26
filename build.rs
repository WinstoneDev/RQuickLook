//! Icône, informations de version et manifeste (échelle par écran, chemins longs).
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets");
    // Chargées à l'usage : inutiles au repos, et mfplat manque aux éditions N de Windows.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        for dll in ["mfplat.dll", "d3d11.dll", "winhttp.dll"] {
            println!("cargo:rustc-link-arg-bin=rquicklook-host=/DELAYLOAD:{dll}");
        }
        println!("cargo:rustc-link-arg-bin=rquicklook-host=delayimp.lib");
    }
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
