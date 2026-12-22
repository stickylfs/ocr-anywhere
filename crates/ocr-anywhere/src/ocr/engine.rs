use windows::core::Result as WinResult;
use windows::Graphics::Imaging::SoftwareBitmap;
use windows::Media::Ocr::OcrEngine;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecognizedText {
    pub text: String,
    pub language_tag: String,
}

/// Runs OCR on a SoftwareBitmap using the specified OcrEngine.
pub fn recognize_bitmap(engine: &OcrEngine, bitmap: &SoftwareBitmap) -> WinResult<RecognizedText> {
    let result = engine.RecognizeAsync(bitmap)?.get()?;
    let language_tag = engine
        .RecognizerLanguage()
        .and_then(|l| l.LanguageTag())
        .map_or_else(|_| "unknown".to_string(), |tag| tag.to_string());

    let lines = result.Lines()?;
    let lines = (0..lines.Size()?)
        .map(|i| Ok(lines.GetAt(i)?.Text()?.to_string()))
        .collect::<WinResult<Vec<_>>>()?;

    Ok(RecognizedText {
        text: format_ocr_lines(&lines),
        language_tag,
    })
}

/// Cleans the recognized lines and joins the non-empty ones with CRLF, the line
/// separator Windows clipboard consumers expect.
pub fn format_ocr_lines(raw_lines: &[String]) -> String {
    raw_lines
        .iter()
        .map(|line| normalize_ocr_timestamp(clean_line_artifacts(line)))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\r\n")
}

/// Strips icons misread as characters at the start of a line (file lists, dialogs).
fn clean_line_artifacts(line: &str) -> &str {
    const ICON_GLYPHS: [&str; 9] = [
        "G] ", "g] ", "[] ", "[+] ", "|] ", "l] ", "I] ", "O] ", "0] ",
    ];
    const EXTENSIONS: [&str; 7] = [".exe", ".dll", ".zip", ".png", ".jpg", ".pdf", ".txt"];

    let mut s = line.trim();
    if !s.contains('[') {
        if let Some(rest) = ICON_GLYPHS.iter().find_map(|glyph| s.strip_prefix(glyph)) {
            s = rest.trim_start();
        }
    }

    // '@' followed by a file name is an icon; otherwise it may be a user handle.
    match s.strip_prefix('@') {
        Some(rest) if rest.starts_with(' ') => rest.trim_start(),
        Some(rest) if EXTENSIONS.iter().any(|ext| rest.contains(ext)) => rest,
        _ => s,
    }
}

