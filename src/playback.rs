//! Lecture vidéo et audio : messages échangés avec le lecteur isolé, taille et horloge.
//!
//! Les images passent par une mémoire partagée découpée en `SLOTS` emplacements de
//! `MAX_PIXELS`. Le lecteur n'écrit que dans un emplacement libre ; l'hôte le rend
//! avec `Command::Release`. Tout ce que l'hôte reçoit est borné avant usage.
use crate::preview::PreviewError;
use std::io::{self, Read, Write};

/// Un affiché, un en attente, un en cours d'écriture.
pub const SLOTS: usize = 3;
pub const MAX_PIXELS: u64 = 2560 * 1440;
pub const SLOT_BYTES: usize = MAX_PIXELS as usize * 4;
const MAX_EDGE: u32 = 16_384;
const MAGIC: u32 = 0x3156_5152;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Play,
    Pause,
    /// Position en secondes.
    Seek(f64),
    /// De 0 (muet) à 1.
    Volume(f64),
    /// Place disponible à l'écran, en pixels.
    Size(u32, u32),
    /// L'hôte n'utilise plus cet emplacement.
    Release(u8),
    /// Vitesse, 1 pour la normale.
    Rate(f64),
}

/// Vitesses proposées, de la plus lente à la plus rapide.
pub const RATES: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
/// Place de la vitesse normale dans `RATES`.
pub const NORMAL_RATE: usize = 2;

/// « 1,25× »
pub fn rate_label(rate: usize) -> &'static str {
    let french = ["0,5×", "0,75×", "1×", "1,25×", "1,5×", "2×"];
    let english = ["0.5×", "0.75×", "1×", "1.25×", "1.5×", "2×"];
    crate::lang::tr(french, english)[rate.min(RATES.len() - 1)]
}

impl Command {
    pub fn write(&self, out: &mut impl Write) -> io::Result<()> {
        let pair = |a: u32, b: u32| u64::from(a) | u64::from(b) << 32;
        let (code, value) = match *self {
            Self::Play => (1u32, 0),
            Self::Pause => (2, 0),
            Self::Seek(t) => (3, t.to_bits()),
            Self::Volume(v) => (4, v.to_bits()),
            Self::Size(w, h) => (5, pair(w, h)),
            Self::Release(slot) => (6, slot.into()),
            Self::Rate(r) => (7, r.to_bits()),
        };
        let mut message = [0; 12];
        message[..4].copy_from_slice(&code.to_le_bytes());
        message[4..].copy_from_slice(&value.to_le_bytes());
        out.write_all(&message)
    }

    pub fn read(input: &mut impl Read) -> io::Result<Self> {
        let mut message = [0; 12];
        input.read_exact(&mut message)?;
        let value = u64::from_le_bytes(std::array::from_fn(|i| message[4 + i]));
        Ok(match message[0] {
            1 => Self::Play,
            2 => Self::Pause,
            3 => Self::Seek(f64::from_bits(value)),
            4 => Self::Volume(f64::from_bits(value)),
            5 => Self::Size(value as u32, (value >> 32) as u32),
            6 => Self::Release(value as u8),
            7 => Self::Rate(f64::from_bits(value)),
            _ => return Err(io::ErrorKind::InvalidData.into()),
        })
    }
}

/// État du lecteur, avec ou sans nouvelle image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Update {
    pub slot: Option<u8>,
    /// Dimensions de l'image rendue, puis de la vidéo d'origine : (0, 0) pour un son seul.
    pub size: (u32, u32),
    pub source: (u32, u32),
    pub position: f64,
    /// Zéro si elle est inconnue.
    pub duration: f64,
    pub paused: bool,
    pub ended: bool,
    pub audio: bool,
}

impl Update {
    const LENGTH: usize = 44;

    pub fn write(&self, out: &mut impl Write) -> io::Result<()> {
        let mut message = Vec::with_capacity(Self::LENGTH);
        let flags =
            u32::from(self.paused) | u32::from(self.ended) << 1 | u32::from(self.audio) << 2;
        let slot = self.slot.map_or(u32::MAX, u32::from);
        for v in [
            MAGIC,
            slot,
            self.size.0,
            self.size.1,
            self.source.0,
            self.source.1,
            flags,
        ] {
            message.extend(v.to_le_bytes());
        }
        message.extend(self.position.to_le_bytes());
        message.extend(self.duration.to_le_bytes());
        out.write_all(&message)
    }

    pub fn read(input: &mut impl Read) -> Result<Self, PreviewError> {
        let mut message = [0; Self::LENGTH];
        let broken = || PreviewError::Corrupt(String::new());
        input.read_exact(&mut message).map_err(|_| broken())?;
        let word = |i: usize| u32::from_le_bytes(std::array::from_fn(|b| message[i * 4 + b]));
        let time = |at: usize| {
            let t = f64::from_le_bytes(std::array::from_fn(|b| message[at + b]));
            if t.is_finite() && t > 0.0 {
                t
            } else {
                0.0
            }
        };
        let (slot, size, source, flags) =
            (word(1), (word(2), word(3)), (word(4), word(5)), word(6));
        let sane = |(w, h): (u32, u32)| (1..=MAX_EDGE).contains(&w) && (1..=MAX_EDGE).contains(&h);
        let small = u64::from(size.0) * u64::from(size.1) <= MAX_PIXELS;
        let known = slot == u32::MAX || (slot as usize) < SLOTS;
        let sound = source == (0, 0) && slot == u32::MAX;
        if word(0) != MAGIC || !sane(size) || !(sane(source) || sound) || !small || !known {
            return Err(broken());
        }
        Ok(Self {
            slot: (slot != u32::MAX).then_some(slot as u8),
            size,
            source,
            position: time(28),
            duration: time(36),
            paused: flags & 1 != 0,
            ended: flags & 2 != 0,
            audio: flags & 4 != 0,
        })
    }
}

/// Plus grande taille de mêmes proportions que `source` dans `view` et dans le budget.
pub fn fit(source: (u32, u32), view: (u32, u32)) -> (u32, u32) {
    let (w, h) = (f64::from(source.0.max(1)), f64::from(source.1.max(1)));
    let scale = (f64::from(view.0.min(MAX_EDGE)) / w)
        .min(f64::from(view.1.min(MAX_EDGE)) / h)
        .min((MAX_PIXELS as f64 / (w * h)).sqrt());
    let edge = |v: f64| ((v * scale + 1e-6).floor() as u32).max(1);
    (edge(w), edge(h))
}

/// « 1:05 » ou « 1:02:03 ».
pub fn clock(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}
