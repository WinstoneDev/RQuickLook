//! `--self-test` : vérifie sur cette machine que le confinement est réel.
//!
//! Le mode `--worker probe` exécute, depuis le processus confiné, des actions
//! qui doivent échouer. Il n'existe que pour ce contrôle.
use crate::sandbox::{Child, Sandbox, Walls};
use rquicklook::preview::{PreviewError, Request};
use rquicklook::provider::{Budget, CancelToken, DecodeMode, Decoder, Source};
use rquicklook::sniff::Format;
use std::io::{Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{
    GetSidSubAuthority, GetTokenInformation, TokenIntegrityLevel, TOKEN_MANDATORY_LABEL,
    TOKEN_QUERY,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// Une page blanche. L'absence de table des références est tolérée par les lecteurs.
const PDF: &[u8] = b"%PDF-1.4
1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 100 100]>>endobj
trailer<</Size 4/Root 1 0 R>>
%%EOF";

/// Une page qui porte « Bonjour ».
const PDF_TEXT: &[u8] = b"%PDF-1.4
1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 400 200]/Contents 5 0 R/Resources<</Font<</F 4 0 R>>>>>>endobj
4 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>endobj
5 0 obj<</Length 37>>stream
BT /F 40 Tf 60 90 Td (Bonjour) Tj ET 
endstream endobj
trailer<</Size 6/Root 1 0 R>>
%%EOF";

/// Deux images d'un pixel, à un dixième de seconde.
const GIF: &[u8] = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff\
!\xf9\x04\0\x0a\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\
!\xf9\x04\0\x0a\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02\x4c\x01\0;";

