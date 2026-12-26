//! Format d'échange entre l'hôte et le processus de décodage isolé.
//!
//! L'hôte considère cette réponse comme hostile : tailles bornées avant toute
//! allocation, aucune valeur utilisée sans contrôle.
use crate::preview::{Bitmap, PreviewError};
use std::io::{self, Read, Write};

const MAGIC: &[u8; 4] = b"RQL1";
const MAX_MESSAGE: u32 = 512;

pub fn write(out: &mut impl Write, result: &Result<Bitmap, PreviewError>) -> io::Result<()> {
    out.write_all(MAGIC)?;
    match result {
        Ok(b) => {
            out.write_all(&[0])?;
            for v in [b.width, b.height, b.source.0, b.source.1, b.page, b.pages] {
                out.write_all(&v.to_le_bytes())?;
            }
            out.write_all(&b.pixels)?;
        }
        Err(e) => {
            let (code, message) = match e {
                PreviewError::LimitReached => (2, ""),
                PreviewError::Corrupt(m) | PreviewError::Other(m) => (1, m.as_str()),
                _ => (1, ""),
            };
            out.write_all(&[code])?;
            let bytes = &message.as_bytes()[..message.len().min(MAX_MESSAGE as usize)];
            out.write_all(&(bytes.len() as u32).to_le_bytes())?;
            out.write_all(bytes)?;
        }
    }
    out.flush()
}

pub fn read(input: &mut impl Read, max_pixels: u64) -> Result<Bitmap, PreviewError> {
    let broken = || PreviewError::Corrupt(String::new());
    let mut head = [0u8; 5];
    input.read_exact(&mut head).map_err(|_| broken())?;
    if &head[..4] != MAGIC {
        return Err(broken());
    }
    let mut word = || -> Result<u32, PreviewError> {
        let mut b = [0u8; 4];
        input.read_exact(&mut b).map_err(|_| broken())?;
        Ok(u32::from_le_bytes(b))
    };
    match head[4] {
        0 => {
            let (width, height) = (word()?, word()?);
            let source = (word()?, word()?);
            let (page, pages) = (word()?, word()?);
            let count = u64::from(width) * u64::from(height);
            if count == 0 || count > max_pixels || page >= pages {
                return Err(broken());
            }
            let mut pixels = vec![0u8; count as usize * 4];
            input.read_exact(&mut pixels).map_err(|_| broken())?;
            Ok(Bitmap {
                width,
                height,
                pixels: pixels.into(),
                source,
                page,
                pages,
            })
        }
        2 => Err(PreviewError::LimitReached),
        _ => {
            let length = word()?.min(MAX_MESSAGE);
            let mut bytes = vec![0u8; length as usize];
            input.read_exact(&mut bytes).map_err(|_| broken())?;
            Err(PreviewError::Corrupt(crate::text::display_name(
                &String::from_utf8_lossy(&bytes),
            )))
        }
    }
}
