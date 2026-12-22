use std::cmp::Ordering;

use icu_casemap::CaseMapper;
use icu_locale_core::locale;
use unicode_normalization::UnicodeNormalization;

/// Metni Unicode NFC biçimine normalleştirir (ör. ayrışık `i + U+0307` birleşik noktayı `i` yapar).
pub fn normalize_nfc(input: &str) -> String {
    let nfc: String = input.nfc().collect();
    if nfc.contains("i\u{0307}") {
        nfc.replace("i\u{0307}", "i")
    } else {
        nfc
    }
}

/// Metni Türkçe yerel kurallarına (`tr-TR`) uygun şekilde küçük harfe çevirir (`I -> ı`, `İ -> i`).
pub fn to_lowercase_tr(input: &str) -> String {
    let nfc = normalize_nfc(input);
    let cm = CaseMapper::new();
    cm.lowercase_to_string(&nfc, &locale!("tr").id).into_owned()
}

/// Metni Türkçe yerel kurallarına (`tr-TR`) uygun şekilde büyük harfe çevirir (`i -> İ`, `ı -> I`).
pub fn to_uppercase_tr(input: &str) -> String {
    let nfc = normalize_nfc(input);
    let cm = CaseMapper::new();
    cm.uppercase_to_string(&nfc, &locale!("tr").id).into_owned()
}

/// Metindeki her sözcüğün ilk harfini Türkçe kurallarına uygun olarak büyük harfe dönüştürür.
pub fn to_titlecase_tr(input: &str) -> String {
    let nfc = normalize_nfc(input);
    let cm = CaseMapper::new();
    let tr_id = &locale!("tr").id;

    let mut out = String::with_capacity(nfc.len());
    let mut word_start: Option<usize> = None;

    for (idx, ch) in nfc.char_indices() {
        if ch.is_alphanumeric() {
            if word_start.is_none() {
                word_start = Some(idx);
            }
        } else {
            if let Some(start) = word_start.take() {
                let seg = &nfc[start..idx];
                out.push_str(&cm.titlecase_segment_with_only_case_data_to_string(
                    seg,
                    tr_id,
                    Default::default(),
                ));
            }
            out.push(ch);
        }
    }

    if let Some(start) = word_start {
        let seg = &nfc[start..];
        out.push_str(&cm.titlecase_segment_with_only_case_data_to_string(
            seg,
            tr_id,
            Default::default(),
        ));
    }

    out
}

/// Arama ve dizinleme için NFC + Türkçe küçük harf katlaması uygular (`i/İ -> i`, `ı/I -> ı`).
pub fn fold_for_search_tr(input: &str) -> String {
    to_lowercase_tr(input)
}

/// İki metni Türkçe büyük/küçük harf kurallarına göre eşitlik açısından karşılaştırır.
pub fn equals_ignore_case_tr(a: &str, b: &str) -> bool {
    fold_for_search_tr(a) == fold_for_search_tr(b)
}

/// Verilen karakterin Türkçe büyük/küçük eşdeğer karakter kümesini döndürür.
pub fn turkish_case_equivalents(ch: char) -> Vec<char> {
    match ch {
        'i' | 'İ' => vec!['i', 'İ'],
        'ı' | 'I' => vec!['ı', 'I'],
        'ç' | 'Ç' => vec!['ç', 'Ç'],
        'ğ' | 'Ğ' => vec!['ğ', 'Ğ'],
        'ö' | 'Ö' => vec!['ö', 'Ö'],
        'ş' | 'Ş' => vec!['ş', 'Ş'],
        'ü' | 'Ü' => vec!['ü', 'Ü'],
        c if c.is_ascii_alphabetic() => {
            vec![c.to_ascii_lowercase(), c.to_ascii_uppercase()]
        }
        c => {
            let mut single = [0u8; 4];
            let s = c.encode_utf8(&mut single);
            let mut result = vec![c];
            let lower = to_lowercase_tr(s);
            let upper = to_uppercase_tr(s);
            if lower.chars().count() == 1 {
                if let Some(lc) = lower.chars().next() {
                    if !result.contains(&lc) {
                        result.push(lc);
                    }
                }
            }
            if upper.chars().count() == 1 {
                if let Some(uc) = upper.chars().next() {
                    if !result.contains(&uc) {
                        result.push(uc);
                    }
                }
            }
            result
        }
    }
}

/// Türkçe alfabe sırasına göre birincil sıralama anahtarı üretir:
/// `a b c ç d e f g ğ h ı i j k l m n o ö p q r s ş t u ü v w x y z`.
fn turkish_char_rank(ch: char) -> (u8, u32) {
    if ch.is_ascii_digit() {
        return (1, ch as u32);
    }
    let idx = match ch {
        'a' => Some(0),
        'b' => Some(1),
        'c' => Some(2),
        'ç' => Some(3),
        'd' => Some(4),
        'e' => Some(5),
        'f' => Some(6),
        'g' => Some(7),
        'ğ' => Some(8),
        'h' => Some(9),
        'ı' => Some(10),
        'i' => Some(11),
        'j' => Some(12),
        'k' => Some(13),
        'l' => Some(14),
        'm' => Some(15),
        'n' => Some(16),
        'o' => Some(17),
        'ö' => Some(18),
        'p' => Some(19),
        'q' => Some(20),
        'r' => Some(21),
        's' => Some(22),
        'ş' => Some(23),
        't' => Some(24),
        'u' => Some(25),
        'ü' => Some(26),
        'v' => Some(27),
        'w' => Some(28),
        'x' => Some(29),
        'y' => Some(30),
        'z' => Some(31),
        _ => None,
    };
    if let Some(letter_rank) = idx {
        (2, letter_rank)
    } else if ch.is_alphabetic() {
        (3, ch as u32)
    } else {
        (0, ch as u32)
    }
}

/// İki metni Türkçe alfabetik sıralama düzenine göre karşılaştırır.
pub fn cmp_tr(a: &str, b: &str) -> Ordering {
    let a_nfc = normalize_nfc(a);
    let b_nfc = normalize_nfc(b);
    let a_fold = to_lowercase_tr(&a_nfc);
    let b_fold = to_lowercase_tr(&b_nfc);

    for (ca, cb) in a_fold.chars().zip(b_fold.chars()) {
        let ord = turkish_char_rank(ca).cmp(&turkish_char_rank(cb));
        if ord != Ordering::Equal {
            return ord;
        }
    }

    let len_ord = a_fold.chars().count().cmp(&b_fold.chars().count());
    if len_ord != Ordering::Equal {
        return len_ord;
    }

    // Küçük/büyük harf duyarsız eşitlikte deterministik ikincil ayrım
    for (ca, cb) in a_nfc.chars().zip(b_nfc.chars()) {
        if ca != cb {
            // Küçük harfi büyük harften önce sırala
            let a_upper = ca.is_uppercase();
            let b_upper = cb.is_uppercase();
            if a_upper != b_upper {
                return a_upper.cmp(&b_upper);
            }
            return ca.cmp(&cb);
        }
    }
    a_nfc.cmp(&b_nfc)
}
