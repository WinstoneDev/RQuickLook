//! Fournisseurs d'aperçu : reconnaissance, budget, annulation.
use crate::cache::{Cache, Key};
use crate::highlight::Language;
use crate::lang::tr;
use crate::page::Word;
use crate::preview::{
    Bitmap, Details, Entry, Info, Kind, Listing, Media, Payload, Preview, PreviewError, Request,
    TextPayload,
};
use crate::sniff::{self, Format};
use crate::{archive, config, subtitles, text};
use std::fs::{File, Metadata};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// Plafonds appliqués avant tout travail coûteux.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    /// Texte lu et affiché.
    pub text_bytes: usize,
    /// Pixels d'une image source acceptée par le décodeur.
    pub source_pixels: u64,
    pub source_edge: u32,
    /// Pixels rendus, donc mémoire du résultat (4 octets chacun).
    pub output_pixels: u64,
    /// Taille d'un document confié au processus isolé.
    pub document_bytes: u64,
    pub entries: usize,
    pub time: Duration,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            text_bytes: 1024 * 1024,
            source_pixels: 120_000_000,
            source_edge: 32_000,
            output_pixels: 16_000_000,
            document_bytes: 128 * 1024 * 1024,
            entries: 1000,
            time: Duration::from_secs(10),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
    pub fn check(&self) -> Result<(), PreviewError> {
        if self.is_cancelled() {
            Err(PreviewError::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// Fichier ouvert une seule fois : le contenu reconnu est celui qui est rendu.
pub struct Source {
    pub path: PathBuf,
    pub file: File,
    pub size: u64,
    pub head: Vec<u8>,
    pub format: Format,
}

impl Source {
    fn open(path: &Path) -> Result<Self, PreviewError> {
        let mut file = File::open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(PreviewError::Other(
                tr(
                    "Un fichier ordinaire est requis.",
                    "A regular file is required.",
                )
                .into(),
            ));
        }
        let mut head = Vec::new();
        (&mut file)
            .take(sniff::HEAD as u64)
            .read_to_end(&mut head)?;
        Ok(Self {
            path: path.into(),
            size: metadata.len(),
            format: sniff::detect(&head),
            head,
            file,
        })
    }
}

/// Résultat d'un fournisseur, indépendant de la demande et donc réutilisable.
#[derive(Clone, Debug)]
pub struct Rendered {
    pub kind: Kind,
    pub truncated: bool,
    pub payload: Payload,
    /// Un lecteur accompagne ce résultat : il ne sert qu'une fois, donc pas de cache.
    pub live: bool,
}

impl Rendered {
    pub fn new(kind: Kind, payload: Payload) -> Self {
        Self {
            kind,
            truncated: false,
            payload,
            live: false,
        }
    }
}

pub trait PreviewProvider: Send + Sync {
    /// Examine l'en-tête uniquement.
    fn probe(&self, source: &Source) -> bool;
    fn render(
        &self,
        source: &mut Source,
        request: &Request,
        budget: &Budget,
        cancel: &CancelToken,
    ) -> Result<Rendered, PreviewError>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeMode {
    Image,
    Pdf,
    Thumbnail,
}

/// Port vers le décodage bitmap isolé. L'hôte Windows lance un processus bridé.
pub trait Decoder: Send + Sync {
    fn decode(
        &self,
        mode: DecodeMode,
        source: &Source,
        request: &Request,
        budget: &Budget,
        cancel: &CancelToken,
    ) -> Result<Bitmap, PreviewError>;

    /// Prépare la lecture d'une vidéo, en pause sur sa première image, et renvoie ses
    /// dimensions, ou `None` pour un son seul. Le lecteur reste chez l'implémentation, qui le remet à l'interface.
    fn play(
        &self,
        _extension: &str,
        _source: &Source,
        _request: &Request,
        _budget: &Budget,
        _cancel: &CancelToken,
    ) -> Result<Option<(u32, u32)>, PreviewError> {
        Err(PreviewError::Corrupt(String::new()))
    }

    /// Prépare l'animation d'un GIF ; faux si l'image doit rester fixe.
    fn animate(&self, _: &Source, _: &Request, _: &Budget, _: &CancelToken) -> bool {
        false
    }

    /// Reconnaît les mots d'une page de document.
    fn words(
        &self,
        _: &Source,
        _: &Request,
        _: &Budget,
        _: &CancelToken,
    ) -> Result<Vec<Word>, PreviewError> {
        Ok(Vec::new())
    }
}

struct ImageProvider(Arc<dyn Decoder>);

impl PreviewProvider for ImageProvider {
    fn probe(&self, source: &Source) -> bool {
        source.format.is_image()
    }
    fn render(
        &self,
        source: &mut Source,
        request: &Request,
        budget: &Budget,
        cancel: &CancelToken,
    ) -> Result<Rendered, PreviewError> {
        let size = sniff::dimensions(source.format, &source.head);
        let oversized = size.is_some_and(|(w, h)| {
            u64::from(w) * u64::from(h) > budget.source_pixels || w.max(h) > budget.source_edge
        });
        if oversized || source.size > budget.document_bytes {
            let mut rows = vec![("Format".into(), source.format.label().into())];
            if let Some((w, h)) = size {
                rows.push(("Dimensions".into(), format!("{w} × {h} pixels")));
            }
            return Ok(too_large(
                tr(
                    "Image trop grande pour un aperçu immédiat.",
                    "This image is too large for an instant preview.",
                ),
                rows,
            ));
        }
        let bitmap = self
            .0
            .decode(DecodeMode::Image, source, request, budget, cancel)?;
        let live = source.format == Format::Gif
            && sniff::is_animated_gif(&source.head)
            && self.0.animate(source, request, budget, cancel);
        Ok(Rendered {
            live,
            ..Rendered::new(Kind::Image, Payload::Bitmap(bitmap))
        })
    }
}

struct PdfProvider(Arc<dyn Decoder>);

impl PreviewProvider for PdfProvider {
    fn probe(&self, source: &Source) -> bool {
        source.format == Format::Pdf
    }
    fn render(
        &self,
        source: &mut Source,
        request: &Request,
        budget: &Budget,
        cancel: &CancelToken,
    ) -> Result<Rendered, PreviewError> {
        if source.size > budget.document_bytes {
            return Ok(too_large(
                tr(
                    "Document trop volumineux pour un aperçu immédiat.",
                    "This document is too large for an instant preview.",
                ),
                vec![("Format".into(), source.format.label().into())],
            ));
        }
        let bitmap = self
            .0
            .decode(DecodeMode::Pdf, source, request, budget, cancel)?;
        Ok(Rendered::new(Kind::Pdf, Payload::Bitmap(bitmap)))
    }
}

struct ZipProvider;

impl PreviewProvider for ZipProvider {
    fn probe(&self, source: &Source) -> bool {
        source.format == Format::Zip
    }
    fn render(
        &self,
        source: &mut Source,
        _: &Request,
        budget: &Budget,
        _: &CancelToken,
    ) -> Result<Rendered, PreviewError> {
        let listing = archive::list_zip(&mut source.file, budget.entries, 4 * 1024 * 1024)?;
        Ok(Rendered {
            truncated: listing.total > listing.entries.len() as u64,
            ..Rendered::new(Kind::Archive, Payload::Listing(listing))
        })
    }
}

struct TextProvider;

impl PreviewProvider for TextProvider {
    fn probe(&self, source: &Source) -> bool {
        let cut = source.size > source.head.len() as u64;
        source.format == Format::Unknown && text::decode(&source.head, cut).is_some()
    }
    fn render(
        &self,
        source: &mut Source,
        _: &Request,
        budget: &Budget,
        cancel: &CancelToken,
    ) -> Result<Rendered, PreviewError> {
        let limit = budget.text_bytes;
        let mut bytes = std::mem::take(&mut source.head);
        if bytes.len() < limit {
            source.file.seek(SeekFrom::Start(bytes.len() as u64))?;
            let missing = (limit + 1 - bytes.len()) as u64;
            (&mut source.file).take(missing).read_to_end(&mut bytes)?;
        }
        cancel.check()?;
        let truncated = bytes.len() > limit;
        bytes.truncate(limit);
        let Some((text, encoding)) = text::decode(&bytes, truncated) else {
            return Ok(binary(source));
        };
        let language = Language::detect(&source.path, &text);
        let payload = Payload::Text(TextPayload {
            text: text.into(),
            language,
            encoding,
        });
        Ok(Rendered {
            truncated,
            ..Rendered::new(Kind::Text, payload)
        })
    }
}

/// Dernier recours : vignette Windows, sinon fiche.
struct FallbackProvider(Arc<dyn Decoder>);

impl PreviewProvider for FallbackProvider {
    fn probe(&self, _: &Source) -> bool {
        true
    }
    fn render(
        &self,
        source: &mut Source,
        request: &Request,
        budget: &Budget,
        cancel: &CancelToken,
    ) -> Result<Rendered, PreviewError> {
        if let Some(extension) = source.format.media() {
            match self.0.play(extension, source, request, budget, cancel) {
                Ok(size) => return Ok(self.media(size, source, request, budget, cancel)),
                Err(PreviewError::Cancelled) => return Err(PreviewError::Cancelled),
                // Codec absent : une vignette vaut mieux qu'une erreur.
                Err(_) => {}
            }
        }
        let promising = matches!(source.format, Format::Named(n, _)
            if ["Vidéo", "Document", "Classeur", "Présentation", "Audio"].iter().any(|p| n.starts_with(p)));
        if promising {
            match self
                .0
                .decode(DecodeMode::Thumbnail, source, request, budget, cancel)
            {
                Ok(b) => return Ok(Rendered::new(Kind::Thumbnail, Payload::Bitmap(b))),
                Err(PreviewError::Cancelled) => return Err(PreviewError::Cancelled),
                Err(_) => {}
            }
        }
        Ok(binary(source))
    }
}

impl FallbackProvider {
    /// Ce qui entoure un lecteur prêt : sous-titres ou pochette, s'il y en a.
    fn media(
        &self,
        size: Option<(u32, u32)>,
        source: &Source,
        request: &Request,
        budget: &Budget,
        cancel: &CancelToken,
    ) -> Rendered {
        let (kind, cues, cover) = if size.is_some() {
            (Kind::Video, read_subtitles(&source.path), None)
        } else {
            let mode = DecodeMode::Thumbnail;
            let cover = self.0.decode(mode, source, request, budget, cancel);
            (Kind::Audio, Vec::new(), cover.ok())
        };
        let cues = cues.into();
        Rendered {
            live: true,
            ..Rendered::new(kind, Payload::Media(Media { size, cues, cover }))
        }
    }
}

/// Premier fichier voisin utilisable. Aucun téléchargement : il n'a pas été demandé.
fn read_subtitles(video: &Path) -> Vec<subtitles::Cue> {
    for path in subtitles::beside(video, tr("fr", "en")) {
        let usable = std::fs::metadata(&path).is_ok_and(|m| {
            m.is_file() && m.len() <= subtitles::MAX_BYTES && !needs_download(attributes(&m))
        });
        if !usable {
            continue;
        }
        let text = std::fs::read(&path)
            .ok()
            .and_then(|bytes| text::decode(&bytes, false));
        let cues = text.map_or(Vec::new(), |(text, _)| subtitles::parse(&text));
        if !cues.is_empty() {
            return cues;
        }
    }
    Vec::new()
}

fn binary(source: &Source) -> Rendered {
    Rendered::new(
        Kind::Binary,
        Payload::Info(Info {
            message: tr(
                "Aucun aperçu du contenu pour ce format.",
                "No content preview for this format.",
            )
            .into(),
            rows: vec![("Format".into(), source.format.label().into())],
        }),
    )
}

fn too_large(message: &str, rows: Vec<(String, String)>) -> Rendered {
    Rendered::new(
        Kind::TooLarge,
        Payload::Info(Info {
            message: message.into(),
            rows,
        }),
    )
}

/// Vrai si lire le contenu déclencherait un téléchargement (OneDrive et similaires).
pub fn needs_download(attributes: u32) -> bool {
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    attributes & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

#[cfg(windows)]
fn attributes(metadata: &Metadata) -> u32 {
    std::os::windows::fs::MetadataExt::file_attributes(metadata)
}
#[cfg(not(windows))]
fn attributes(_: &Metadata) -> u32 {
    0
}

/// Point d'entrée : choisit un fournisseur, applique règles, budget et cache.
pub struct Engine {
    providers: Vec<Box<dyn PreviewProvider>>,
    decoder: Arc<dyn Decoder>,
    budget: Budget,
    excluded: Mutex<Vec<PathBuf>>,
    cache: Mutex<Cache>,
}

impl Engine {
    pub fn new(decoder: Arc<dyn Decoder>, budget: Budget, cache_bytes: usize) -> Self {
        Self {
            providers: vec![
                Box::new(ImageProvider(decoder.clone())),
                Box::new(PdfProvider(decoder.clone())),
                Box::new(ZipProvider),
                Box::new(TextProvider),
                Box::new(FallbackProvider(decoder.clone())),
            ],
            decoder,
            budget,
            excluded: Mutex::default(),
            cache: Mutex::new(Cache::new(cache_bytes)),
        }
    }

    pub fn set_excluded(&self, folders: Vec<PathBuf>) {
        *self.excluded.lock().unwrap_or_else(PoisonError::into_inner) = folders;
    }

    pub fn clear_cache(&self) {
        self.cache().clear();
    }

    pub fn preview(
        &self,
        request: &Request,
        cancel: &CancelToken,
    ) -> Result<Preview, PreviewError> {
        cancel.check()?;
        {
            let excluded = self.excluded.lock().unwrap_or_else(PoisonError::into_inner);
            if config::is_excluded(&request.path, &excluded) {
                return Err(PreviewError::Excluded);
            }
        }
        let metadata = std::fs::metadata(&request.path)?;
        let name = request
            .path
            .file_name()
            .unwrap_or(request.path.as_os_str())
            .to_string_lossy();
        let details = Details {
            name: text::display_name(&name),
            size: metadata.is_file().then_some(metadata.len()),
            modified: metadata.modified().ok(),
        };
        let rendered = self.render(request, &metadata, cancel)?;
        cancel.check()?;
        Ok(Preview {
            generation: request.generation,
            kind: rendered.kind,
            truncated: rendered.truncated,
            payload: rendered.payload,
            details,
        })
    }

    /// Mots de la page affichée, pour la sélection. Vide si le format n'en offre pas.
    pub fn words(
        &self,
        request: &Request,
        cancel: &CancelToken,
    ) -> Result<Vec<Word>, PreviewError> {
        let source = Source::open(&request.path)?;
        if source.format != Format::Pdf || source.size > self.budget.document_bytes {
            return Ok(Vec::new());
        }
        self.decoder.words(&source, request, &self.budget, cancel)
    }

    fn render(
        &self,
        request: &Request,
        metadata: &Metadata,
        cancel: &CancelToken,
    ) -> Result<Rendered, PreviewError> {
        if needs_download(attributes(metadata)) && !request.allow_download {
            return Ok(Rendered::new(
                Kind::Cloud,
                Payload::info(tr(
                    "Ce fichier est en ligne. L’afficher le téléchargera.",
                    "This file is online only. Showing it will download it.",
                )),
            ));
        }
        if metadata.is_dir() {
            return self.folder(&request.path, cancel);
        }
        let key = metadata.modified().ok().map(|modified| Key {
            path: request.path.clone(),
            size: metadata.len(),
            modified,
            page: request.page,
            max_edge: request.max_edge,
        });
        if let Some(hit) = key.as_ref().and_then(|k| self.cache().get(k)) {
            return Ok(hit);
        }
        let mut source = Source::open(&request.path)?;
        cancel.check()?;
        let provider = self
            .providers
            .iter()
            .find(|p| p.probe(&source))
            .ok_or_else(|| {
                PreviewError::Other(
                    tr("Aucun fournisseur disponible.", "No provider available.").into(),
                )
            })?;
        let rendered = provider.render(&mut source, request, &self.budget, cancel)?;
        if let Some(key) = key.filter(|_| !rendered.live) {
            self.cache().insert(key, rendered.clone());
        }
        Ok(rendered)
    }

    fn cache(&self) -> std::sync::MutexGuard<'_, Cache> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Premier niveau seulement, jamais de parcours récursif.
    fn folder(&self, path: &Path, cancel: &CancelToken) -> Result<Rendered, PreviewError> {
        const MAX_SCAN: usize = 20_000;
        let mut entries = Vec::new();
        let mut truncated = false;
        for (index, item) in std::fs::read_dir(path)?.enumerate() {
            cancel.check()?;
            if index == MAX_SCAN {
                truncated = true;
                break;
            }
            let Ok(item) = item else { continue };
            // Sous Windows, ces métadonnées viennent de l'énumération : aucun accès de plus.
            let metadata = item.metadata().ok();
            let directory = metadata.as_ref().is_some_and(Metadata::is_dir);
            entries.push(Entry {
                name: text::display_name(&item.file_name().to_string_lossy()),
                size: metadata.filter(|_| !directory).map(|m| m.len()),
                directory,
            });
        }
        let total = entries.len() as u64;
        entries.sort_by_cached_key(|e| (!e.directory, e.name.to_lowercase()));
        truncated |= entries.len() > self.budget.entries;
        entries.truncate(self.budget.entries);
        entries.shrink_to_fit();
        Ok(Rendered {
            truncated,
            ..Rendered::new(Kind::Folder, Payload::Listing(Listing { entries, total }))
        })
    }
}
