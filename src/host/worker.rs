//! Processus de décodage : lit un fichier sur l'entrée standard, écrit des pixels.
//!
//! Il s'exécute à basse intégrité, sans privilège, dans un job limité. Un crash,
//! une boucle ou une fuite s'arrête ici ; l'hôte affiche simplement une erreur.
use rquicklook::page::{self, Word};
use rquicklook::preview::{Bitmap, PreviewError};
use rquicklook::provider::DecodeMode;
use rquicklook::wire;
use std::io::Read;
use windows::core::{w, Interface, HRESULT, HSTRING};
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Storage::Streams::{IRandomAccessStream, InMemoryRandomAccessStream};
use windows::Win32::Foundation::{SIZE, WINCODEC_ERR_COMPONENTNOTFOUND};
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IStream, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::WinRT::{
    CreateRandomAccessStreamOverStream, CreateStreamOverRandomAccessStream, BSOS_DEFAULT,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SHCreateMemStream, SIIGBF_BIGGERSIZEOK,
    SIIGBF_THUMBNAILONLY,
};

/// Paramètres passés en ligne de commande par `sandbox`.
pub struct Job {
    pub mode: DecodeMode,
    pub page: u32,
    pub max_edge: u32,
    pub source_pixels: u64,
    pub output_pixels: u64,
    pub path: String,
}

impl Job {
    pub fn to_args(&self) -> Vec<String> {
        let mode = match self.mode {
            DecodeMode::Image => "image",
            DecodeMode::Pdf => "pdf",
            DecodeMode::Thumbnail => "thumbnail",
        };
        vec![
            mode.into(),
            self.page.to_string(),
            self.max_edge.to_string(),
            self.source_pixels.to_string(),
            self.output_pixels.to_string(),
            self.path.clone(),
        ]
    }

    fn parse(args: &[&str]) -> Option<Self> {
        let [mode, page, max_edge, source_pixels, output_pixels, path] = args else {
            return None;
        };
        Some(Self {
            mode: match *mode {
                "image" => DecodeMode::Image,
                "pdf" => DecodeMode::Pdf,
                "thumbnail" => DecodeMode::Thumbnail,
                _ => return None,
            },
            page: page.parse().ok()?,
            max_edge: max_edge.parse().ok()?,
            source_pixels: source_pixels.parse().ok()?,
            output_pixels: output_pixels.parse().ok()?,
            path: path.to_string(),
        })
    }
}

pub fn main(args: &[&str]) -> i32 {
    let Some(job) = Job::parse(args) else {
        return 2;
    };
    let result = decode(&job);
    let mut out = std::io::stdout().lock();
    i32::from(wire::write(&mut out, &result).is_err())
}

fn decode(job: &Job) -> Result<Bitmap, PreviewError> {
    // SAFETY : initialisation COM du seul thread de ce processus.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .map_err(failure)?;
    match job.mode {
        DecodeMode::Image => image(job, &input()?),
        DecodeMode::Pdf => pdf(job, &input()?),
        DecodeMode::Thumbnail => thumbnail(job),
    }
}

