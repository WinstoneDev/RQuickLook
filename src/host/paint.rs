//! Dessin Direct2D / DirectWrite : palette, polices et primitives.
use rquicklook::highlight::{Span, Token};
use std::ops::Range;
use windows::core::{w, Interface, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    GetSysColor, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW,
    COLOR_WINDOWTEXT, SYS_COLOR_INDEX,
};
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_numerics::{Matrix3x2, Vector2};

pub type Color = D2D1_COLOR_F;
pub type Area = D2D_RECT_F;

const fn rgb(hex: u32) -> Color {
    Color {
        r: ((hex >> 16) & 0xFF) as f32 / 255.0,
        g: ((hex >> 8) & 0xFF) as f32 / 255.0,
        b: (hex & 0xFF) as f32 / 255.0,
        a: 1.0,
    }
}

pub const fn area(left: f32, top: f32, right: f32, bottom: f32) -> Area {
    Area {
        left,
        top,
        right,
        bottom,
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub background: Color,
    pub header: Color,
    pub line: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub hover: Color,
    pub hovered_text: Color,
    pub disabled: Color,
    pub selection: Color,
    pub selected_text: Color,
    tokens: [Color; 5],
}

impl Palette {
    pub const DARK: Self = Self {
        dark: true,
        background: rgb(0x14171F),
        header: rgb(0x1B1F2A),
        line: rgb(0x2B3140),
        text: rgb(0xE8ECF4),
        muted: rgb(0x9CA6BB),
        accent: rgb(0x74D9CE),
        hover: rgb(0x2C3343),
        hovered_text: rgb(0xE8ECF4),
        disabled: rgb(0x525761),
        selection: rgb(0x2A5F68),
        selected_text: rgb(0xFFFFFF),
        tokens: [
            rgb(0xC4A7FF),
            rgb(0x9CDBA5),
            rgb(0xF5B97A),
            rgb(0x8590A6),
            rgb(0x7CC4F8),
        ],
    };
    pub const LIGHT: Self = Self {
        dark: false,
        background: rgb(0xFCFDFD),
        header: rgb(0xF1F4F6),
        line: rgb(0xDCE2E7),
        text: rgb(0x1A212E),
        muted: rgb(0x576173),
        accent: rgb(0x0A766D),
        hover: rgb(0xDFE6EA),
        hovered_text: rgb(0x1A212E),
        disabled: rgb(0xB1B6BC),
        selection: rgb(0xB5DEDA),
        selected_text: rgb(0x1A212E),
        tokens: [
            rgb(0x7A3DB8),
            rgb(0x1C7439),
            rgb(0xA04F08),
            rgb(0x626D80),
            rgb(0x0B62A8),
        ],
    };

    /// Contraste élevé : uniquement les couleurs choisies dans Windows.
    pub fn high_contrast() -> Self {
        let system = |index: SYS_COLOR_INDEX| {
            // SAFETY : lecture d'une couleur système. Le format est 0x00BBGGRR.
            let c = unsafe { GetSysColor(index) };
            rgb((c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16) & 0xFF)
        };
        let (background, text) = (system(COLOR_WINDOW), system(COLOR_WINDOWTEXT));
        let accent = system(COLOR_HIGHLIGHT);
        Self {
            dark: background.r + background.g + background.b < 1.5,
            background,
            header: background,
            line: text,
            text,
            muted: text,
            accent,
            // Le couple surligné est le seul dont la lisibilité soit garantie.
            hover: accent,
            hovered_text: system(COLOR_HIGHLIGHTTEXT),
            disabled: system(COLOR_GRAYTEXT),
            selection: accent,
            selected_text: system(COLOR_HIGHLIGHTTEXT),
            tokens: [text; 5],
        }
    }

    /// Valeur attendue par DWM (0x00BBGGRR).
    pub fn border(&self) -> u32 {
        let byte = |v: f32| (v * 255.0).round() as u32;
        byte(self.line.r) | byte(self.line.g) << 8 | byte(self.line.b) << 16
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Title,
    Body,
    Small,
    Mono,
    Icon,
    LargeIcon,
    /// Corps de texte avec retour à la ligne.
    Message,
    /// Sous-titre d'une vidéo.
    Caption,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

struct Fonts {
    scale: f32,
    formats: [IDWriteTextFormat; 8],
    /// Largeur d'une colonne et hauteur d'une rangée à chasse fixe.
    cell: (f32, f32),
}

struct Target {
    target: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
    tokens: Vec<ID2D1SolidColorBrush>,
    selected: ID2D1SolidColorBrush,
    size: (u32, u32),
    palette: Palette,
    moving: bool,
}

pub struct Painter {
    window: HWND,
    factory: ID2D1Factory,
    write: IDWriteFactory,
    fonts: Option<Fonts>,
    target: Option<Target>,
    /// Contenu animé : dessiner par la carte graphique.
    pub moving: bool,
}

/// Toutes les coordonnées sont en pixels physiques ; `scale` convertit les tailles.
impl Painter {
    pub fn new(window: HWND) -> Result<Self> {
        // SAFETY : création de fabriques, sans pointeur conservé.
        unsafe {
            Ok(Self {
                window,
                factory: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                fonts: None,
                target: None,
                moving: false,
            })
        }
    }

    /// Rend la mémoire graphique ; le prochain dessin recrée tout.
    pub fn release(&mut self) {
        self.target = None;
        self.fonts = None;
    }

    pub fn cell(&mut self, scale: f32) -> Result<(f32, f32)> {
        Ok(self.fonts(scale)?.cell)
    }

    /// Position dans `text`, en octets, la plus proche de l'abscisse `x` d'une rangée.
    pub fn locate(&mut self, text: &str, x: f32, scale: f32) -> Result<usize> {
        let text = drawable(text);
        self.fonts(scale)?;
        let fonts = self.fonts.as_ref().expect("créé juste avant");
        let layout = mono_layout(&self.write, fonts, text)?;
        let (mut trailing, mut within) = Default::default();
        let mut hit = DWRITE_HIT_TEST_METRICS::default();
        // SAFETY : mise en page valide et structures locales.
        unsafe { layout.HitTestPoint(x, 0.0, &mut trailing, &mut within, &mut hit)? };
        let mut units = hit.textPosition;
        if trailing.as_bool() {
            units += hit.length;
        }
        Ok(byte_of(text, units))
    }

    fn fonts(&mut self, scale: f32) -> Result<&Fonts> {
        if self.fonts.as_ref().is_none_or(|f| f.scale != scale) {
            self.fonts = Some(self.make_fonts(scale)?);
        }
        Ok(self.fonts.as_ref().expect("créé juste avant"))
    }

    fn make_fonts(&self, scale: f32) -> Result<Fonts> {
        // SAFETY : interfaces DirectWrite valides.
        unsafe {
            let mut system = None;
            self.write.GetSystemFontCollection(&mut system, false)?;
            let family = |names: &[PCWSTR]| {
                let exists = |name: PCWSTR| {
                    let (mut index, mut found) = (0, Default::default());
                    system.as_ref().is_some_and(|s| {
                        s.FindFamilyName(name, &mut index, &mut found).is_ok() && found.as_bool()
                    })
                };
                let first = names.iter().copied().find(|n| exists(*n));
                first.unwrap_or(w!("Segoe UI"))
            };
            let ui = family(&[w!("Segoe UI Variable Text"), w!("Segoe UI")]);
            let mono = family(&[w!("Cascadia Mono"), w!("Consolas"), w!("Courier New")]);
            let icons = family(&[w!("Segoe Fluent Icons"), w!("Segoe MDL2 Assets")]);
            let make = |name, weight, size: f32| {
                let format = self.write.CreateTextFormat(
                    name,
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size * scale,
                    w!("fr-FR"),
                )?;
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                Result::Ok(format)
            };
            let normal = DWRITE_FONT_WEIGHT_NORMAL;
            let formats = [
                make(ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 14.5)?,
                make(ui, normal, 14.0)?,
                make(ui, normal, 12.0)?,
                make(mono, normal, 13.0)?,
                make(icons, normal, 15.0)?,
                make(icons, normal, 44.0)?,
                make(ui, normal, 14.0)?,
                make(ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 21.0)?,
            ];
            formats[Style::Message as usize].SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            for format in &formats[..3] {
                let sign = self.write.CreateEllipsisTrimmingSign(format)?;
                let trimming = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                };
                format.SetTrimming(&trimming, &sign)?;
            }
            let sample =
                self.write
                    .CreateTextLayout(&[u16::from(b'0'); 10], &formats[3], 9999.0, 999.0)?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            sample.GetMetrics(&mut metrics)?;
            let cell = (metrics.width / 10.0, (metrics.height * 1.22).round());
            formats[3].SetIncrementalTabStop(cell.0 * rquicklook::layout::TAB as f32)?;
            Ok(Fonts {
                scale,
                formats,
                cell,
            })
        }
    }

    /// Dessine une image complète. La cible perdue (pilote, session) est recréée une fois.
    pub fn frame(
        &mut self,
        palette: Palette,
        scale: f32,
        mut draw: impl FnMut(&Canvas) -> Result<()>,
    ) -> Result<()> {
        for attempt in 0..2 {
            self.fonts(scale)?;
            self.prepare_target(palette)?;
            let (Some(target), Some(fonts)) = (&self.target, &self.fonts) else {
                break;
            };
            let canvas = Canvas {
                target,
                fonts,
                write: &self.write,
                palette,
                scale,
            };
            // SAFETY : BeginDraw et EndDraw sont toujours appariés.
            let result = unsafe {
                target.target.BeginDraw();
                target.target.Clear(Some(&palette.background));
                let drawn = draw(&canvas);
                target.target.EndDraw(None, None).and(drawn)
            };
            match result {
                Err(e) if e.code() == D2DERR_RECREATE_TARGET && attempt == 0 => self.target = None,
                other => return other,
            }
        }
        Ok(())
    }

    fn prepare_target(&mut self, palette: Palette) -> Result<()> {
        let mut client = RECT::default();
        // SAFETY : fenêtre détenue par l'application ; structures locales.
        unsafe {
            GetClientRect(self.window, &mut client)?;
            let size = (client.right.max(1) as u32, client.bottom.max(1) as u32);
            let pixels = D2D_SIZE_U {
                width: size.0,
                height: size.1,
            };
            if let Some(t) = &mut self.target {
                if t.palette == palette && t.moving == self.moving {
                    if t.size != size {
                        t.target.Resize(&pixels)?;
                        t.size = size;
                    }
                    return Ok(());
                }
            }
            self.target = None;
            let target = self.factory.CreateHwndRenderTarget(
                &D2D1_RENDER_TARGET_PROPERTIES {
                    // Rendu logiciel : quelques Mio au lieu du pilote 3D complet, et
                    // aucune latence de création. Une vidéo en plein écran coûterait alors
                    // plus d'un cœur : DEFAULT prend la carte graphique si elle convient.
                    // Mesures dans docs/DECISIONS.md.
                    r#type: if self.moving {
                        D2D1_RENDER_TARGET_TYPE_DEFAULT
                    } else {
                        D2D1_RENDER_TARGET_TYPE_SOFTWARE
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                },
                &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd: self.window,
                    pixelSize: pixels,
                    presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY,
                },
            )?;
            let brush = target.CreateSolidColorBrush(&palette.text, None)?;
            let selected = target.CreateSolidColorBrush(&palette.selected_text, None)?;
            let tokens = palette
                .tokens
                .iter()
                .map(|c| target.CreateSolidColorBrush(c, None))
                .collect::<Result<_>>()?;
            self.target = Some(Target {
                target,
                brush,
                tokens,
                selected,
                size,
                palette,
                moving: self.moving,
            });
        }
        Ok(())
    }
}

pub struct Canvas<'a> {
    target: &'a Target,
    fonts: &'a Fonts,
    write: &'a IDWriteFactory,
    pub palette: Palette,
    pub scale: f32,
}

