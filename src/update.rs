//! Règles de mise à jour, sans réseau : versions, adresses, empreintes, nouvel essai.
use std::fmt;
use std::time::Duration;

/// Adresse du projet, sans barre finale.
pub const PROJECT: &str = "https://github.com/WinstoneDev/RQuickLook";
/// Délai avant de retenter une version dont l'installation n'a pas abouti.
pub const RETRY: Duration = Duration::from_secs(3 * 24 * 3600);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    /// « 1.2.3 » exactement : ni préversion, ni signe, ni espace.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.');
        let mut number = || {
            let part = parts.next()?;
            let plain = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            plain.then(|| part.parse().ok())?
        };
        let version = [number()?, number()?, number()?];
        parts.next().is_none().then_some(Self(version))
    }

    /// Version de ce programme.
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Self([0; 3]))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

/// Version désignée par l'adresse vers laquelle GitHub redirige `releases/latest`.
pub fn latest(location: &str) -> Option<Version> {
    let tag = location
        .strip_prefix(PROJECT)?
        .strip_prefix("/releases/tag/v")?;
    Version::parse(tag)
}

/// Empreinte SHA-256 de `name` dans un fichier au format de `sha256sum`.
pub fn checksum(sums: &str, name: &str) -> Option<[u8; 32]> {
    let mut lines = sums
        .lines()
        .filter_map(|l| l.split_once("  "))
        .filter(|(_, file)| *file == name);
    let (hex, _) = lines.next()?;
    if lines.next().is_some() || hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut hash = [0; 32];
    for (i, byte) in hash.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(hash)
}

/// Dernière version installée ou annoncée, et date depuis 1970.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub version: Version,
    pub at: Duration,
}

impl Attempt {
    pub fn parse(text: &str) -> Option<Self> {
        let (version, at) = text.trim().split_once(' ')?;
        Some(Self {
            version: Version::parse(version)?,
            at: Duration::from_secs(at.parse().ok()?),
        })
    }
}

impl fmt::Display for Attempt {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} {}", self.version, self.at.as_secs())
    }
}

/// Vrai si `version` n'a pas déjà été tentée récemment.
pub fn may_attempt(last: Option<Attempt>, version: Version, now: Duration) -> bool {
    last.is_none_or(|last| last.version != version || now < last.at || now - last.at >= RETRY)
}
