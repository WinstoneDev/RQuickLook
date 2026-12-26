//! Configuration persistante : texte `clé = valeur`, versionné, récupérable.
//!
//! Migration : une version plus récente reste lisible, ses lignes inconnues sont
//! conservées à l'écriture. Récupération : un fichier illisible est mis de côté
//! et la dernière sauvegarde valide prend le relais.
use crate::keys::Shortcut;
use crate::lang::{tr, Lang};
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    Auto,
    French,
    English,
}

impl Language {
    fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::French => "fr",
            Self::English => "en",
        }
    }

    /// `system_is_french` : langue d'affichage de Windows.
    pub fn resolve(self, system_is_french: bool) -> Lang {
        match self {
            Self::French => Lang::French,
            Self::Auto if system_is_french => Lang::French,
            _ => Lang::English,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Updates {
    /// Télécharger et installer dès qu'aucun aperçu n'est ouvert.
    #[default]
    Auto,
    /// Prévenir seulement.
    Notify,
    /// Ne jamais contacter GitHub de soi-même.
    Off,
}

impl Updates {
    fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Notify => "notify",
            Self::Off => "off",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub shortcut: Shortcut,
    pub language: Language,
    pub theme: Theme,
    pub wrap: bool,
    /// Son des vidéos et des fichiers audio.
    pub sound: bool,
    /// De 0 à 100.
    pub volume: u32,
    pub updates: Updates,
    pub cache_mb: u32,
    pub excluded: Vec<PathBuf>,
    /// Lignes d'une version future, rendues telles quelles.
    unknown: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            shortcut: Shortcut::default(),
            language: Language::Auto,
            theme: Theme::Auto,
            wrap: true,
            sound: true,
            volume: 100,
            updates: Updates::Auto,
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
                warnings.push(format!(
                    "{}{line}",
                    tr("Ligne ignorée : ", "Line ignored: ")
                ));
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
                "language" => {
                    let known = [Language::Auto, Language::French, Language::English];
                    let found = known.into_iter().find(|l| l.name() == value);
                    config.language = found.unwrap_or_default();
                    found.is_some()
                }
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
                "sound" => match value.parse() {
                    Ok(v) => {
                        config.sound = v;
                        true
                    }
                    Err(_) => false,
                },
                "volume" => match value.parse::<u32>() {
                    Ok(v) if v <= 100 => {
                        config.volume = v;
                        true
                    }
                    _ => false,
                },
                "updates" => {
                    let known = [Updates::Auto, Updates::Notify, Updates::Off];
                    let found = known.into_iter().find(|u| u.name() == value);
                    // Valeur incomprise : ne rien installer sans l'avis de l'utilisateur.
                    config.updates = found.unwrap_or(Updates::Notify);
                    found.is_some()
                }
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
                warnings.push(format!(
                    "{}{line}",
                    tr("Valeur refusée : ", "Value rejected: ")
                ));
            }
        }
        (config, warnings)
    }

    pub fn serialize(&self) -> String {
        let mut out = String::from(tr(
            "# RQuickLook. Relire avec « Recharger la configuration » dans la zone de notification.\n\
             # shortcut : space, ctrl+space, f3, ctrl+alt+p…   theme : auto, light, dark\n\
             # language : auto, fr, en   updates : auto, notify, off\n\
             # exclude : un dossier absolu par ligne, sous-dossiers compris\n",
            "# RQuickLook. Apply changes with \"Reload configuration\" in the notification area.\n\
             # shortcut: space, ctrl+space, f3, ctrl+alt+p...   theme: auto, light, dark\n\
             # language: auto, fr, en   updates: auto, notify, off\n\
             # exclude: one absolute folder per line, subfolders included\n",
        ));
        let _ = writeln!(out, "version = {VERSION}");
        let _ = writeln!(out, "shortcut = {}", self.shortcut);
        let _ = writeln!(out, "language = {}", self.language.name());
        let _ = writeln!(out, "theme = {}", self.theme.name());
        let _ = writeln!(out, "wrap = {}", self.wrap);
        let _ = writeln!(out, "sound = {}", self.sound);
        let _ = writeln!(out, "volume = {}", self.volume);
        let _ = writeln!(out, "updates = {}", self.updates.name());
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
                    vec![format!(
                        "{}{e}",
                        tr(
                            "Configuration inaccessible : ",
                            "Cannot open configuration: "
                        )
                    )],
                )
            }
        }
        let _ = fs::rename(path, sibling(path, "corrupt"));
        let mut warnings = vec![tr(
            "Configuration illisible, sauvegarde restaurée",
            "Unreadable configuration, backup restored",
        )
        .to_string()];
        match fs::read_to_string(sibling(path, "bak")) {
            Ok(text) if !text.contains('\0') => {
                let (config, more) = Self::parse(&text);
                warnings.extend(more);
                (config, warnings)
            }
            _ => (
                Self::default(),
                vec![tr(
                    "Configuration illisible, valeurs par défaut",
                    "Unreadable configuration, using defaults",
                )
                .into()],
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
