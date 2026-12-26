//! Coloration légère : un seul passage par ligne, un octet d'état entre lignes.
//!
//! Volontairement approximative. Elle ne prétend pas analyser le langage, mais
//! reste linéaire et ne retient aucun arbre en mémoire.
use crate::lang::tr;
use std::ops::Range;
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    Plain,
    Markdown,
    Markup,
    Json,
    /// INI, TOML, YAML, .env : `clé = valeur` et commentaires `#`.
    Config,
    Rust,
    CFamily,
    CSharp,
    Java,
    Go,
    JavaScript,
    Css,
    Python,
    Shell,
    PowerShell,
    Sql,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Keyword,
    Text,
    Number,
    Comment,
    /// Clé, balise ou titre.
    Name,
}

pub type Span = (Range<usize>, Token);

struct Syntax {
    line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    quotes: &'static [u8],
    /// Délimiteurs de chaînes sur plusieurs lignes.
    long: &'static [&'static str],
    keywords: &'static [&'static str],
    ignore_case: bool,
}

const NONE: Syntax = Syntax {
    line: &[],
    block: None,
    quotes: b"",
    long: &[],
    keywords: &[],
    ignore_case: false,
};
const C_COMMENTS: Option<(&str, &str)> = Some(("/*", "*/"));

macro_rules! words {
    ($text:literal) => {{
        const COUNT: usize = count($text);
        const WORDS: [&str; COUNT] = split($text);
        &WORDS
    }};
}

const fn count(text: &str) -> usize {
    let bytes = text.as_bytes();
    let (mut i, mut n) = (0, 1);
    while i < bytes.len() {
        if bytes[i] == b' ' {
            n += 1;
        }
        i += 1;
    }
    n
}

const fn split<const N: usize>(text: &'static str) -> [&'static str; N] {
    let mut out = [""; N];
    let mut rest = text;
    let mut n = 0;
    while n < N {
        let bytes = rest.as_bytes();
        let mut i = 0;
        while i < bytes.len() && bytes[i] != b' ' {
            i += 1;
        }
        let (word, tail) = rest.split_at(i);
        out[n] = word;
        rest = if tail.is_empty() {
            ""
        } else {
            tail.split_at(1).1
        };
        n += 1;
    }
    out
}

