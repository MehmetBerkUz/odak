use regex::Regex;
use regex_syntax::hir::{
    Capture, Class, ClassUnicode, ClassUnicodeRange, Hir, HirKind, Literal, Repetition,
};
use regex_syntax::ParserBuilder;
use serde::{Deserialize, Serialize};

use crate::case::{normalize_nfc, turkish_case_equivalents};
use crate::error::LocaleError;

/// Belge ve klasör içi arama seçenekleri.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub use_regex: bool,
    pub turkish_locale: bool,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            case_sensitive: false,
            whole_word: false,
            use_regex: false,
            turkish_locale: true,
        }
    }
}

/// Metin içinde bulunan bir arama eşleşmesinin konum ve içerik bilgisi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextMatch {
    pub byte_start: usize,
    pub byte_end: usize,
    pub char_start: usize,
    pub char_end: usize,
    pub matched_text: String,
}

#[inline]
pub fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn expand_char_to_hir(ch: char) -> Hir {
    let variants = turkish_case_equivalents(ch);
    if variants.len() <= 1 {
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        return Hir::literal(s.as_bytes());
    }
    let ranges: Vec<ClassUnicodeRange> = variants
        .into_iter()
        .map(|c| ClassUnicodeRange::new(c, c))
        .collect();
    Hir::class(Class::Unicode(ClassUnicode::new(ranges)))
}

fn expand_small_unicode_class(cu: &ClassUnicode) -> ClassUnicode {
    let mut expanded_ranges = Vec::new();
    for range in cu.ranges() {
        for ch in range.start()..=range.end() {
            for eq in turkish_case_equivalents(ch) {
                expanded_ranges.push(ClassUnicodeRange::new(eq, eq));
            }
        }
    }
    ClassUnicode::new(expanded_ranges)
}

fn rewrite_hir_turkish_ci(hir: Hir) -> Hir {
    match hir.into_kind() {
        HirKind::Empty => Hir::empty(),
        HirKind::Look(look) => Hir::look(look),
        HirKind::Literal(Literal(bytes)) => {
            let text = String::from_utf8_lossy(&bytes);
            let parts: Vec<Hir> = text.chars().map(expand_char_to_hir).collect();
            if parts.is_empty() {
                Hir::empty()
            } else if parts.len() == 1 {
                parts.into_iter().next().unwrap()
            } else {
                Hir::concat(parts)
            }
        }
        HirKind::Class(Class::Unicode(cu)) => {
            let total_len: usize = cu
                .ranges()
                .iter()
                .map(|r| r.len())
                .fold(0usize, usize::saturating_add);
            if total_len <= 1024 {
                Hir::class(Class::Unicode(expand_small_unicode_class(&cu)))
            } else {
                let mut negated = cu.clone();
                negated.negate();
                let neg_len: usize = negated
                    .ranges()
                    .iter()
                    .map(|r| r.len())
                    .fold(0usize, usize::saturating_add);
                if neg_len <= 1024 {
                    let mut expanded = expand_small_unicode_class(&negated);
                    expanded.negate();
                    Hir::class(Class::Unicode(expanded))
                } else {
                    // \w, \p{L}, . gibi geniş Unicode sınıfları zaten Türkçe büyük/küçük harfleri içerir.
                    Hir::class(Class::Unicode(cu))
                }
            }
        }
        HirKind::Class(Class::Bytes(cb)) => {
            if let Some(cu) = cb.to_unicode_class() {
                rewrite_hir_turkish_ci(Hir::class(Class::Unicode(cu)))
            } else {
                Hir::class(Class::Bytes(cb))
            }
        }
        HirKind::Repetition(Repetition {
            min,
            max,
            greedy,
            sub,
        }) => Hir::repetition(Repetition {
            min,
            max,
            greedy,
            sub: Box::new(rewrite_hir_turkish_ci(*sub)),
        }),
        HirKind::Capture(Capture { index, name, sub }) => Hir::capture(Capture {
            index,
            name,
            sub: Box::new(rewrite_hir_turkish_ci(*sub)),
        }),
        HirKind::Concat(subs) => {
            Hir::concat(subs.into_iter().map(rewrite_hir_turkish_ci).collect())
        }
        HirKind::Alternation(subs) => {
            Hir::alternation(subs.into_iter().map(rewrite_hir_turkish_ci).collect())
        }
    }
}

