//! Lot P4 : le vrai processus isolé face à des fichiers valides, corrompus et hostiles.
#![cfg(windows)]
mod common;

use common::{noise, TempDir};
use rquicklook::preview::{Bitmap, PreviewError};
use rquicklook::wire;
use std::fs::File;
use std::path::Path;
use std::process::{Command, Stdio};

/// Deux pages : 200 × 100 puis 100 × 200 points, la première avec un carré noir.
fn pdf() -> Vec<u8> {
    let content = "0 0 100 100 re f";
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        "<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2>>".into(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]/Contents 5 0 R>>".into(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 100 200]>>".into(),
        format!("<</Length {}>>stream\n{content}\nendstream", content.len()),
    ];
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out += &format!("{} 0 obj{o}endobj\n", i + 1);
    }
    let xref = out.len();
    out += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for o in offsets {
        out += &format!("{o:010} 00000 n \n");
    }
    out += &format!(
        "trailer<</Size {}/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF",
        objects.len() + 1
    );
    out.into_bytes()
}

/// BMP 24 bits : première rangée rouge, le reste blanc.
fn bmp(width: i32, height: i32) -> Vec<u8> {
    let stride = (width as usize * 3).div_ceil(4) * 4;
    let mut out = b"BM\0\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0".to_vec();
    out.extend(width.to_le_bytes());
    out.extend(height.to_le_bytes());
    out.extend([1, 0, 24, 0]);
    out.resize(54, 0);
    for y in (0..height).rev() {
        let mut row = vec![255u8; stride];
        if y == 0 {
            for p in row.chunks_mut(3).take(width as usize) {
                p.copy_from_slice(&[0, 0, 255]);
            }
        }
        out.extend(row);
    }
    out
}

fn worker(mode: &str, page: u32, edge: u32, path: &Path) -> Result<Bitmap, PreviewError> {
    let output = Command::new(env!("CARGO_BIN_EXE_rquicklook-host"))
        .args(["--worker", mode])
        .args([page.to_string(), edge.to_string()])
        .args(["100000000", "16000000"])
        .arg(path)
        .stdin(File::open(path).unwrap())
        .stdout(Stdio::piped())
        .output()
        .unwrap();
    eprintln!("{}", String::from_utf8_lossy(&output.stderr));
    wire::read(&mut &output.stdout[..], 16_000_000)
}

fn pixel(b: &Bitmap, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * b.width + x) * 4) as usize;
    b.pixels[at..at + 4].try_into().unwrap()
}

#[test]
fn images_are_decoded_and_reduced() {
    let dir = TempDir::new("image");
    let path = dir.file("a.bmp", &bmp(400, 200));
    let full = worker("image", 0, 1000, &path).unwrap();
    assert_eq!((full.width, full.height), (400, 200));
    assert_eq!(pixel(&full, 5, 0), [0, 0, 255, 255]);
    assert_eq!(pixel(&full, 5, 100), [255; 4]);
    let small = worker("image", 0, 100, &path).unwrap();
    assert_eq!((small.width, small.height), (100, 50));
    assert_eq!(small.source, (400, 200));
}

#[test]
fn pdf_pages_are_rendered() {
    let dir = TempDir::new("pdf");
    let path = dir.file("a.pdf", &pdf());
    let first = worker("pdf", 0, 400, &path).unwrap();
    assert_eq!((first.width, first.height, first.pages), (400, 200, 2));
    assert_eq!(pixel(&first, 50, 100), [0, 0, 0, 255]);
    assert_eq!(pixel(&first, 350, 100), [255; 4]);
    let second = worker("pdf", 1, 400, &path).unwrap();
    assert_eq!((second.width, second.height, second.page), (200, 400, 1));
    // Une page hors limites retombe sur la dernière.
    assert_eq!(worker("pdf", 99, 400, &path).unwrap().page, 1);
}

#[test]
fn corrupt_documents_only_produce_errors() {
    let dir = TempDir::new("corrompu");
    let valid = pdf();
    let mut cases = vec![
        b"%PDF-1.7".to_vec(),
        valid[..valid.len() / 2].to_vec(),
        [b"%PDF-1.7\n".to_vec(), noise(1, 20_000)].concat(),
    ];
    for seed in 0..5 {
        let mut bytes = valid.clone();
        for pair in noise(seed, 40).chunks(2) {
            let at = usize::from(pair[0]) * bytes.len() / 256;
            bytes[at] = pair[1];
        }
        cases.push(bytes);
    }
    for (i, bytes) in cases.iter().enumerate() {
        let path = dir.file(&format!("{i}.pdf"), bytes);
        let result = worker("pdf", 0, 200, &path);
        if i < 3 {
            assert!(
                matches!(result, Err(PreviewError::Corrupt(_))),
                "{i}: {result:?}"
            );
        }
    }
    let path = dir.file("x.png", b"\x89PNG\r\n\x1a\nrien");
    assert!(worker("image", 0, 200, &path).is_err());
}

/// Parcours complet : l'hôte lance le processus restreint, puis l'arrête.
#[test]
fn sandboxed_child_works_and_is_confined() {
    let output = Command::new(env!("CARGO_BIN_EXE_rquicklook-host"))
        .arg("--self-test")
        .output()
        .unwrap();
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{report}");
    for line in [
        "decodage: ok",
        "pdf: ok",
        "documents, integrite: basse",
        "documents, ecriture utilisateur: refusee",
        "documents, processus enfant: refuse",
        "documents, lecture utilisateur: refusee",
        "documents, reseau: refuse",
        "vignettes, integrite: basse",
        "vignettes, ecriture utilisateur: refusee",
        "vignettes, processus enfant: refuse",
        "delai: interrompu",
        "annulation: interrompue",
        "animation: ",
    ] {
        assert!(report.contains(line), "{line} absent de :\n{report}");
    }
    assert!(!report.contains("ECHEC"), "{report}");
}

/// La vignette du Shell doit porter le contenu du fichier, pas une icône ni un aplat.
#[test]
fn shell_thumbnail_shows_the_file() {
    let dir = TempDir::new("vignette");
    let mut bytes = bmp(400, 200);
    // Moitié gauche bleue : les pixels BMP sont en BGR.
    for row in bytes[54..].chunks_mut(1200) {
        for p in row[..600].chunks_mut(3) {
            p.copy_from_slice(&[255, 0, 0]);
        }
    }
    let path = dir.file("a.bmp", &bytes);
    let b = worker("thumbnail", 0, 256, &path).unwrap();
    let (y, w) = (b.height / 2, b.width);
    let left = pixel(&b, w / 4, y);
    let right = pixel(&b, w * 3 / 4, y);
    assert!(left[0] > 200 && left[2] < 60, "{left:?}");
    assert!(right.iter().all(|c| *c > 200), "{right:?}");
}