impl Language {
    pub fn label(self) -> &'static str {
        match self {
            Self::Plain => tr("Texte", "Text"),
            Self::Markdown => "Markdown",
            Self::Markup => tr("Balisage", "Markup"),
            Self::Json => "JSON",
            Self::Config => "Configuration",
            Self::Rust => "Rust",
            Self::CFamily => "C / C++",
            Self::CSharp => "C#",
            Self::Java => "Java / Kotlin",
            Self::Go => "Go",
            Self::JavaScript => "JavaScript / TypeScript",
            Self::Css => "CSS",
            Self::Python => "Python",
            Self::Shell => "Shell",
            Self::PowerShell => "PowerShell",
            Self::Sql => "SQL",
        }
    }

    /// L'extension ne choisit que des couleurs ; le contenu a déjà été reconnu comme texte.
    pub fn detect(path: &Path, text: &str) -> Self {
        let extension = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase());
        match extension.as_deref().unwrap_or_default() {
            "md" | "markdown" => Self::Markdown,
            "html" | "htm" | "xhtml" | "xml" | "svg" | "xaml" | "csproj" | "vcxproj" | "vue"
            | "plist" => Self::Markup,
            "json" | "jsonc" | "webmanifest" | "geojson" => Self::Json,
            "toml" | "yml" | "yaml" | "ini" | "cfg" | "conf" | "env" | "properties"
            | "gitignore" | "editorconfig" | "lock" => Self::Config,
            "rs" => Self::Rust,
            "c" | "h" | "cpp" | "cc" | "cxx" | "hpp" | "hxx" | "ino" => Self::CFamily,
            "cs" => Self::CSharp,
            "java" | "kt" | "kts" | "scala" | "groovy" | "gradle" => Self::Java,
            "go" => Self::Go,
            "js" | "mjs" | "cjs" | "jsx" | "ts" | "tsx" | "mts" => Self::JavaScript,
            "css" | "scss" | "less" => Self::Css,
            "py" | "pyw" | "pyi" => Self::Python,
            "sh" | "bash" | "zsh" => Self::Shell,
            "ps1" | "psm1" | "psd1" => Self::PowerShell,
            "sql" => Self::Sql,
            _ => {
                let first = text.lines().next().unwrap_or_default();
                if first.starts_with("#!") && first.contains("python") {
                    Self::Python
                } else if first.starts_with("#!") && first.contains("sh") {
                    Self::Shell
                } else if first.starts_with("<?xml") {
                    Self::Markup
                } else {
                    Self::Plain
                }
            }
        }
    }

    fn syntax(self) -> &'static Syntax {
        match self {
            Self::Plain | Self::Markdown | Self::Markup => &NONE,
            Self::Json => &Syntax {
                line: &["//"],
                quotes: b"\"",
                keywords: &["false", "null", "true"],
                ..NONE
            },
            Self::Config => &Syntax {
                line: &["#", ";"],
                quotes: b"\"'",
                long: &["\"\"\"", "'''"],
                keywords: words!("false no null off on true yes"),
                ..NONE
            },
            Self::Rust => &Syntax {
                line: &["//"],
                block: C_COMMENTS,
                quotes: b"\"",
                keywords: words!("as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while"),
                ..NONE
            },
            Self::CFamily => &Syntax {
                line: &["//"],
                block: C_COMMENTS,
                quotes: b"\"'",
                keywords: words!("auto bool break case catch char class const constexpr continue default delete do double else enum explicit extern false float for if inline int long namespace new nullptr operator override private protected public return short signed sizeof static struct switch template this throw true try typedef typename union unsigned using virtual void volatile while #define #endif #if #ifdef #ifndef #include #pragma"),
                ..NONE
            },
            Self::CSharp => &Syntax {
                line: &["//"],
                block: C_COMMENTS,
                quotes: b"\"'",
                keywords: words!("abstract as async await base bool break case catch char class const continue decimal default do double else enum false finally float for foreach get if in int interface internal is long namespace new null object out override private protected public readonly record ref return sealed set static string struct switch this throw true try using var virtual void while yield"),
                ..NONE
            },
            Self::Java => &Syntax {
                line: &["//"],
                block: C_COMMENTS,
                quotes: b"\"'",
                long: &["\"\"\""],
                keywords: words!("abstract boolean break case catch char class companion continue data default do double else enum extends false final finally float for fun if implements import in int interface internal is long new null object open override package private protected public return short static super switch this throw throws true try val var void when while"),
                ..NONE
            },
            Self::Go => &Syntax {
                line: &["//"],
                block: C_COMMENTS,
                quotes: b"\"'",
                long: &["`"],
                keywords: words!("break case chan const continue default defer else fallthrough false for func go if import interface map nil package range return select struct switch true type var"),
                ..NONE
            },
            Self::JavaScript => &Syntax {
                line: &["//"],
                block: C_COMMENTS,
                quotes: b"\"'",
                long: &["`"],
                keywords: words!("async await break case catch class const continue default delete do else enum export extends false finally for from function if implements import in instanceof interface let new null of return static super switch this throw true try type typeof undefined var void while yield"),
                ..NONE
            },
            Self::Css => &Syntax {
                block: C_COMMENTS,
                quotes: b"\"'",
                keywords: words!("@font-face @import @keyframes @layer @media @supports !important"),
                ..NONE
            },
            Self::Python => &Syntax {
                line: &["#"],
                quotes: b"\"'",
                long: &["\"\"\"", "'''"],
                keywords: words!("and as assert async await break class continue def del elif else except False finally for from global if import in is lambda None nonlocal not or pass raise return self True try while with yield"),
                ..NONE
            },
            Self::Shell => &Syntax {
                line: &["#"],
                quotes: b"\"'",
                keywords: words!("case do done elif else esac exit export fi for function if in local return set then until while"),
                ..NONE
            },
            Self::PowerShell => &Syntax {
                line: &["#"],
                block: Some(("<#", "#>")),
                quotes: b"\"'",
                keywords: words!("begin break catch continue do else elseif end exit filter finally for foreach function if in param process return switch throw trap try until using while"),
                ignore_case: true,
                ..NONE
            },
            Self::Sql => &Syntax {
                line: &["--"],
                block: C_COMMENTS,
                quotes: b"'\"",
                keywords: words!("alter and as asc begin between by case commit constraint create default delete desc distinct drop else end exists foreign from group having in index inner insert into is join key left like limit not null offset on or order outer primary references right rollback select set table then union unique update values view when where with"),
                ignore_case: true,
                ..NONE
            },
        }
    }

    /// Colore une ligne. `state` vaut 0 au début du texte ; la valeur renvoyée
    /// s'applique à la ligne suivante. Les plages sont croissantes et disjointes.
    pub fn line(self, line: &str, state: u8, mut emit: impl FnMut(Span)) -> u8 {
        match self {
            Self::Plain => 0,
            Self::Markdown => markdown(line, state, emit),
            Self::Markup => markup(line, state, emit),
            _ => code(self, line, state, &mut emit),
        }
    }
}

