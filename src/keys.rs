//! Politique clavier : décide, sans appel système, du sort d'une touche.
use std::fmt;

/// Codes de touches virtuelles Windows utilisés par la politique.
pub const VK_ESCAPE: u16 = 0x1B;
pub const VK_SPACE: u16 = 0x20;
const VK_F1: u16 = 0x70;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub key: u16,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Default for Shortcut {
    fn default() -> Self {
        Self::plain(VK_SPACE)
    }
}

impl Shortcut {
    pub const fn plain(key: u16) -> Self {
        Self {
            key,
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let mut shortcut = Self::plain(0);
        let lower = text.to_ascii_lowercase();
        let mut parts = lower.split('+').map(str::trim).peekable();
        while let Some(part) = parts.next() {
            if parts.peek().is_some() {
                match part {
                    "ctrl" => shortcut.ctrl = true,
                    "alt" => shortcut.alt = true,
                    "shift" => shortcut.shift = true,
                    _ => return Err(format!("Modificateur inconnu : {part}")),
                }
                continue;
            }
            shortcut.key = match part.as_bytes() {
                b"space" => VK_SPACE,
                b"escape" => VK_ESCAPE,
                [c @ (b'a'..=b'z' | b'0'..=b'9')] => u16::from(c.to_ascii_uppercase()),
                [b'f', digits @ ..] => match std::str::from_utf8(digits).map(str::parse::<u16>) {
                    Ok(Ok(n @ 1..=24)) => VK_F1 + n - 1,
                    _ => return Err(format!("Touche inconnue : {part}")),
                },
                _ => return Err(format!("Touche inconnue : {part}")),
            };
        }
        if is_letter_or_digit(shortcut.key) && !(shortcut.ctrl || shortcut.alt) {
            return Err("Une lettre ou un chiffre exige Ctrl ou Alt".into());
        }
        Ok(shortcut)
    }

    /// Raccourci d'ouverture : Échap reste réservé à la fermeture.
    pub fn parse_activation(text: &str) -> Result<Self, String> {
        match Self::parse(text)? {
            s if s.key == VK_ESCAPE => Err("Échap est réservé à la fermeture".into()),
            s => Ok(s),
        }
    }
}

fn is_letter_or_digit(key: u16) -> bool {
    u8::try_from(key).is_ok_and(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [
            (self.ctrl, "ctrl+"),
            (self.alt, "alt+"),
            (self.shift, "shift+"),
        ] {
            if on {
                f.write_str(name)?;
            }
        }
        match self.key {
            VK_SPACE => f.write_str("space"),
            VK_ESCAPE => f.write_str("escape"),
            k @ VK_F1..=0x87 => write!(f, "f{}", k - VK_F1 + 1),
            k => write!(f, "{}", (k as u8 as char).to_ascii_lowercase()),
        }
    }
}

/// Élément qui détient le focus clavier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    /// Liste de fichiers de l'Explorateur ou du bureau.
    FileList,
    /// Renommage, recherche, barre d'adresse…
    TextField,
    /// Notre fenêtre, qui traite elle-même ses touches.
    Preview,
    Other,
}

#[derive(Clone, Copy, Debug)]
pub struct KeyContext {
    pub surface: Surface,
    pub preview_open: bool,
    /// Touche que nous venons de rendre à l’Explorateur. Les autres touches simulées
    /// (clavier tactile, outils d’accessibilité) sont traitées normalement.
    pub replayed: bool,
    pub repeat: bool,
    /// Une lettre vient d'être tapée : l'espace complète une recherche par nom.
    pub typing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    /// Laisser la touche à l'application active.
    Pass,
    Toggle,
    Close,
    /// Retenir sans agir (répétition automatique).
    Swallow,
}

/// En cas de doute, la touche reste native.
pub fn decide(activation: &Shortcut, pressed: Shortcut, ctx: KeyContext) -> KeyAction {
    if ctx.surface != Surface::FileList || ctx.replayed {
        return KeyAction::Pass;
    }
    if pressed == *activation {
        let ambiguous = pressed == Shortcut::plain(VK_SPACE) && ctx.typing;
        return match (ambiguous, ctx.repeat) {
            (true, _) => KeyAction::Pass,
            (_, true) => KeyAction::Swallow,
            _ => KeyAction::Toggle,
        };
    }
    if ctx.preview_open && pressed == Shortcut::plain(VK_ESCAPE) {
        return KeyAction::Close;
    }
    KeyAction::Pass
}