/// Repairs times that follow a date, a pattern the recognizer often garbles in
/// file listings: the colon is read as another symbol (`16'04`, `16•04`), dropped
/// (`1604`), split (`1 5:49`) or the time is glued to the date (`09/09/20261603`).
/// Tokens are only rewritten right after a date, so ordinary numbers are untouched.
pub fn normalize_ocr_timestamp(line: &str) -> String {
    let mut result = String::with_capacity(line.len() + 1);
    let mut push = |word: &str| {
        if !result.is_empty() {
            result.push(' ');
        }
        result.push_str(word);
    };

    let mut words = line.split_whitespace().peekable();
    while let Some(word) = words.next() {
        if let Some((date, time)) = split_concatenated_date_time(word) {
            push(date);
            push(clean_time_token(time).as_deref().unwrap_or(time));
            continue;
        }

        push(word);
        if !is_date_token(word) {
            continue;
        }
        let Some(&next) = words.peek() else {
            break;
        };
        if let Some(time) = clean_time_token(next) {
            push(&time);
            words.next();
        } else if let Some(time) = words
            .clone()
            .nth(1)
            .and_then(|after| clean_split_time_tokens(next, after))
        {
            push(&time);
            words.nth(1);
        }
    }
    result
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_date_token(token: &str) -> bool {
    let clean = token.trim_matches(|c: char| !c.is_ascii_digit() && c != '/' && c != '-');
    let separator = if clean.contains('/') { '/' } else { '-' };
    clean.split(separator).count() == 3 && clean.split(separator).all(is_digits)
}

fn split_concatenated_date_time(token: &str) -> Option<(&str, &str)> {
    let year_end = token.rfind('/')? + 5;
    if token.len() < 14 || token.len() < year_end + 3 {
        return None;
    }
    // `get`: misread symbols can put a multi-byte character at the boundary.
    let (date, time) = (token.get(..year_end)?, token.get(year_end..)?);
    (is_date_token(date) && time.contains(|c: char| c.is_ascii_digit())).then_some((date, time))
}

/// `HH:MM`, when both are valid.
fn format_time(hours: &str, minutes: &str) -> Option<String> {
    let (h, m) = (hours.parse::<u32>().ok()?, minutes.parse::<u32>().ok()?);
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}

fn clean_time_token(token: &str) -> Option<String> {
    let trimmed = token.trim_matches(|c: char| {
        !c.is_alphanumeric() && !matches!(c, '&' | '\'' | '•' | '<' | ':' | '.' | '-')
    });
    if !(3..=6).contains(&trimmed.chars().count()) {
        return None;
    }

    // The colon, or the symbols it is misread as: "16'04", "16•04", "16;04", ...
    // ('.' and '-' are excluded: decimals and ranges are far more common).
    [':', '\'', '•', '<', ';', '`', '’', '·', '&']
        .into_iter()
        .filter_map(|separator| trimmed.split_once(separator))
        .find_map(|(h, m)| format_time(h, m))
        .or_else(|| {
            (trimmed.len() == 4 && is_digits(trimmed))
                .then(|| format_time(&trimmed[..2], &trimmed[2..]))?
        })
}

fn clean_split_time_tokens(first: &str, second: &str) -> Option<String> {
    if first == "1" && second.len() >= 4 && second.contains(':') {
        // "1" "5:49" -> "15:49"
        clean_time_token(&format!("{first}{second}"))
    } else if first.len() == 2 && second.len() == 2 && is_digits(first) && is_digits(second) {
        // "15" "48" -> "15:48"
        format_time(first, second)
    } else {
        None
    }
}

#[rustfmt::skip]
const SPANISH_STOPWORDS: &[&str] = &[
    "de", "la", "que", "el", "en", "y", "a", "los", "se", "del", "las", "por", "un", "para",
    "con", "no", "una", "su", "al", "lo", "como", "más", "pero", "sus", "le", "ya", "o", "este",
    "sí", "porque", "esta", "entre", "cuando", "muy", "sin", "sobre", "también", "me", "hasta",
    "hay", "donde", "quien", "desde", "todo", "nos", "durante", "todos", "uno", "les", "ni",
    "contra", "otros", "ese", "eso", "ante", "ellos", "e", "esto", "mí", "antes", "algunos",
    "qué", "unos", "yo", "otro", "otras", "otra", "él", "tanto", "esa", "estos", "mucho",
    "quienes", "nada", "muchos", "cual", "sea", "poco", "ella", "mayor", "mucha", "fecha",
    "modificación", "nombre", "tipo", "tamaño", "aplicación", "archivo", "carpeta", "documento",
    "sistema", "configuración", "aceptar", "cancelar", "guardar", "cerrar", "abrir", "ayuda",
    "opciones", "información", "buscar", "kb", "mb", "gb",
];

#[rustfmt::skip]
const ENGLISH_STOPWORDS: &[&str] = &[
    "the", "be", "to", "of", "and", "a", "in", "that", "have", "i", "it", "for", "not", "on",
    "with", "he", "as", "you", "do", "at", "this", "but", "his", "by", "from", "they", "we",
    "say", "her", "she", "or", "an", "will", "my", "one", "all", "would", "there", "their",
    "what", "so", "up", "out", "if", "about", "who", "get", "which", "go", "me", "when", "make",
    "can", "like", "time", "no", "just", "him", "know", "take", "person", "into", "year", "your",
    "good", "some", "could", "them", "see", "other", "than", "then", "now", "look", "only",
    "come", "its", "over", "think", "also", "back", "after", "use", "two", "how", "our", "work",
    "first", "well", "way", "even", "new", "want", "because", "any", "these", "give", "day",
    "most", "us", "date", "modified", "name", "type", "size", "application", "file", "folder",
    "document", "system", "settings", "cancel", "save", "close", "open", "help", "kb", "mb", "gb",
];

/// Terms that mix letters and digits.
#[rustfmt::skip]
const ALPHANUMERIC_TERMS: &[&str] = &[
    "x86", "x64", "win32", "win64", "mp3", "mp4", "h264", "h265", "av1", "utf8", "utf16",
    "base64", "b64", "sha256", "sha1", "md5", "oauth2", "ipv4", "ipv6", "3d", "4k", "8k", "p2p",
    "l10n", "i18n", "k8s", "2d", "3g", "4g", "5g", "w3c", "f1", "f2", "f3", "f4", "f5", "f6",
    "f7", "f8", "f9", "f10", "f11", "f12",
];

/// Digits misread inside a word (e.g. "modificaci6n"). `word` is lowercase,
/// without surrounding symbols.
fn has_digit_intrusion(word: &str) -> bool {
    if !word.contains(|c: char| c.is_ascii_digit()) || ALPHANUMERIC_TERMS.contains(&word) {
        return false;
    }
    let mut previous_is_letter = false;
    let mut chars = word.chars().enumerate().peekable();
    while let Some((i, c)) = chars.next() {
        if c.is_ascii_digit()
            && previous_is_letter
            && (i >= 3 || chars.peek().is_some_and(|(_, next)| next.is_alphabetic()))
        {
            return true;
        }
        previous_is_letter = c.is_alphabetic();
    }
    false
}

fn has_corrupted_symbol(word: &str) -> bool {
    word.contains(['«', '»', '•', '¶', '§', '¤', '¥', '¢', '©', '®', '™'])
}

/// Rates how plausible a recognized text is, to pick the best language.
pub fn score_recognized_text(recognized: &RecognizedText) -> f64 {
    let text = recognized.text.trim();
    if text.is_empty() {
        return 0.0;
    }

    let char_count = text.chars().count() as f64;
    let lang = recognized.language_tag.to_lowercase();
    let is_spanish = lang.starts_with("es");
    let is_english = lang.starts_with("en");

    let mut score = 0.0f64;
    let mut word_count = 0u32;
    let mut good_words = 0u32;
    for word in text.split_whitespace() {
        word_count += 1;
        let lower = word.to_lowercase();
        let clean = lower.trim_matches(|c: char| !c.is_alphanumeric());

        let in_spanish = SPANISH_STOPWORDS.contains(&clean);
        let in_english = ENGLISH_STOPWORDS.contains(&clean);
        if (is_spanish && in_spanish) || (is_english && in_english) {
            score += 10.0;
        } else if in_spanish || in_english {
            score += 4.0;
        }

        let accents = lower
            .chars()
            .filter(|c| matches!(c, 'á' | 'é' | 'í' | 'ó' | 'ú' | 'ñ' | 'ü'))
            .count();
        score += accents as f64 * 15.0;

        let digit_intrusion = has_digit_intrusion(clean);
        if digit_intrusion {
            score -= 25.0;
        }
        // e.g. "F«ha"
        let corrupted_symbol = has_corrupted_symbol(word);
        if corrupted_symbol {
            score -= 30.0;
        }
        // e.g. "Aplicaciön", "Tamaöo"
        if is_spanish && lower.contains(['ö', 'ä']) {
            score -= 20.0;
        }

        if !digit_intrusion && !corrupted_symbol && (2..=25).contains(&word.chars().count()) {
            good_words += 1;
        }
    }

    // Capped, so that long hallucinations do not win.
    score += char_count.min(400.0) * 0.4 + f64::from(word_count.min(80)) * 1.5;

    let valid_chars = text
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_ascii_punctuation() || c.is_whitespace())
        .count() as f64;
    score += valid_chars / char_count * 20.0;
    score += f64::from(good_words) / f64::from(word_count) * 25.0;

    score.max(0.0)
}
