#![forbid(unsafe_code)]
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

use std::io::Read;
pub fn preview(data: &[u8]) -> String {
    let bytes = &data[..data.len().min(65536)];
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return "Image PNG".into();
    }
    if bytes.starts_with(b"%PDF-") {
        return "Document PDF".into();
    }
    if bytes.contains(&0) {
        return "Fichier binaire".into();
    }
    let mut out: String = String::from_utf8_lossy(bytes)
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    if data.len() > 65536 {
        out.push_str("\n[… extrait limité …]")
    }
    out
}
pub fn run(a: &[String]) -> Result<String, String> {
    if a.is_empty() {
        return Err("Arguments manquants".into());
    }
    let f = std::fs::File::open(&a[0]).map_err(err)?;
    if !f.metadata().map_err(err)?.is_file() {
        return Err("Fichier requis".into());
    }
    let mut b = Vec::new();
    f.take(65537).read_to_end(&mut b).map_err(err)?;
    Ok(preview(&b))
}