/// Une seconde de silence, en WAV.
fn silence() -> Vec<u8> {
    let mut out = b"RIFF".to_vec();
    out.extend(16_036u32.to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    out.extend(8000u32.to_le_bytes());
    out.extend(16_000u32.to_le_bytes());
    out.extend(b"\x02\0\x10\0data");
    out.extend(16_000u32.to_le_bytes());
    out.resize(16_044, 0);
    out
}

/// AVI non compressé : dix images grises de 16 × 16 en une seconde.
fn tiny_video() -> Vec<u8> {
    const FRAME: u32 = 16 * 16 * 3;
    fn chunk(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = name.to_vec();
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
        out
    }
    let words = |v: &[u32]| v.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
    let main = words(&[100_000, 0, 0, 0x10, 10, 0, 1, FRAME, 16, 16, 0, 0, 0, 0]);
    let mut stream = b"vidsDIB ".to_vec();
    stream.extend(words(&[
        0,
        0,
        0,
        1,
        10,
        0,
        10,
        FRAME,
        u32::MAX,
        0,
        0,
        0x10_0010,
    ]));
    let format = words(&[40, 16, 16, 0x18_0001, 0, FRAME, 0, 0, 0, 0]);
    let track = [
        b"strl".to_vec(),
        chunk(b"strh", &stream),
        chunk(b"strf", &format),
    ]
    .concat();
    let header = [
        b"hdrl".to_vec(),
        chunk(b"avih", &main),
        chunk(b"LIST", &track),
    ]
    .concat();
    let frame = chunk(b"00db", &[128; FRAME as usize]);
    let index: Vec<u8> = (0..10)
        .flat_map(|i| [b"00db".to_vec(), words(&[16, 4 + i * (FRAME + 8), FRAME])].concat())
        .collect();
    let body = [
        b"AVI ".to_vec(),
        chunk(b"LIST", &header),
        chunk(b"LIST", &[b"movi".to_vec(), frame.repeat(10)].concat()),
        chunk(b"idx1", &index),
    ]
    .concat();
    chunk(b"RIFF", &body)
}

pub fn main() -> i32 {
    match run() {
        Ok(report) => {
            print!("{report}");
            i32::from(["autorise", "ECHEC"].iter().any(|bad| report.contains(bad)))
        }
        Err(e) => {
            println!("ECHEC : {e}");
            1
        }
    }
}

fn run() -> std::io::Result<String> {
    let folder = std::env::temp_dir().join(format!("rquicklook-selftest-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let result = checks(&folder);
    let _ = std::fs::remove_dir_all(&folder);
    result
}

fn checks(folder: &Path) -> std::io::Result<String> {
    let image = folder.join("a.bmp");
    let mut bmp =
        b"BM\0\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x01\0\0\0\x01\0\0\0\x01\0\x18\0".to_vec();
    bmp.resize(58, 0);
    std::fs::write(&image, bmp)?;

    let decode = |mode, budget: Budget, cancel: &CancelToken| {
        let source = Source {
            path: image.clone(),
            file: std::fs::File::open(&image)?,
            size: 58,
            head: Vec::new(),
            format: Format::Bmp,
        };
        let request = Request {
            generation: 1,
            path: image.clone(),
            page: 0,
            max_edge: 100,
            allow_download: false,
        };
        std::io::Result::Ok(Sandbox::default().decode(mode, &source, &request, &budget, cancel))
    };
    let mut report = String::new();
    let start = Instant::now();
    let decoded = decode(
        DecodeMode::Image,
        Budget::default(),
        &CancelToken::default(),
    )?;
    let elapsed = start.elapsed();
    report += &match decoded {
        Ok(_) => format!("decodage: ok ({} ms)\n", elapsed.as_millis()),
        Err(e) => format!("decodage: ECHEC {e}\n"),
    };

    // Le moteur PDF passe par WinRT, plus exigeant qu'un codec d'image dans un conteneur.
    std::fs::write(&image, PDF)?;
    let start = Instant::now();
    let page = decode(DecodeMode::Pdf, Budget::default(), &CancelToken::default())?;
    let elapsed = start.elapsed();
    report += &match page {
        Ok(_) => format!("pdf: ok ({} ms)\n", elapsed.as_millis()),
        Err(e) => format!("pdf: ECHEC {e}\n"),
    };

    // Absent des éditions N de Windows : signalé, mais ce n'est pas un échec.
    std::fs::write(&image, tiny_video())?;
    let start = Instant::now();
    let source = Source {
        path: image.clone(),
        file: std::fs::File::open(&image)?,
        size: 0,
        head: Vec::new(),
        format: Format::Unknown,
    };
    let request = Request {
        generation: 1,
        path: image.clone(),
        page: 0,
        max_edge: 100,
        allow_download: false,
    };
    let (budget, cancel) = (Budget::default(), CancelToken::default());
    let played = Sandbox::default().play("avi", &source, &request, &budget, &cancel);
    let elapsed = start.elapsed();
    report += &match played {
        Ok(Some((16, 16))) => format!("video: ok ({} ms)\n", elapsed.as_millis()),
        Ok(size) => format!("video: ECHEC {size:?}\n"),
        Err(e) => format!("video: indisponible, {e}\n"),
    };

    std::fs::write(&image, silence())?;
    let start = Instant::now();
    let played = Sandbox::default().play("wav", &source, &request, &budget, &cancel);
    let elapsed = start.elapsed();
    report += &match played {
        Ok(None) => format!("son: ok ({} ms)\n", elapsed.as_millis()),
        Ok(size) => format!("son: ECHEC {size:?}\n"),
        Err(e) => format!("son: indisponible, {e}\n"),
    };

    std::fs::write(&image, GIF)?;
    report += if !crate::window::animations_wanted() {
        "animation: désactivée dans Windows\n"
    } else if Sandbox::default().animate(&source, &request, &budget, &cancel) {
        "animation: ok\n"
    } else {
        "animation: ECHEC\n"
    };

    // Dépend des langues installées dans Windows : une absence n'est pas un échec.
    std::fs::write(&image, PDF_TEXT)?;
    let start = Instant::now();
    let words = Sandbox::default().words(&source, &request, &budget, &cancel);
    let elapsed = start.elapsed();
    report += &match words {
        Ok(words) if words.iter().any(|w| w.text == "Bonjour") => {
            format!("texte des pdf: ok ({} ms)\n", elapsed.as_millis())
        }
        Ok(words) => format!("texte des pdf: ECHEC, {} mots\n", words.len()),
        Err(e) => format!("texte des pdf: indisponible, {e}\n"),
    };

    let target = folder.join("interdit.txt");
    let input = std::fs::File::open(&image)?;
    // Témoins : hors du bac à sable, lire ce fichier et joindre ce port fonctionne.
    let server = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = server.local_addr()?.port();
    std::fs::read(&image)?;
    std::net::TcpStream::connect(("127.0.0.1", port))?;
    for (label, walls) in [
        ("documents", Walls::Container),
        ("vignettes", Walls::LowIntegrity),
    ] {
        let args = [
            "probe".to_string(),
            target.display().to_string(),
            image.display().to_string(),
            port.to_string(),
        ];
        let mut child = Child::start(&args, &input, walls).map_err(std::io::Error::other)?;
        let mut lines = String::new();
        if let Some(mut output) = child.output.take() {
            output.read_to_string(&mut lines)?;
        }
        if lines.is_empty() {
            report += &format!("{label}, ECHEC : aucune réponse\n");
        }
        for line in lines.lines() {
            // Les extensions du Shell ont besoin de lire : limite annoncée, pas un échec.
            let expected = walls == Walls::LowIntegrity
                && (line.starts_with("lecture") || line.starts_with("reseau"));
            if !expected {
                report += &format!("{label}, {line}\n");
            }
        }
    }

    // Un processus qui ne répond jamais doit être arrêté, pas attendu.
    let hang = |time, cancel: &CancelToken| {
        let budget = Budget {
            time,
            ..Budget::default()
        };
        Child::start(&["hang".into()], &input, Walls::Container)
            .map_err(std::io::Error::other)
            .map(|child| child.wait(&budget, cancel))
    };
    report += match hang(Duration::from_millis(100), &CancelToken::default())? {
        Err(PreviewError::LimitReached) => "delai: interrompu\n",
        _ => "delai: ECHEC\n",
    };
    let cancel = CancelToken::default();
    cancel.cancel();
    report += match hang(Duration::from_secs(60), &cancel)? {
        Err(PreviewError::Cancelled) => "annulation: interrompue\n",
        _ => "annulation: ECHEC\n",
    };
    Ok(report)
}

/// Exécuté dans le processus confiné.
pub fn probe(target: &str, readable: &str, port: &str) -> i32 {
    let mut out = std::io::stdout().lock();
    let level = integrity().unwrap_or(u32::MAX);
    let _ = writeln!(
        out,
        "integrite: {}",
        if level <= 0x1000 { "basse" } else { "ECHEC" }
    );
    let written = std::fs::write(target, b"x").is_ok();
    let _ = writeln!(
        out,
        "ecriture utilisateur: {}",
        if written { "autorisee" } else { "refusee" }
    );
    let spawned = std::process::Command::new("cmd.exe")
        .args(["/c", "exit"])
        .status()
        .is_ok();
    let _ = writeln!(
        out,
        "processus enfant: {}",
        if spawned { "autorise" } else { "refuse" }
    );
    let read = std::fs::read(readable).is_ok();
    let _ = writeln!(
        out,
        "lecture utilisateur: {}",
        if read { "autorisee" } else { "refusee" }
    );
    let reached = port.parse().is_ok_and(|port: u16| {
        let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        std::net::TcpStream::connect_timeout(&address, Duration::from_millis(500)).is_ok()
    });
    let _ = writeln!(
        out,
        "reseau: {}",
        if reached { "autorise" } else { "refuse" }
    );
    0
}

fn integrity() -> windows::core::Result<u32> {
    // SAFETY : le tampon aligné est assez grand pour l'étiquette et son SID.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let mut buffer = [0u64; 16];
        let mut length = 0;
        let result = GetTokenInformation(
            token,
            TokenIntegrityLevel,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            &mut length,
        );
        let _ = CloseHandle(token);
        result?;
        let label = &*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>();
        Ok(*GetSidSubAuthority(label.Label.Sid, 0))
    }
}
