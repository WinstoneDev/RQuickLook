//! Formats numériques d'Excel : « # ##0,00 € », « jj/mm/aaaa », « 0% »…
use super::model::Rgb;
use crate::lang::tr;

/// Habitudes régionales, lues dans Windows par l'hôte.
#[derive(Clone, Debug)]
pub struct Locale {
    pub decimal: String,
    pub group: String,
    /// Date courte, écrite comme un format d'Excel.
    pub date: String,
}

impl Default for Locale {
    fn default() -> Self {
        Self {
            decimal: ",".into(),
            group: "\u{202F}".into(),
            date: "dd/mm/yyyy".into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Formatted {
    pub text: String,
    pub color: Option<Rgb>,
}

/// Formats prédéfinis, connus d'Excel par leur seul numéro.
pub fn builtin(id: u32) -> &'static str {
    match id {
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        5 | 6 => "#,##0 €;-#,##0 €",
        7 | 8 => "#,##0.00 €;-#,##0.00 €",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        12 => "# ?/?",
        13 => "# ??/??",
        14 => "SHORT",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "SHORT h:mm",
        37 | 38 => "#,##0;-#,##0",
        39 | 40 => "#,##0.00;-#,##0.00",
        41 => "#,##0;-#,##0;-",
        42 => "#,##0 €;-#,##0 €;-",
        43 => "#,##0.00;-#,##0.00;-",
        44 => "#,##0.00 €;-#,##0.00 €;-",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mm:ss.0",
        48 => "##0.0E+0",
        49 => "@",
        _ => "General",
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Text(String),
    Digit(char),
    Point,
    Comma,
    Percent,
    Power(bool),
    Slash,
    /// Lettre de date et nombre de répétitions.
    Date(char, usize),
    Elapsed(char, usize),
    HalfDay(bool),
    General,
    At,
}

#[derive(Default)]
struct Section {
    tokens: Vec<Token>,
    color: Option<Rgb>,
    test: Option<(String, f64)>,
}

fn sections(code: &str) -> Vec<Section> {
    let chars: Vec<char> = code.chars().collect();
    let mut out = vec![Section::default()];
    let mut i = 0;
    let starts = |i: usize, what: &str| {
        what.chars()
            .enumerate()
            .all(|(k, c)| chars.get(i + k).is_some_and(|d| d.eq_ignore_ascii_case(&c)))
    };
    while i < chars.len() {
        let section = out.last_mut().expect("toujours une section");
        let text = |s: &mut Section, c: char| match s.tokens.last_mut() {
            Some(Token::Text(t)) => t.push(c),
            _ => s.tokens.push(Token::Text(c.into())),
        };
        let c = chars[i];
        i += 1;
        match c {
            ';' => out.push(Section::default()),
            '"' => {
                while let Some(c) = chars.get(i).filter(|c| **c != '"') {
                    text(section, *c);
                    i += 1;
                }
                i += 1;
            }
            '\\' => {
                if let Some(c) = chars.get(i) {
                    text(section, *c);
                }
                i += 1;
            }
            // Espace de la largeur du caractère suivant, puis remplissage.
            '_' => {
                text(section, ' ');
                i += 1;
            }
            '*' => i += 1,
            '[' => {
                let end = chars[i..].iter().position(|c| *c == ']');
                let end = i + end.unwrap_or(chars.len() - i);
                let inside: String = chars[i..end].iter().collect();
                i = end + 1;
                bracket(section, &inside);
            }
            '0' | '#' | '?' => section.tokens.push(Token::Digit(c)),
            '.' => section.tokens.push(Token::Point),
            ',' => section.tokens.push(Token::Comma),
            '%' => section.tokens.push(Token::Percent),
            '@' => section.tokens.push(Token::At),
            '/' => section.tokens.push(Token::Slash),
            'E' | 'e' if matches!(chars.get(i), Some('+' | '-')) => {
                section.tokens.push(Token::Power(chars[i] == '+'));
                i += 1;
            }
            'G' | 'g' if starts(i - 1, "General") => {
                section.tokens.push(Token::General);
                i += 6;
            }
            'A' | 'a' if starts(i - 1, "AM/PM") => {
                section.tokens.push(Token::HalfDay(true));
                i += 4;
            }
            'A' | 'a' if starts(i - 1, "A/P") => {
                section.tokens.push(Token::HalfDay(false));
                i += 2;
            }
            'y' | 'Y' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' | 'e' => {
                let letter = c.to_ascii_lowercase();
                let mut count = 1;
                while chars
                    .get(i)
                    .is_some_and(|c| c.to_ascii_lowercase() == letter)
                {
                    count += 1;
                    i += 1;
                }
                section.tokens.push(match letter {
                    'e' => Token::Date('y', 4),
                    l => Token::Date(l, count),
                });
            }
            c => text(section, c),
        }
    }
    out
}

fn bracket(section: &mut Section, inside: &str) {
    let lower = inside.to_ascii_lowercase();
    // [$€-40C] : symbole monétaire et langue.
    if let Some(money) = inside.strip_prefix('$') {
        let symbol = money.split('-').next().unwrap_or_default();
        if !symbol.is_empty() {
            section.tokens.push(Token::Text(symbol.into()));
        }
    } else if inside.starts_with(['<', '>', '=']) {
        let cut = inside.find(|c| !"<>=".contains(c)).unwrap_or(inside.len());
        if let Ok(limit) = inside[cut..].trim().parse() {
            section.test = Some((inside[..cut].into(), limit));
        }
    } else if let Some(letter @ ('h' | 'm' | 's')) = lower.chars().next() {
        if lower.chars().all(|c| c == letter) {
            section.tokens.push(Token::Elapsed(letter, lower.len()));
        }
    }
    section.color = match lower.as_str() {
        "red" | "rouge" => Some(0xFF0000),
        "blue" | "bleu" => Some(0x0000FF),
        "green" | "vert" => Some(0x00A000),
        "black" | "noir" => Some(0),
        "white" | "blanc" => Some(0xFFFFFF),
        "yellow" | "jaune" => Some(0xFFFF00),
        "magenta" => Some(0xFF00FF),
        "cyan" => Some(0x00FFFF),
        "color10" | "couleur10" => Some(0x008000),
        _ => section.color,
    };
}

/// Texte d'une cellule qui n'est pas un nombre.
pub fn text(value: &str, code: &str) -> String {
    if code == "General" || code == "@" || !code.contains('@') {
        return value.into();
    }
    let all = sections(code);
    let Some(section) = all.iter().find(|s| s.tokens.contains(&Token::At)) else {
        return value.into();
    };
    let parts = section.tokens.iter().map(|t| match t {
        Token::At => value,
        Token::Text(t) => t,
        _ => "",
    });
    parts.collect()
}

pub fn format(value: f64, code: &str, date1904: bool, locale: &Locale) -> Formatted {
    if !value.is_finite() {
        return Formatted::default();
    }
    let long;
    let code = if code.contains("SHORT") {
        long = code.replace("SHORT", &locale.date);
        &long
    } else {
        code
    };
    let all = sections(code);
    let holds = |s: &Section| match &s.test {
        Some((op, limit)) => match op.as_str() {
            "<" => value < *limit,
            "<=" => value <= *limit,
            ">" => value > *limit,
            ">=" => value >= *limit,
            "<>" => value != *limit,
            _ => value == *limit,
        },
        None => true,
    };
    let numeric = all
        .iter()
        .filter(|s| !s.tokens.contains(&Token::At))
        .count();
    let (index, signed) = if all.iter().any(|s| s.test.is_some()) {
        (all.iter().position(holds).unwrap_or(all.len() - 1), true)
    } else {
        match numeric {
            0 | 1 => (0, true),
            _ if value < 0.0 => (1, false),
            2 => (0, true),
            _ => (if value == 0.0 { 2 } else { 0 }, true),
        }
    };
    let section = &all[index.min(all.len() - 1)];
    let dated = |t: &Token| matches!(t, Token::Date(..) | Token::Elapsed(..) | Token::HalfDay(_));
    let text = if section.tokens.iter().any(dated) {
        date(value, &section.tokens, date1904, locale)
    } else {
        let amount = if signed { value } else { value.abs() };
        number(amount, &section.tokens, locale)
    };
    Formatted {
        text,
        color: section.color,
    }
}

/// Format « Standard » : onze caractères au plus.
pub fn general(value: f64, locale: &Locale) -> String {
    let size = value.abs();
    if size == 0.0 {
        return "0".into();
    }
    if !(1e-9..1e11).contains(&size) {
        let text = format!("{value:.5e}");
        let (mantissa, power) = text.split_once('e').unwrap_or((&text, "0"));
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        let power: i32 = power.parse().unwrap_or(0);
        let sign = if power < 0 { '-' } else { '+' };
        let mantissa = mantissa.replace('.', &locale.decimal);
        return format!("{mantissa}E{sign}{:02}", power.abs());
    }
    let whole = size.log10().floor().max(0.0) as usize + 1;
    let text = format!("{value:.*}", 10usize.saturating_sub(whole));
    let text = match text.contains('.') {
        true => text.trim_end_matches('0').trim_end_matches('.'),
        false => &text,
    };
    match text {
        "-0" => "0".into(),
        t => t.replace('.', &locale.decimal),
    }
}

fn number(value: f64, tokens: &[Token], locale: &Locale) -> String {
    use Token::*;
    if tokens.contains(&Slash) && tokens.iter().any(|t| matches!(t, Digit(_))) {
        return fraction(value, tokens);
    }
    let point = tokens.iter().position(|t| *t == Point);
    let power = tokens.iter().position(|t| matches!(t, Power(_)));
    let end = power.unwrap_or(tokens.len());
    let whole_end = point.unwrap_or(end);
    let is_digit = |t: &Token| matches!(t, Digit(_));
    let last = tokens[..end].iter().rposition(is_digit).unwrap_or(0);
    // Une virgule entre deux chiffres groupe ; après le dernier, elle divise par mille.
    let commas = |range: std::ops::Range<usize>| {
        tokens
            .get(range)
            .unwrap_or_default()
            .iter()
            .filter(|t| **t == Comma)
            .count()
    };
    let scale = commas(last..end);
    let grouped = commas(0..whole_end.min(last)) > 0;
    let percents = tokens.iter().filter(|t| **t == Percent).count();
    let mut value = value * 100f64.powi(percents as i32) / 1000f64.powi(scale as i32);
    let places = |r: &[Token]| r.iter().filter(|t| is_digit(t)).count();
    let whole = places(&tokens[..whole_end]);
    let decimals = point.map_or(0, |p| places(&tokens[p..end]));
    let mut exponent = 0i32;
    if power.is_some() && value != 0.0 {
        let step = whole.max(1) as i32;
        exponent = (value.abs().log10().floor() as i32).div_euclid(step) * step;
        if step == 1 {
            exponent = value.abs().log10().floor() as i32;
        }
        value /= 10f64.powi(exponent);
        let limit = 10f64.powi(step);
        let unit = 10f64.powi(decimals as i32);
        if (value.abs() * unit).round() / unit >= limit {
            value /= limit;
            exponent += step;
        }
    }
    // L'arrondi d'Excel éloigne de zéro ; l'epsilon compense 1,005 stocké 1,00499…
    let unit = 10f64.powi(decimals.min(15) as i32);
    let rounded = (value.abs() * unit * (1.0 + 1e-14)).round() / unit;
    let text = format!("{rounded:.*}", decimals.min(15));
    let (integer, decimal) = text.split_once('.').unwrap_or((&text, ""));
    let integer: Vec<char> = match integer {
        "0" => Vec::new(),
        i => i.chars().collect(),
    };
    let mut out = String::new();
    if value < 0.0 && rounded != 0.0 {
        out.push('-');
    }
    let mut seen = 0;
    let mut fraction = decimal.chars();
    let mut rest = decimal;
    for (i, token) in tokens.iter().enumerate() {
        match token {
            Digit(_) if power.is_some_and(|p| i > p) => {
                let first = power.map_or(0, |p| p + 1);
                if tokens[first..i].iter().any(is_digit) {
                    continue;
                }
                let width = places(&tokens[first..]);
                out.push_str(&format!("{:0width$}", exponent.abs()));
            }
            Digit(kind) if i < whole_end => {
                // Les chiffres en trop sortent avec la première position.
                let from = match seen {
                    0 => 0,
                    _ => (integer.len() + seen).saturating_sub(whole),
                };
                let to = (integer.len() + seen + 1).saturating_sub(whole);
                let left = whole - seen;
                if from == to {
                    match kind {
                        '0' => group(&mut out, '0', left, grouped, locale),
                        '?' => out.push(' '),
                        _ => {}
                    }
                }
                for (k, c) in integer[from..to].iter().enumerate() {
                    group(&mut out, *c, left + (to - from - 1 - k), grouped, locale);
                }
                seen += 1;
            }
            Digit(kind) => {
                let c = fraction.next().unwrap_or('0');
                let empty = rest.chars().all(|c| c == '0');
                rest = rest.get(1..).unwrap_or("");
                match (empty, kind) {
                    (true, '#') => {}
                    (true, '?') => out.push(' '),
                    _ => out.push(c),
                }
            }
            Point if whole == 0 && point == Some(i) && !integer.is_empty() => {
                out.extend(&integer);
                out.push_str(&locale.decimal);
            }
            Point => out.push_str(&locale.decimal),
            Percent => out.push('%'),
            Power(plus) => {
                out.push('E');
                if exponent < 0 {
                    out.push('-');
                } else if *plus {
                    out.push('+');
                }
            }
            Text(t) => out.push_str(t),
            General => out.push_str(&general(value.abs(), locale)),
            Slash => out.push('/'),
            _ => {}
        }
    }
    out
}

/// Ajoute un chiffre suivi d'un séparateur s'il en reste un multiple de trois après lui.
fn group(out: &mut String, c: char, left: usize, grouped: bool, locale: &Locale) {
    out.push(c);
    if grouped && left > 1 && (left - 1) % 3 == 0 {
        out.push_str(&locale.group);
    }
}

fn fraction(value: f64, tokens: &[Token]) -> String {
    let slash = tokens.iter().position(|t| *t == Token::Slash).unwrap_or(0);
    let after = tokens[slash..]
        .iter()
        .filter(|t| matches!(t, Token::Digit(_)));
    let most = 10u64.pow(after.count().clamp(1, 3) as u32) - 1;
    let size = value.abs();
    let (mut whole, part) = (size.trunc() as u64, size.fract());
    let (mut top, mut bottom, mut gap) = (0u64, 1u64, part);
    for d in 1..=most {
        let n = (part * d as f64).round();
        let g = (part - n / d as f64).abs();
        if g + 1e-9 < gap {
            (top, bottom, gap) = (n as u64, d, g);
        }
    }
    if top == bottom {
        (whole, top) = (whole + 1, 0);
    }
    let sign = if value < 0.0 { "-" } else { "" };
    match (whole, top) {
        (w, 0) => format!("{sign}{w}"),
        (0, t) => format!("{sign}{t}/{bottom}"),
        (w, t) => format!("{sign}{w} {t}/{bottom}"),
    }
}

/// Année, mois, jour et jour de la semaine (0 : dimanche) d'un numéro de série.
fn civil(serial: i64, date1904: bool) -> (i64, usize, i64, usize) {
    // Excel compte un 29 février 1900 qui n'a pas existé.
    let days = match serial {
        s if date1904 => s + 1462,
        s if s < 60 => s + 1,
        s => s,
    } - 25_569;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month as usize, day, (days + 4).rem_euclid(7) as usize)
}

const MONTHS: [(&str, &str); 12] = [
    ("janvier", "January"),
    ("février", "February"),
    ("mars", "March"),
    ("avril", "April"),
    ("mai", "May"),
    ("juin", "June"),
    ("juillet", "July"),
    ("août", "August"),
    ("septembre", "September"),
    ("octobre", "October"),
    ("novembre", "November"),
    ("décembre", "December"),
];
const SHORT: [&str; 12] = [
    "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
    "déc.",
];
const DAYS: [(&str, &str); 7] = [
    ("dimanche", "Sunday"),
    ("lundi", "Monday"),
    ("mardi", "Tuesday"),
    ("mercredi", "Wednesday"),
    ("jeudi", "Thursday"),
    ("vendredi", "Friday"),
    ("samedi", "Saturday"),
];

fn date(value: f64, tokens: &[Token], date1904: bool, locale: &Locale) -> String {
    if !(0.0..2_958_466.0).contains(&value) {
        return "########".into();
    }
    // Fraction de seconde demandée après « s. ».
    let decimals = tokens
        .windows(2)
        .position(|w| {
            matches!(
                w,
                [Token::Date('s', _) | Token::Elapsed('s', _), Token::Point]
            )
        })
        .map_or(0, |p| {
            let digits = tokens[p + 2..].iter();
            digits.take_while(|t| matches!(t, Token::Digit(_))).count()
        });
    let unit = 10f64.powi(decimals.min(3) as i32);
    let ticks = (value * 86_400.0 * unit).round();
    let seconds = (ticks / unit).floor() as i64;
    let part = (ticks - seconds as f64 * unit) as i64;
    let (year, month, day, weekday) = civil(seconds.div_euclid(86_400), date1904);
    let clock = seconds.rem_euclid(86_400);
    let (hour, minute, second) = (clock / 3600, clock / 60 % 60, clock % 60);
    let half = tokens.iter().any(|t| matches!(t, Token::HalfDay(_)));
    let mut out = String::new();
    let mut previous = ' ';
    let mut i = 0;
    while i < tokens.len() {
        let two = |v: i64, n: usize| match n {
            1 => v.to_string(),
            _ => format!("{v:02}"),
        };
        let mut letter = None;
        match &tokens[i] {
            Token::Date('m', n) => {
                let next = tokens[i + 1..].iter().find_map(|t| match t {
                    Token::Date(c, _) => Some(*c),
                    _ => None,
                });
                if *n <= 2 && (previous == 'h' || next == Some('s')) {
                    out.push_str(&two(minute, *n));
                } else {
                    let name = tr(MONTHS[month - 1].0, MONTHS[month - 1].1);
                    match n {
                        1 | 2 => out.push_str(&two(month as i64, *n)),
                        3 => out.push_str(tr(SHORT[month - 1], &MONTHS[month - 1].1[..3])),
                        5 => out.extend(name.chars().next()),
                        _ => out.push_str(name),
                    }
                }
                letter = Some('m');
            }
            Token::Date(c, n) => {
                match c {
                    'y' if *n <= 2 => out.push_str(&format!("{:02}", year % 100)),
                    'y' => out.push_str(&year.to_string()),
                    'd' if *n <= 2 => out.push_str(&two(day, *n)),
                    'd' => {
                        let name = DAYS[weekday];
                        match n {
                            3 => {
                                out.push_str(&tr(name.0, name.1)[..3]);
                                out.push_str(tr(".", ""));
                            }
                            _ => out.push_str(tr(name.0, name.1)),
                        }
                    }
                    'h' if half => out.push_str(&two((hour + 11) % 12 + 1, *n)),
                    'h' => out.push_str(&two(hour, *n)),
                    _ => out.push_str(&two(second, *n)),
                }
                letter = Some(*c);
            }
            Token::Elapsed(c, n) => {
                let total = match c {
                    'h' => seconds / 3600,
                    'm' => seconds / 60,
                    _ => seconds,
                };
                out.push_str(&two(total, *n));
                letter = Some(*c);
            }
            Token::HalfDay(long) => out.push_str(match (hour < 12, long) {
                (true, true) => "AM",
                (true, false) => "A",
                (false, true) => "PM",
                (false, false) => "P",
            }),
            Token::Point if previous == 's' && decimals > 0 => {
                out.push_str(&locale.decimal);
                out.push_str(&format!("{part:0width$}", width = decimals.min(3)));
                i += decimals;
            }
            Token::Point => out.push('.'),
            Token::Slash => out.push('/'),
            Token::Comma => out.push(','),
            Token::Text(t) => out.push_str(t),
            _ => {}
        }
        previous = letter.unwrap_or(previous);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(value: f64, code: &str) -> String {
        let locale = Locale {
            group: " ".into(),
            ..Default::default()
        };
        format(value, code, false, &locale).text
    }

    #[test]
    fn numbers() {
        for (value, code, expected) in [
            (1234567.891, "#,##0.00", "1 234 567,89"),
            (0.5, "#,##0.00", "0,50"),
            (-1234.5, "#,##0.00 €;[Red]-#,##0.00 €", "-1 234,50 €"),
            (0.1234, "0.0%", "12,3%"),
            (5.0, "000", "005"),
            (12.0, "#", "12"),
            (0.0, "#,##0;-#,##0;-", "-"),
            (1.005, "0.00", "1,01"),
            (1.5, "0.###", "1,5"),
            (12345.0, "0.00E+00", "1,23E+04"),
            (0.00012, "0.0E+00", "1,2E-04"),
            (1234567.0, "#,##0,", "1 235"),
            (1.25, "# ?/?", "1 1/4"),
            (612345678.0, "00 00 00 00 00", "06 12 34 56 78"),
            (0.1 + 0.2, "General", "0,3"),
            (123456789012.0, "General", "1,23457E+11"),
            (42.0, "[$€-40C] #,##0", "€ 42"),
            (150.0, "[>100]\"haut\";\"bas\"", "haut"),
            (0.5, ".00", ",50"),
            (3.5, ".00", "3,50"),
        ] {
            assert_eq!(show(value, code), expected, "{code}");
        }
    }

    #[test]
    fn dates() {
        for (value, code, expected) in [
            (45_292.0, "dd/mm/yyyy", "01/01/2024"),
            (45_351.75, "d mmmm yyyy h:mm", "29 février 2024 18:00"),
            (45_292.0, "dddd", "lundi"),
            (1.0, "dd/mm/yyyy", "01/01/1900"),
            (61.0, "dd/mm/yyyy", "01/03/1900"),
            (1.5, "[h]:mm", "36:00"),
            (0.75, "h:mm AM/PM", "6:00 PM"),
            (0.5, "mm:ss.0", "00:00,0"),
            (45_292.0, "SHORT", "01/01/2024"),
        ] {
            assert_eq!(show(value, code), expected, "{code}");
        }
        assert_eq!(civil(0, true).0, 1904);
    }
}
