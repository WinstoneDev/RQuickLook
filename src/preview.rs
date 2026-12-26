//! Contrat d'aperçu : ce que l'interface reçoit. Aucun chemin n'y figure.
use crate::highlight::Language;
use crate::lang::tr;
use crate::selection::Generation;
use crate::subtitles::Cue;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Image,
    Pdf,
    Archive,
    Folder,
    /// Vidéo en cours de lecture dans le processus isolé.
    Video,
    /// Son en cours de lecture dans le processus isolé.
    Audio,
    /// Vignette fournie par Windows (vidéo, document Office…).
    Thumbnail,
    Binary,
    /// Fichier présent en ligne uniquement.
    Cloud,
    /// Contenu reconnu mais trop coûteux à décoder.
    TooLarge,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub generation: Generation,
    pub kind: Kind,
    pub truncated: bool,
    pub payload: Payload,
    pub details: Details,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Details {
    pub name: String,
    pub size: Option<u64>,
    pub modified: Option<SystemTime>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Payload {
    Text(TextPayload),
    Bitmap(Bitmap),
    Listing(Listing),
    /// Vidéo ou son. Les images arrivent par `playback`.
    Media(Media),
    /// Fiche informative : une phrase et des paires libellé / valeur.
    Info(Info),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextPayload {
    /// Partagé avec le cache, jamais recopié.
    pub text: Arc<str>,
    pub language: Language,
    pub encoding: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Media {
    /// Dimensions d'origine, ou `None` pour un son seul.
    pub size: Option<(u32, u32)>,
    /// Sous-titres trouvés à côté de la vidéo.
    pub cues: Arc<[Cue]>,
    /// Pochette d'un son.
    pub cover: Option<Bitmap>,
}

/// Pixels BGRA prémultipliés, sans remplissage de fin de ligne.
#[derive(Clone, PartialEq, Eq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub pixels: Arc<[u8]>,
    /// Dimensions d'origine, avant réduction.
    pub source: (u32, u32),
    pub page: u32,
    pub pages: u32,
}

impl fmt::Debug for Bitmap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Bitmap({}×{}, page {}/{})",
            self.width,
            self.height,
            self.page + 1,
            self.pages
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub entries: Vec<Entry>,
    /// Nombre total d'éléments, y compris ceux qui ne sont pas listés.
    pub total: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub size: Option<u64>,
    pub directory: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub message: String,
    pub rows: Vec<(String, String)>,
}

impl Payload {
    pub fn text(text: &str) -> Self {
        Self::Text(TextPayload {
            text: text.into(),
            language: Language::Plain,
            encoding: "UTF-8",
        })
    }

    pub fn info(message: impl Into<String>) -> Self {
        Self::Info(Info {
            message: message.into(),
            rows: Vec::new(),
        })
    }

    /// Octets retenus en mémoire, pour le budget du cache.
    pub fn weight(&self) -> usize {
        match self {
            Self::Text(t) => t.text.len(),
            Self::Bitmap(b) => b.pixels.len(),
            Self::Listing(l) => l
                .entries
                .iter()
                .map(|e| e.name.capacity() + size_of::<Entry>())
                .sum(),
            // Jamais mis en cache.
            Self::Media(_) => 0,
            Self::Info(i) => i.message.len() + i.rows.len() * 64,
        }
    }
}

/// Demande adressée aux fournisseurs. Reste côté natif.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub generation: Generation,
    pub path: PathBuf,
    /// Page à partir de zéro.
    pub page: u32,
    /// Plus grande dimension utile à l'affichage, en pixels.
    pub max_edge: u32,
    /// Accord explicite pour télécharger un fichier en ligne.
    pub allow_download: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewError {
    NotFound,
    AccessDenied,
    /// Dossier exclu par la configuration.
    Excluded,
    /// Contenu invalide ou non reconnu par le décodeur.
    Corrupt(String),
    /// Le processus isolé a dépassé son temps ou sa mémoire.
    LimitReached,
    Cancelled,
    Other(String),
}

/// Causes connues, traduites à l'affichage : le processus isolé ignore la langue choisie.
fn reason(french: &str) -> &str {
    let english = match french {
        "protégé par un mot de passe" => "password protected",
        "codec Windows absent" => "Windows codec missing",
        "aucune page" => "no pages",
        "erreur interne" => "internal error",
        "fin d’archive absente" => "missing end of archive",
        "en-tête ZIP64 invalide" => "invalid ZIP64 header",
        "sommaire hors du fichier" => "contents outside the file",
        "sommaire illisible" => "unreadable contents",
        other => other,
    };
    tr(french, english)
}

impl fmt::Display for PreviewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str(tr(
                "Ce fichier n’existe plus.",
                "This file no longer exists.",
            )),
            Self::AccessDenied => f.write_str(tr(
                "Accès refusé à ce fichier.",
                "Access to this file is denied.",
            )),
            Self::Excluded => f.write_str(tr(
                "Ce dossier est exclu des aperçus dans la configuration.",
                "This folder is excluded from previews in the configuration.",
            )),
            Self::Corrupt(e) if e.is_empty() => f.write_str(tr(
                "Ce fichier est endommagé ou son format n’est pas pris en charge.",
                "This file is damaged or its format is not supported.",
            )),
            Self::Corrupt(e) => {
                let text = tr(
                    "Ce fichier est endommagé ou illisible",
                    "This file is damaged or unreadable",
                );
                write!(f, "{text} ({}).", reason(e))
            }
            Self::LimitReached => f.write_str(tr(
                "L’aperçu a été interrompu : ce fichier demande trop de temps ou de mémoire.",
                "The preview was stopped: this file needs too much time or memory.",
            )),
            Self::Cancelled => f.write_str(tr("Aperçu annulé.", "Preview cancelled.")),
            Self::Other(e) => f.write_str(e),
        }
    }
}

impl From<std::io::Error> for PreviewError {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::NotFound => Self::NotFound,
            std::io::ErrorKind::PermissionDenied => Self::AccessDenied,
            _ => Self::Other(format!(
                "{}{e}",
                tr("Lecture impossible : ", "Cannot read: ")
            )),
        }
    }
}