/// Türkçe yerel kurallarına (`i/İ`, `ı/I`) tam uyumlu arama düzenli ifadesini derler.
pub fn compile_search_regex(pattern: &str, opts: &SearchOptions) -> Result<Regex, LocaleError> {
    let nfc_pattern = normalize_nfc(pattern);
    if nfc_pattern.is_empty() {
        return Err(LocaleError::InvalidRegex("Arama deseni boş olamaz".into()));
    }

    let raw = if opts.use_regex {
        nfc_pattern.clone()
    } else {
        regex::escape(&nfc_pattern)
    };

    let transformed = if !opts.case_sensitive && opts.turkish_locale {
        let hir = ParserBuilder::new()
            .case_insensitive(false)
            .unicode(true)
            .build()
            .parse(&raw)
            .map_err(|e| LocaleError::InvalidRegex(e.to_string()))?;
        let rewritten = rewrite_hir_turkish_ci(hir);
        let mut printed = String::new();
        regex_syntax::hir::print::Printer::new()
            .print(&rewritten, &mut printed)
            .map_err(|e| LocaleError::InvalidRegex(e.to_string()))?;
        printed
    } else if !opts.case_sensitive {
        format!("(?i:{raw})")
    } else {
        raw
    };

    let final_pattern = if opts.whole_word && !opts.use_regex {
        let first_is_word = nfc_pattern.chars().next().is_some_and(is_word_char);
        let last_is_word = nfc_pattern.chars().last().is_some_and(is_word_char);
        let prefix = if first_is_word { r"\b" } else { "" };
        let suffix = if last_is_word { r"\b" } else { "" };
        format!("{prefix}(?:{transformed}){suffix}")
    } else if opts.whole_word {
        format!(r"\b(?:{transformed})\b")
    } else {
        transformed
    };

    Regex::new(&final_pattern).map_err(|e| LocaleError::InvalidRegex(e.to_string()))
}

/// NFC normalleştirilmiş metin üzerinde tüm eşleşmeleri byte ve karakter indeksleriyle döndürür.
pub fn find_all_matches(
    haystack: &str,
    pattern: &str,
    opts: &SearchOptions,
) -> Result<Vec<TextMatch>, LocaleError> {
    let nfc_haystack = normalize_nfc(haystack);
    let regex = compile_search_regex(pattern, opts)?;

    // Byte offset -> karakter indeksi eşlemesi oluştur (Unicode güvenli O(N))
    let mut byte_to_char = vec![0usize; nfc_haystack.len() + 1];
    let mut char_idx = 0usize;
    for (byte_idx, ch) in nfc_haystack.char_indices() {
        byte_to_char[byte_idx] = char_idx;
        let len = ch.len_utf8();
        for offset in 1..len {
            byte_to_char[byte_idx + offset] = char_idx;
        }
        char_idx += 1;
    }
    byte_to_char[nfc_haystack.len()] = char_idx;

    let mut matches = Vec::new();
    for m in regex.find_iter(&nfc_haystack) {
        if m.start() == m.end() {
            continue;
        }
        if opts.whole_word {
            let prev_char = nfc_haystack[..m.start()].chars().next_back();
            let next_char = nfc_haystack[m.end()..].chars().next();
            let m_first = m.as_str().chars().next();
            let m_last = m.as_str().chars().next_back();
            if m_first.is_some_and(is_word_char) && prev_char.is_some_and(is_word_char) {
                continue;
            }
            if m_last.is_some_and(is_word_char) && next_char.is_some_and(is_word_char) {
                continue;
            }
        }
        matches.push(TextMatch {
            byte_start: m.start(),
            byte_end: m.end(),
            char_start: byte_to_char[m.start()],
            char_end: byte_to_char[m.end()],
            matched_text: m.as_str().to_string(),
        });
    }

    Ok(matches)
}