fn input() -> Result<Vec<u8>, PreviewError> {
    let mut bytes = Vec::new();
    std::io::stdin().lock().read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn failure(e: windows::core::Error) -> PreviewError {
    const WRONG_PASSWORD: HRESULT = HRESULT::from_win32(1323);
    const COMPONENT_NOT_FOUND: HRESULT = WINCODEC_ERR_COMPONENTNOTFOUND;
    match e.code() {
        WRONG_PASSWORD => PreviewError::Corrupt("protégé par un mot de passe".into()),
        COMPONENT_NOT_FOUND => PreviewError::Corrupt("codec Windows absent".into()),
        code => PreviewError::Corrupt(format!("code {:08X}", code.0)),
    }
}

fn wic() -> Result<IWICImagingFactory, PreviewError> {
    // SAFETY : COM est initialisé par `decode`.
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
        .map_err(failure)
}

/// Réduction qui respecte à la fois la dimension utile et le budget de pixels.
fn target_size(source: (u32, u32), max_edge: u32, max_pixels: u64, enlarge: bool) -> (u32, u32) {
    let (w, h) = (f64::from(source.0.max(1)), f64::from(source.1.max(1)));
    let mut scale = f64::from(max_edge.max(1)) / w.max(h);
    if !enlarge {
        scale = scale.min(1.0);
    }
    scale = scale.min((max_pixels as f64 / (w * h)).sqrt());
    let edge = |v: f64| ((v * scale).floor() as u32).max(1);
    (edge(w), edge(h))
}

fn image(job: &Job, bytes: &[u8]) -> Result<Bitmap, PreviewError> {
    let factory = wic()?;
    // SAFETY : `bytes` survit à la fonction, donc au flux qui la lit.
    unsafe {
        let stream = factory.CreateStream().map_err(failure)?;
        stream.InitializeFromMemory(bytes).map_err(failure)?;
        decode_stream(&factory, &stream.cast().map_err(failure)?, job)
    }
}

fn decode_stream(
    factory: &IWICImagingFactory,
    stream: &IStream,
    job: &Job,
) -> Result<Bitmap, PreviewError> {
    // SAFETY : appels COM sur des interfaces valides détenues par cette fonction.
    unsafe {
        let decoder = factory
            .CreateDecoderFromStream(stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .map_err(failure)?;
        // Une icône contient plusieurs tailles : garder la plus grande.
        let mut best: Option<(u64, IWICBitmapFrameDecode)> = None;
        let icon = decoder.GetContainerFormat().map_err(failure)? == GUID_ContainerFormatIco;
        let count = if icon {
            decoder.GetFrameCount().map_err(failure)?.min(64)
        } else {
            1
        };
        for index in 0..count {
            let frame = decoder.GetFrame(index).map_err(failure)?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h).map_err(failure)?;
            let area = u64::from(w) * u64::from(h);
            if best.as_ref().is_none_or(|(a, _)| area > *a) {
                best = Some((area, frame));
            }
        }
        let (area, frame) = best.ok_or_else(|| PreviewError::Corrupt(String::new()))?;
        if area > job.source_pixels {
            return Err(PreviewError::LimitReached);
        }
        let transform = orientation(&frame);
        pixels(factory, &frame.cast().map_err(failure)?, transform, job)
    }
}

/// Orientation EXIF : sans elle, les photos de téléphone apparaissent couchées.
fn orientation(frame: &IWICBitmapFrameDecode) -> WICBitmapTransformOptions {
    // SAFETY : `value` est initialisée et libérée par son propre Drop.
    let value = unsafe {
        frame.GetMetadataQueryReader().and_then(|reader| {
            let mut value = PROPVARIANT::default();
            reader.GetMetadataByName(w!("System.Photo.Orientation"), &mut value)?;
            u16::try_from(&value)
        })
    };
    match value.unwrap_or(1) {
        2 => WICBitmapTransformFlipHorizontal,
        3 => WICBitmapTransformRotate180,
        4 => WICBitmapTransformFlipVertical,
        5 => WICBitmapTransformOptions(
            WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0,
        ),
        6 => WICBitmapTransformRotate90,
        7 => WICBitmapTransformOptions(
            WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0,
        ),
        8 => WICBitmapTransformRotate270,
        _ => WICBitmapTransformRotate0,
    }
}

/// Réduit, convertit en BGRA prémultiplié et applique la transformation.
fn pixels(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
    transform: WICBitmapTransformOptions,
    job: &Job,
) -> Result<Bitmap, PreviewError> {
    // SAFETY : appels COM valides ; le tampon final fait exactement `stride * height`.
    unsafe {
        let mut original = (0, 0);
        source
            .GetSize(&mut original.0, &mut original.1)
            .map_err(failure)?;
        let (w, h) = target_size(original, job.max_edge, job.output_pixels, false);
        let mut current = source.clone();
        if (w, h) != original {
            let scaler = factory.CreateBitmapScaler().map_err(failure)?;
            scaler
                .Initialize(&current, w, h, WICBitmapInterpolationModeFant)
                .map_err(failure)?;
            current = scaler.cast().map_err(failure)?;
        }
        let converter = factory.CreateFormatConverter().map_err(failure)?;
        converter
            .Initialize(
                &current,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(failure)?;
        current = converter.cast().map_err(failure)?;
        if transform != WICBitmapTransformRotate0 {
            // La rotation relit la source par colonnes : la mettre d'abord en mémoire.
            let cached = factory
                .CreateBitmapFromSource(&current, WICBitmapCacheOnLoad)
                .map_err(failure)?;
            let rotator = factory.CreateBitmapFlipRotator().map_err(failure)?;
            rotator.Initialize(&cached, transform).map_err(failure)?;
            current = rotator.cast().map_err(failure)?;
        }
        let (mut width, mut height) = (0, 0);
        current.GetSize(&mut width, &mut height).map_err(failure)?;
        if (width, height) != (w, h) {
            original = (original.1, original.0);
        }
        let stride = width * 4;
        let mut data = vec![0u8; stride as usize * height as usize];
        current
            .CopyPixels(std::ptr::null(), stride, &mut data)
            .map_err(failure)?;
        Ok(Bitmap {
            width,
            height,
            pixels: data.into(),
            source: original,
            page: 0,
            pages: 1,
        })
    }
}

fn pdf(job: &Job, bytes: &[u8]) -> Result<Bitmap, PreviewError> {
    // SAFETY : le flux mémoire copie `bytes`.
    let stream: IRandomAccessStream = unsafe {
        let memory = SHCreateMemStream(Some(bytes)).ok_or(PreviewError::LimitReached)?;
        CreateRandomAccessStreamOverStream(&memory, BSOS_DEFAULT).map_err(failure)?
    };
    let document = PdfDocument::LoadFromStreamAsync(&stream)
        .and_then(|o| o.join())
        .map_err(failure)?;
    let pages = document.PageCount().map_err(failure)?;
    if pages == 0 {
        return Err(PreviewError::Corrupt("aucune page".into()));
    }
    let index = job.page.min(pages - 1);
    let page = document.GetPage(index).map_err(failure)?;
    let size = page.Size().map_err(failure)?;
    let natural = (size.Width.max(1.0) as u32, size.Height.max(1.0) as u32);
    let (w, h) = target_size(natural, job.max_edge, job.output_pixels, true);

    let options = PdfPageRenderOptions::new().map_err(failure)?;
    options.SetDestinationWidth(w).map_err(failure)?;
    options.SetDestinationHeight(h).map_err(failure)?;
    // BMP : compresser en PNG pour décoder aussitôt coûterait plus que le rendu.
    options
        .SetBitmapEncoderId(CLSID_WICBmpEncoder)
        .map_err(failure)?;
    let rendered = InMemoryRandomAccessStream::new().map_err(failure)?;
    page.RenderWithOptionsToStreamAsync(&rendered, &options)
        .and_then(|o| o.join())
        .map_err(failure)?;
    rendered.Seek(0).map_err(failure)?;
    // SAFETY : `rendered` est un flux valide pour toute la durée du décodage.
    let stream: IStream =
        unsafe { CreateStreamOverRandomAccessStream(&rendered) }.map_err(failure)?;
    let mut bitmap = decode_stream(&wic()?, &stream, job)?;
    bitmap.source = natural;
    bitmap.page = index;
    bitmap.pages = pages;
    Ok(bitmap)
}

/// Écrit les mots reconnus sur une page de PDF. Windows ne donne pas le texte d'un PDF :
/// la page est lue comme une image, ce qui vaut aussi pour un document numérisé.
pub fn words(page: &str) -> i32 {
    let Ok(page) = page.parse() else { return 2 };
    match recognize(page) {
        Ok(words) => i32::from(page::write(&mut std::io::stdout().lock(), &words).is_err()),
        Err(_) => 1,
    }
}

fn recognize(page: u32) -> Result<Vec<Word>, PreviewError> {
    /// Environ 220 points par pouce pour une page A4.
    const EDGE: u32 = 2600;
    // SAFETY : initialisation COM du seul thread de ce processus.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .map_err(failure)?;
    let job = Job {
        mode: DecodeMode::Pdf,
        page,
        max_edge: EDGE,
        // Windows rend la page à l'échelle de l'écran, donc jusqu'à seize fois plus grande.
        source_pixels: 120_000_000,
        output_pixels: 16_000_000,
        path: String::new(),
    };
    let bitmap = pdf(&job, &input()?)?;
    let (width, height) = (bitmap.width as f32, bitmap.height as f32);
    let read = || -> windows::core::Result<Vec<Word>> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(&bitmap.pixels)?;
        let picture = SoftwareBitmap::CreateCopyFromBuffer(
            &writer.DetachBuffer()?,
            BitmapPixelFormat::Bgra8,
            bitmap.width as i32,
            bitmap.height as i32,
        )?;
        // Échoue si aucune langue de l'utilisateur n'a de reconnaissance installée.
        let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
        let result = engine.RecognizeAsync(&picture)?.join()?;
        let mut words = Vec::new();
        for (number, line) in result.Lines()?.into_iter().enumerate() {
            for word in line.Words()? {
                let r = word.BoundingRect()?;
                words.push(Word {
                    left: r.X / width,
                    top: r.Y / height,
                    right: (r.X + r.Width) / width,
                    bottom: (r.Y + r.Height) / height,
                    line: number as u32,
                    text: word.Text()?.to_string_lossy(),
                });
            }
        }
        Ok(words)
    };
    read().map_err(failure)
}

fn thumbnail(job: &Job) -> Result<Bitmap, PreviewError> {
    let edge = job.max_edge.min(1024) as i32;
    // SAFETY : le HBITMAP reçu est libéré après copie dans WIC.
    unsafe {
        let item: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(job.path.as_str()), None)
                .map_err(failure)?;
        let handle = item
            .GetImage(
                SIZE { cx: edge, cy: edge },
                SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK,
            )
            .map_err(failure)?;
        let factory = wic()?;
        let bitmap = factory
            .CreateBitmapFromHBITMAP(handle, Default::default(), WICBitmapUsePremultipliedAlpha)
            .map_err(failure);
        let _ = DeleteObject(handle.into());
        pixels(
            &factory,
            &bitmap?.cast().map_err(failure)?,
            WICBitmapTransformRotate0,
            job,
        )
    }
}