const IN_BLOCK: u8 = 1;
const IN_TAG: u8 = 2;
/// Les états suivants désignent l'indice du délimiteur long ouvert.
const IN_LONG: u8 = 16;

fn code(language: Language, line: &str, state: u8, emit: &mut impl FnMut(Span)) -> u8 {
    let syntax = language.syntax();
    let bytes = line.as_bytes();
    let mut i = 0;
    match state {
        IN_BLOCK => {
            let end = syntax.block.and_then(|(_, close)| find_end(line, 0, close));
            emit((0..end.unwrap_or(line.len()), Token::Comment));
            match end {
                Some(e) => i = e,
                None => return IN_BLOCK,
            }
        }
        s if s >= IN_LONG => {
            let close = syntax.long.get(usize::from(s - IN_LONG));
            let end = close.and_then(|c| find_end(line, 0, c));
            emit((0..end.unwrap_or(line.len()), Token::Text));
            match end {
                Some(e) => i = e,
                None => return s,
            }
        }
        _ => {}
    }
    if language == Language::Config && i == 0 {
        if let Some(end) = config_key(line) {
            let start = line.len() - line.trim_start().len();
            emit((start..end, Token::Name));
            i = end;
        }
    }
    while i < bytes.len() {
        let rest = &bytes[i..];
        let c = bytes[i];
        let starts_word = i == 0 || !is_word(bytes[i - 1]);
        if syntax.line.iter().any(|m| rest.starts_with(m.as_bytes()))
            // `#` au milieu d'un mot (couleur, ancre) n'ouvre pas un commentaire.
            && (c != b'#' && c != b';' || i == 0 || bytes[i - 1].is_ascii_whitespace())
        {
            emit((i..line.len(), Token::Comment));
            return 0;
        }
        if let Some((open, close)) = syntax.block {
            if rest.starts_with(open.as_bytes()) {
                match find_end(line, i + open.len(), close) {
                    Some(end) => {
                        emit((i..end, Token::Comment));
                        i = end;
                        continue;
                    }
                    None => {
                        emit((i..line.len(), Token::Comment));
                        return IN_BLOCK;
                    }
                }
            }
        }
        if let Some(index) = syntax
            .long
            .iter()
            .position(|d| rest.starts_with(d.as_bytes()))
        {
            let delimiter = syntax.long[index];
            match find_end(line, i + delimiter.len(), delimiter) {
                Some(end) => {
                    emit((i..end, Token::Text));
                    i = end;
                    continue;
                }
                None => {
                    emit((i..line.len(), Token::Text));
                    return IN_LONG + index as u8;
                }
            }
        }
        if syntax.quotes.contains(&c) {
            let end = quoted(bytes, i);
            let is_key = language == Language::Json && line[end..].trim_start().starts_with(':');
            emit((i..end, if is_key { Token::Name } else { Token::Text }));
            i = end;
        } else if c.is_ascii_digit() && starts_word {
            let end = scan(bytes, i, |b| is_word(b) || b == b'.');
            emit((i..end, Token::Number));
            i = end;
        } else if is_word(c) || matches!(c, b'#' | b'@' | b'!') {
            let end = scan(bytes, i + 1, |b| {
                is_word(b) || (language == Language::Css && b == b'-')
            });
            let word = &line[i..end];
            let known = syntax
                .keywords
                .iter()
                .any(|k| *k == word || (syntax.ignore_case && k.eq_ignore_ascii_case(word)));
            if known {
                emit((i..end, Token::Keyword));
            }
            i = end;
        } else {
            i += 1;
        }
    }
    0
}

