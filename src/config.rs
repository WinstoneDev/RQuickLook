//! Configuration persistante : texte `clé = valeur`, versionné, récupérable.
//!
//! Migration : une version plus récente reste lisible, ses lignes inconnues sont
//! conservées à l'écriture. Récupération : un fichier illisible est mis de côté
//! et la dernière sauvegarde valide prend le relais.
use crate::keys::Shortcut;
use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};
use std::{fs, io};

pub const VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Auto,
    Light,
    Dark,
}

impl Theme {
    fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub shortcut: Shortcut,
    pub theme: Theme,
    pub wrap: bool,
    pub cache_mb: u32,
    pub excluded: Vec<PathBuf>,
    /// Lignes d'une version future, rendues telles quelles.
    unknown: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            shortcut: Shortcut::default(),
            theme: Theme::Auto,
            wrap: true,
            cache_mb: 32,
            excluded: Vec::new(),
            unknown: Vec::new(),
        }
    }
}

impl Config {
    /// Une valeur invalide garde son défaut et produit un avertissement.
    pub fn parse(text: &str) -> (Self, Vec<String>) {
        let mut config = Self::default();
        let mut warnings = Vec::new();
        for line in text.lines() {
            let line = line.trim().trim_start_matches('\u{FEFF}');
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=').map(|(k, v)| (k.trim(), v.trim())) else {
                warnings.push(format!("Ligne ignorée : {line}"));
                continue;
            };
            let valid = match key {
                "version" => value.parse::<u32>().is_ok(),
                "shortcut" => match Shortcut::parse_activation(value) {
                    Ok(s) => {
                        config.shortcut = s;
                        true
                    }
                    Err(_) => false,
                },
                "theme" => {
                    match [Theme::Auto, Theme::Light, Theme::Dark]
                        .into_iter()
                        .find(|t| t.name() == value)
                    {
                        Some(t) => {
                            config.theme = t;
                            true
                        }
                        None => false,
                    }
                }
                "wrap" => match value.parse() {
                    Ok(v) => {
                        config.wrap = v;
                        true
                    }
                    Err(_) => false,
                },
                "cache_mb" => match value.parse::<u32>() {
                    Ok(v) if v <= 1024 => {
                        config.cache_mb = v;
                        true
                    }
                    _ => false,
                },
                "exclude" => {
                    let path = PathBuf::from(value);
                    let ok = path.is_absolute();
                    if ok {
                        config.excluded.push(path);
                    }
                    ok
                }
                _ => {
                    config.unknown.push(line.into());
                    true
                }
            };
            if !valid {
                warnings.push(format!("Valeur refusée : {line}"));
            }
        }
        (config, warnings)
    }

    pub fn serialize(&self) -> String {
        let mut out = String::from(
            "# RQuickLook. Relire avec « Recharger la configuration » dans la zone de notification.\n\
             # shortcut : space, ctrl+space, f3, ctrl+alt+p…   theme : auto, light, dark\n\
             # exclude : un dossier absolu par ligne, sous-dossiers compris\n",
        );
        let _ = writeln!(out, "version = {VERSION}");
        let _ = writeln!(out, "shortcut = {}", self.shortcut);
        let _ = writeln!(out, "theme = {}", self.theme.name());
        let _ = writeln!(out, "wrap = {}", self.wrap);
        let _ = writeln!(out, "cache_mb = {}", self.cache_mb);
        for path in &self.excluded {
            let _ = writeln!(out, "exclude = {}", path.display());
        }
        for line in &self.unknown {
            let _ = writeln!(out, "{line}");
        }
        out
    }

    /// Charge la configuration ; ne renvoie jamais d'erreur bloquante.
    pub fn load(path: &Path) -> (Self, Vec<String>) {
        match fs::read(path) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(text) if !text.contains('\0') => return Self::parse(&text),
                _ => {}
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if !sibling(path, "bak").exists() {
                    return Default::default();
                }
            }
            // Fichier verrouillé ou inaccessible : ne pas le déplacer.
            Err(e) => {
                return (
                    Self::default(),
                    vec![format!("Configuration inaccessible : {e}")],
                )
            }
        }
        let _ = fs::rename(path, sibling(path, "corrupt"));
        let mut warnings = vec!["Configuration illisible, sauvegarde restaurée".to_string()];
        match fs::read_to_string(sibling(path, "bak")) {
            Ok(text) if !text.contains('\0') => {
                let (config, more) = Self::parse(&text);
                warnings.extend(more);
                (config, warnings)
            }
            _ => (
                Self::default(),
                vec!["Configuration illisible, valeurs par défaut".into()],
            ),
        }
    }

    /// Écrit à côté puis renomme : une coupure laisse l'ancienne ou la nouvelle version.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let new = sibling(path, "new");
        {
            let mut file = fs::File::create(&new)?;
            io::Write::write_all(&mut file, self.serialize().as_bytes())?;
            file.sync_all()?;
        }
        if path.exists() {
            fs::copy(path, sibling(path, "bak"))?;
        }
        fs::rename(new, path)
    }
}

fn sibling(path: &Path, extension: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(extension);
    name.into()
}

/// Compare par composants, sans tenir compte de la casse ni du préfixe `\\?\`.
pub fn is_excluded(path: &Path, folders: &[PathBuf]) -> bool {
    fn parts(path: &Path) -> Vec<String> {
        let text = path.to_string_lossy();
        let plain = text.strip_prefix(r"\\?\").unwrap_or(&text);
        Path::new(plain)
            .components()
            .filter(|c| !matches!(c, Component::CurDir))
            .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
            .collect()
    }
    if folders.is_empty() {
        return false;
    }
    let target = parts(path);
    folders.iter().any(|f| target.starts_with(&parts(f)))
}