// SAFETY (tout le bloc) : appels Direct2D sur une cible valide, entre BeginDraw et
// EndDraw, avec des structures locales. Aucun pointeur n'est conservé.
impl Canvas<'_> {
    pub fn size(&self) -> (f32, f32) {
        (self.target.size.0 as f32, self.target.size.1 as f32)
    }

    pub fn cell(&self) -> (f32, f32) {
        self.fonts.cell
    }

    fn brush(&self, color: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.target.brush.SetColor(&color) };
        &self.target.brush
    }

    pub fn fill(&self, rect: Area, color: Color) {
        unsafe { self.target.target.FillRectangle(&rect, self.brush(color)) }
    }

    pub fn round(&self, rect: Area, radius: f32, color: Color) {
        let shape = rounded(rect, radius);
        unsafe {
            self.target
                .target
                .FillRoundedRectangle(&shape, self.brush(color))
        }
    }

    pub fn outline(&self, rect: Area, radius: f32, width: f32, color: Color) {
        let shape = rounded(rect, radius);
        unsafe {
            self.target
                .target
                .DrawRoundedRectangle(&shape, self.brush(color), width, None)
        }
    }

    pub fn clip(&self, rect: Area, draw: impl FnOnce() -> Result<()>) -> Result<()> {
        unsafe {
            self.target
                .target
                .PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_ALIASED);
            let result = draw();
            self.target.target.PopAxisAlignedClip();
            result
        }
    }

    pub fn text(&self, text: &str, rect: Area, style: Style, align: Align, color: Color) {
        let format = &self.fonts.formats[style as usize];
        let utf16: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let _ = format.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            self.target.target.DrawText(
                &utf16,
                format,
                &rect,
                self.brush(color),
                D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// Largeur d'un texte sur une ligne.
    pub fn measure(&self, text: &str, style: Style) -> f32 {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let mut metrics = DWRITE_TEXT_METRICS::default();
        unsafe {
            let layout =
                self.write
                    .CreateTextLayout(&utf16, &self.fonts.formats[style as usize], 1e5, 1e3);
            if let Ok(layout) = layout {
                let _ = layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                let _ = layout.GetMetrics(&mut metrics);
            }
        }
        metrics.widthIncludingTrailingWhitespace.ceil()
    }

    /// Rangée de code colorée, dont le coin haut gauche est `at`.
    ///
    /// `marked` : partie sélectionnée. `through` : la sélection continue à la ligne suivante.
    /// `found` : occurrences d'une recherche, encadrées pour garder les couleurs lisibles.
    pub fn code(
        &self,
        text: &str,
        spans: &[Span],
        at: (f32, f32),
        marked: Range<usize>,
        through: bool,
        found: &[Range<usize>],
    ) -> Result<()> {
        let text = drawable(text);
        let layout = mono_layout(self.write, self.fonts, text)?;
        unsafe {
            // Conversion octets → UTF-16 en un seul passage : les plages sont croissantes.
            let (mut byte, mut unit) = (0, 0u32);
            let mut to_units = |target: usize| {
                let target = target.min(text.len());
                unit += text[byte..target].encode_utf16().count() as u32;
                byte = target;
                unit
            };
            for (range, token) in spans.iter().take_while(|(r, _)| r.start < text.len()) {
                let start = to_units(range.start);
                let end = to_units(range.end);
                let index = match token {
                    Token::Keyword => 0,
                    Token::Text => 1,
                    Token::Number => 2,
                    Token::Comment => 3,
                    Token::Name => 4,
                };
                layout.SetDrawingEffect(
                    &self.target.tokens[index],
                    DWRITE_TEXT_RANGE {
                        startPosition: start,
                        length: end - start,
                    },
                )?;
            }
            let units = |r: &Range<usize>| {
                let (start, end) = (r.start.min(text.len()), r.end.min(text.len()));
                let before = text[..start].encode_utf16().count() as u32;
                (before, text[start..end].encode_utf16().count() as u32)
            };
            for (start, length) in found.iter().map(units).filter(|(_, n)| *n > 0) {
                for box_ in boxes(&layout, start, length, at)? {
                    let mut frame = self.row(box_.left, box_.left + box_.width, at.1);
                    frame.top += self.scale;
                    frame.bottom -= self.scale;
                    self.outline(frame, 2.0 * self.scale, self.scale, self.palette.accent);
                }
            }
            let (start, length) = units(&marked);
            if length > 0 {
                for box_ in boxes(&layout, start, length, at)? {
                    self.fill(
                        self.row(box_.left, box_.left + box_.width, at.1),
                        self.palette.selection,
                    );
                }
                layout.SetDrawingEffect(
                    &self.target.selected,
                    DWRITE_TEXT_RANGE {
                        startPosition: start,
                        length,
                    },
                )?;
            }
            if through {
                // Saut de ligne sélectionné : une demi-colonne après le texte.
                let mut size = DWRITE_TEXT_METRICS::default();
                layout.GetMetrics(&mut size)?;
                let end = at.0 + size.widthIncludingTrailingWhitespace;
                let mark = self.row(end, end + self.fonts.cell.0 / 2.0, at.1);
                self.fill(mark, self.palette.selection);
            }
            self.target.target.DrawTextLayout(
                Vector2 { X: at.0, Y: at.1 },
                &layout,
                self.brush(self.palette.text),
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
        }
        Ok(())
    }

    fn row(&self, left: f32, right: f32, top: f32) -> Area {
        area(left.round(), top, right.round(), top + self.fonts.cell.1)
    }

    /// Copie une image de vidéo ou de GIF, en réutilisant `image` si elle convient.
    ///
    /// # Safety
    /// `pixels` désigne `size.0 * size.1` pixels lisibles.
    pub unsafe fn video(
        &self,
        image: &mut Option<Image>,
        pixels: *const u8,
        size: (u32, u32),
        opaque: bool,
    ) -> Result<()> {
        if let Some(old) = image.as_ref().filter(|i| i.belongs_to(self)) {
            let have = old.image.GetPixelSize();
            if (have.width, have.height) == size {
                return old.image.CopyFromMemory(None, pixels.cast(), size.0 * 4);
            }
        }
        let properties = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: if opaque {
                    D2D1_ALPHA_MODE_IGNORE
                } else {
                    D2D1_ALPHA_MODE_PREMULTIPLIED
                },
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let pixel_size = D2D_SIZE_U {
            width: size.0,
            height: size.1,
        };
        *image = Some(Image {
            image: self.target.target.CreateBitmap(
                pixel_size,
                Some(pixels.cast()),
                size.0 * 4,
                &properties,
            )?,
            target: self.target.target.as_raw() as usize,
        });
        Ok(())
    }

    pub fn bitmap(&self, bitmap: &rquicklook::preview::Bitmap) -> Result<Image> {
        let properties = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let size = D2D_SIZE_U {
            width: bitmap.width,
            height: bitmap.height,
        };
        debug_assert_eq!(
            bitmap.pixels.len(),
            bitmap.width as usize * bitmap.height as usize * 4
        );
        let image = unsafe {
            self.target.target.CreateBitmap(
                size,
                Some(bitmap.pixels.as_ptr().cast()),
                bitmap.width * 4,
                &properties,
            )?
        };
        Ok(Image {
            image,
            target: self.target.target.as_raw() as usize,
        })
    }

    /// Dessine l'image centrée en `center`, à la taille affichée `size` (rotation comprise).
    pub fn image(&self, image: &Image, center: (f32, f32), size: (f32, f32), quarter_turns: u8) {
        let (w, h) = if quarter_turns % 2 == 1 {
            (size.1, size.0)
        } else {
            size
        };
        let rect = area(
            (center.0 - w / 2.0).round(),
            (center.1 - h / 2.0).round(),
            (center.0 + w / 2.0).round(),
            (center.1 + h / 2.0).round(),
        );
        unsafe {
            let target = &self.target.target;
            let pivot = Vector2 {
                X: center.0,
                Y: center.1,
            };
            let turn = Matrix3x2::rotation_around(f32::from(quarter_turns) * 90.0, pivot);
            target.SetTransform(&turn);
            target.DrawBitmap(
                &image.image,
                Some(&rect),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
            target.SetTransform(&Matrix3x2::identity());
        }
    }
}

/// Une ligne sans retour peut mesurer un mégaoctet : borner ce qui part au dessin.
fn drawable(text: &str) -> &str {
    const MAX: usize = 4096;
    let mut end = text.len().min(MAX);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn mono_layout(write: &IDWriteFactory, fonts: &Fonts, text: &str) -> Result<IDWriteTextLayout> {
    let utf16: Vec<u16> = text.encode_utf16().collect();
    let format = &fonts.formats[Style::Mono as usize];
    // SAFETY : interfaces DirectWrite valides, texte copié par l'appel.
    unsafe {
        format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
        write.CreateTextLayout(&utf16, format, 1e6, fonts.cell.1)
    }
}

/// Convertit une position UTF-16 en position dans la chaîne.
fn byte_of(text: &str, units: u32) -> usize {
    let mut seen = 0;
    for (i, c) in text.char_indices() {
        if seen >= units {
            return i;
        }
        seen += c.len_utf16() as u32;
    }
    text.len()
}

/// Rectangles couverts par une plage : plusieurs si le sens de lecture change.
fn boxes(
    layout: &IDWriteTextLayout,
    start: u32,
    length: u32,
    at: (f32, f32),
) -> Result<Vec<DWRITE_HIT_TEST_METRICS>> {
    let mut found = vec![DWRITE_HIT_TEST_METRICS::default(); 8];
    let mut count = 0;
    // SAFETY : la tranche fixe le nombre d'éléments que l'appel peut écrire.
    unsafe {
        let hit = |found: &mut Vec<_>, count: &mut u32| {
            layout.HitTestTextRange(start, length, at.0, at.1, Some(found), count)
        };
        if let Err(error) = hit(&mut found, &mut count) {
            if count as usize <= found.len() {
                return Err(error);
            }
            found.resize(count as usize, Default::default());
            hit(&mut found, &mut count)?;
        }
    }
    found.truncate(count as usize);
    Ok(found)
}

/// Copie d'un bitmap côté Direct2D, liée à la cible qui l'a créée.
pub struct Image {
    image: ID2D1Bitmap,
    target: usize,
}

impl Image {
    pub fn belongs_to(&self, canvas: &Canvas) -> bool {
        self.target == canvas.target.target.as_raw() as usize
    }
}

fn rounded(rect: Area, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect,
        radiusX: radius,
        radiusY: radius,
    }
}

pub fn wide(text: &str) -> HSTRING {
    HSTRING::from(text)
}