/// Fin de la clé dans `clé = valeur`, `clé: valeur` ou `[section]`.
fn config_key(line: &str) -> Option<usize> {
    let trimmed = line.trim_start();
    let start = line.len() - trimmed.len();
    if trimmed.starts_with('[') {
        return trimmed.find(']').map(|e| start + trimmed[..e].len() + 1);
    }
    if trimmed.starts_with(['#', ';', '"', '\'']) {
        return None;
    }
    let end = trimmed.find(['=', ':'])?;
    let key = trimmed[..end].trim_end();
    (!key.is_empty() && !key.contains(['"', '#'])).then_some(start + key.len())
}

fn markdown(line: &str, state: u8, mut emit: impl FnMut(Span)) -> u8 {
    let trimmed = line.trim_start();
    let fence = trimmed.starts_with("```") || trimmed.starts_with("~~~");
    if fence || state == IN_BLOCK {
        emit((0..line.len(), Token::Text));
        return if fence == (state == IN_BLOCK) {
            0
        } else {
            IN_BLOCK
        };
    }
    if trimmed.starts_with('#') {
        emit((0..line.len(), Token::Name));
    } else if trimmed.starts_with('>') {
        emit((0..line.len(), Token::Comment));
    } else {
        let mut open = None;
        for (i, _) in line.match_indices('`') {
            match open.take() {
                Some(start) => emit((start..i + 1, Token::Text)),
                None => open = Some(i),
            }
        }
    }
    0
}

fn markup(line: &str, state: u8, mut emit: impl FnMut(Span)) -> u8 {
    let bytes = line.as_bytes();
    let (mut i, mut state) = (0, state);
    while i < bytes.len() {
        match state {
            IN_BLOCK => match find_end(line, i, "-->") {
                Some(end) => {
                    emit((i..end, Token::Comment));
                    i = end;
                    state = 0;
                }
                None => {
                    emit((i..line.len(), Token::Comment));
                    return IN_BLOCK;
                }
            },
            IN_TAG => match bytes[i] {
                b'>' => {
                    emit((i..i + 1, Token::Keyword));
                    i += 1;
                    state = 0;
                }
                b'"' | b'\'' => {
                    let end = quoted(bytes, i);
                    emit((i..end, Token::Text));
                    i = end;
                }
                b if is_word(b) => {
                    let end = scan(bytes, i, |b| is_word(b) || matches!(b, b'-' | b':'));
                    emit((i..end, Token::Name));
                    i = end;
                }
                _ => i += 1,
            },
            _ => match line[i..].find('<').map(|p| p + i) {
                None => break,
                Some(p) if line[p..].starts_with("<!--") => {
                    i = p;
                    state = IN_BLOCK;
                }
                Some(p) => {
                    let end = scan(bytes, p + 1, |b| {
                        is_word(b) || matches!(b, b'/' | b'!' | b'?' | b'-' | b':')
                    });
                    if end > p + 1 {
                        emit((p..end, Token::Keyword));
                        state = IN_TAG;
                    }
                    i = end;
                }
            },
        }
    }
    state
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

fn scan(bytes: &[u8], from: usize, keep: impl Fn(u8) -> bool) -> usize {
    bytes[from..]
        .iter()
        .position(|b| !keep(*b))
        .map_or(bytes.len(), |n| from + n)
}

/// Fin d'une chaîne sur une ligne, guillemet fermant compris.
fn quoted(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b if b == bytes[start] => return i + 1,
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

fn find_end(line: &str, from: usize, needle: &str) -> Option<usize> {
    line[from..].find(needle).map(|p| from + p + needle.len())
}
