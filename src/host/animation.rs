//! Animation d'un GIF, exécutée dans le processus isolé.
//!
//! Mêmes échanges que `video` : chaque image est composée puis copiée dans la mémoire
//! partagée. Une seule image est gardée en mémoire, quelle que soit la durée.
use crate::video::open_channel;
use rquicklook::playback::{Command, Update, MAX_PIXELS, SLOTS, SLOT_BYTES};
use std::io::Read;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::*;

/// En deçà, les navigateurs retiennent un dixième de seconde.
const SHORTEST: u16 = 2;
const DEFAULT_DELAY: u16 = 10;

/// `args` : mémoire partagée, tube de commandes.
pub fn main(args: &[&str]) -> i32 {
    let [memory, commands] = args else { return 2 };
    let (Ok(memory), Ok(commands)) = (memory.parse(), commands.parse()) else {
        return 2;
    };
    // SAFETY : l'hôte vient de transmettre ces deux poignées à ce processus.
    match unsafe { run(memory, commands) } {
        Ok(()) => 0,
        Err(e) => e.code().0,
    }
}

unsafe fn number(reader: &IWICMetadataQueryReader, name: PCWSTR) -> Option<u32> {
    let mut value = PROPVARIANT::default();
    reader.GetMetadataByName(name, &mut value).ok()?;
    u32::try_from(&value).ok()
}

struct Frame {
    left: usize,
    top: usize,
    width: usize,
    height: usize,
    pixels: Vec<u8>,
    /// En centièmes de seconde.
    delay: u16,
    disposal: u32,
}

struct Film {
    factory: IWICImagingFactory,
    decoder: IWICBitmapDecoder,
    count: u32,
    width: usize,
    height: usize,
}

impl Film {
    unsafe fn frame(&self, index: u32) -> Result<Frame> {
        let source = self.decoder.GetFrame(index)?;
        let (mut width, mut height) = (0, 0);
        source.GetSize(&mut width, &mut height)?;
        if u64::from(width) * u64::from(height) > MAX_PIXELS {
            return Err(E_OUTOFMEMORY.into());
        }
        let data = source.GetMetadataQueryReader()?;
        let converter = self.factory.CreateFormatConverter()?;
        converter.Initialize(
            &source,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut pixels = vec![0; width as usize * height as usize * 4];
        converter.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;
        let delay = number(&data, w!("/grctlext/Delay")).unwrap_or(0) as u16;
        Ok(Frame {
            left: number(&data, w!("/imgdesc/Left")).unwrap_or(0) as usize,
            top: number(&data, w!("/imgdesc/Top")).unwrap_or(0) as usize,
            width: width as usize,
            height: height as usize,
            pixels,
            delay: if delay < SHORTEST {
                DEFAULT_DELAY
            } else {
                delay
            },
            disposal: number(&data, w!("/grctlext/Disposal")).unwrap_or(0),
        })
    }

    /// Applique `draw` à chaque rangée commune à l'image et à la toile.
    fn rows(&self, frame: &Frame, canvas: &mut [u8], mut draw: impl FnMut(&mut [u8], &[u8])) {
        let width = frame.width.min(self.width.saturating_sub(frame.left));
        let height = frame.height.min(self.height.saturating_sub(frame.top));
        if width == 0 {
            return;
        }
        for y in 0..height {
            let to = ((frame.top + y) * self.width + frame.left) * 4;
            let from = y * frame.width * 4;
            draw(
                &mut canvas[to..to + width * 4],
                &frame.pixels[from..from + width * 4],
            );
        }
    }
}

unsafe fn run(memory: isize, commands: isize) -> Result<()> {
    CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    let (memory, commands) = open_channel(memory, commands)?;
    let mut bytes = Vec::new();
    std::io::stdin()
        .lock()
        .read_to_end(&mut bytes)
        .map_err(|_| STG_E_READFAULT)?;
    let factory: IWICImagingFactory =
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let stream = factory.CreateStream()?;
    stream.InitializeFromMemory(&bytes)?;
    let decoder = factory.CreateDecoderFromStream(
        &stream,
        std::ptr::null(),
        WICDecodeMetadataCacheOnDemand,
    )?;
    let count = decoder.GetFrameCount()?;
    let data = decoder.GetMetadataQueryReader()?;
    let size = (
        number(&data, w!("/logscrdesc/Width")).unwrap_or(0),
        number(&data, w!("/logscrdesc/Height")).unwrap_or(0),
    );
    let area = u64::from(size.0) * u64::from(size.1);
    // Une image fixe, ou trop grande pour un emplacement, reste affichée sans animation.
    if count < 2 || area == 0 || area > MAX_PIXELS {
        return Err(E_NOTIMPL.into());
    }
    let film = Film {
        factory,
        decoder,
        count,
        width: size.0 as usize,
        height: size.1 as usize,
    };
    let mut canvas = vec![0u8; area as usize * 4];
    let mut kept = Vec::new();
    let mut free = [true; SLOTS];
    let mut paused = false;
    let mut out = std::io::stdout().lock();
    let mut index = 0;
    loop {
        if index == 0 {
            canvas.fill(0);
        }
        let started = Instant::now();
        let frame = film.frame(index)?;
        if frame.disposal == 3 {
            kept.clone_from(&canvas);
        }
        film.rows(&frame, &mut canvas, |to, from| {
            for (to, from) in to
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(from.as_chunks::<4>().0)
            {
                // Un pixel de GIF est opaque ou absent.
                if from[3] != 0 {
                    to.copy_from_slice(from);
                }
            }
        });
        let mut shown = false;
        let until = started + Duration::from_millis(u64::from(frame.delay) * 10);
        while !shown || paused || Instant::now() < until {
            if let Some(slot) = free.iter().position(|f| *f).filter(|_| !shown) {
                let to = memory.add(slot * SLOT_BYTES);
                to.copy_from_nonoverlapping(canvas.as_ptr(), canvas.len());
                free[slot] = false;
                shown = true;
                let update = Update {
                    slot: Some(slot as u8),
                    size,
                    source: size,
                    position: 0.0,
                    duration: 0.0,
                    paused,
                    ended: false,
                    audio: false,
                };
                let sent = update.write(&mut out);
                if sent.and_then(|()| std::io::Write::flush(&mut out)).is_err() {
                    return Ok(());
                }
            }
            let wait = if paused || !shown {
                Duration::from_millis(50)
            } else {
                until.saturating_duration_since(Instant::now())
            };
            match commands.recv_timeout(wait) {
                Ok(Command::Release(slot)) => {
                    if let Some(slot) = free.get_mut(usize::from(slot)) {
                        *slot = true;
                    }
                }
                Ok(Command::Pause) => paused = true,
                Ok(Command::Play) => paused = false,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
                _ => {}
            }
        }
        match frame.disposal {
            2 => film.rows(&frame, &mut canvas, |to, _| to.fill(0)),
            3 => canvas.copy_from_slice(&kept),
            _ => {}
        }
        index = (index + 1) % film.count;
    }
}
