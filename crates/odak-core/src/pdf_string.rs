use chrono::{DateTime, Local};
use lopdf::{Object, StringFormat};
use odak_tr_locale::normalize_nfc;

/// ISO 32000-1 Ek D.2 PDFDocEncoding tablosu (0x00..=0xFF).
const PDF_DOC_ENCODING: [Option<char>; 256] = {
    let mut t: [Option<char>; 256] = [None; 256];
    let mut i = 0usize;
    while i < 256 {
        // 0x00..0x7F standart ASCII (0x7F tanımsız)
        // 0xA1..0xFF Latin-1 (0xAD soft hyphen dahil)
        if (i <= 0x7E) || (i >= 0xA1) {
            t[i] = char::from_u32(i as u32);
        }
        i += 1;
    }
    // 0x18..0x1F aksan ve vurgu işaretleri
    t[0x18] = Some('\u{02D8}'); // breve
    t[0x19] = Some('\u{02C7}'); // caron
    t[0x1A] = Some('\u{02C6}'); // circumflex
    t[0x1B] = Some('\u{02D9}'); // dotaccent
    t[0x1C] = Some('\u{02DD}'); // hungarumlaut
    t[0x1D] = Some('\u{02DB}'); // ogonek
    t[0x1E] = Some('\u{02DA}'); // ring
    t[0x1F] = Some('\u{02DC}'); // tilde

    // 0x80..0xA0 özel PDFDocEncoding glifleri
    t[0x80] = Some('\u{2022}'); // bullet
    t[0x81] = Some('\u{2020}'); // dagger
    t[0x82] = Some('\u{2021}'); // daggerdbl
    t[0x83] = Some('\u{2026}'); // ellipsis
    t[0x84] = Some('\u{2014}'); // emdash
    t[0x85] = Some('\u{2013}'); // endash
    t[0x86] = Some('\u{0192}'); // florin
    t[0x87] = Some('\u{2044}'); // fraction
    t[0x88] = Some('\u{2039}'); // guilsinglleft
    t[0x89] = Some('\u{203A}'); // guilsinglright
    t[0x8A] = Some('\u{2212}'); // minus
    t[0x8B] = Some('\u{2030}'); // perthousand
    t[0x8C] = Some('\u{201E}'); // quotedblbase
    t[0x8D] = Some('\u{201C}'); // quotedblleft
    t[0x8E] = Some('\u{201D}'); // quotedblright
    t[0x8F] = Some('\u{2018}'); // quoteleft
    t[0x90] = Some('\u{2019}'); // quoteright
    t[0x91] = Some('\u{201A}'); // quotesinglbase
    t[0x92] = Some('\u{2122}'); // trademark
    t[0x93] = Some('\u{FB01}'); // fi
    t[0x94] = Some('\u{FB02}'); // fl
    t[0x95] = Some('\u{0141}'); // Lslash
    t[0x96] = Some('\u{0152}'); // OE
    t[0x97] = Some('\u{0160}'); // Scaron
    t[0x98] = Some('\u{0178}'); // Ydieresis
    t[0x99] = Some('\u{017D}'); // Zcaron
    t[0x9A] = Some('\u{0131}'); // dotlessi (ı)
    t[0x9B] = Some('\u{0142}'); // lslash
    t[0x9C] = Some('\u{0153}'); // oe
    t[0x9D] = Some('\u{0161}'); // scaron
    t[0x9E] = Some('\u{017E}'); // zcaron
    t[0x9F] = None;
    t[0xA0] = Some('\u{20AC}'); // Euro
    t
};

/// Metni PDF metin dizgisi baytlarına kodlar (ASCII dışı için UTF-16BE + BOM `0xFE 0xFF`).
pub fn encode_pdf_text_string(text: &str) -> Vec<u8> {
    let nfc = normalize_nfc(text);
    if nfc.is_ascii() {
        return nfc.into_bytes();
    }
    let mut out = Vec::with_capacity(2 + nfc.len() * 2);
    out.push(0xFE);
    out.push(0xFF);
    for unit in nfc.encode_utf16() {
        out.extend_from_slice(&unit.to_be_bytes());
    }
    out
}

/// PDF metin dizgisini (UTF-16BE BOM, UTF-16LE BOM, UTF-8 BOM veya PDFDocEncoding) NFC UTF-8'e çözer.
pub fn decode_pdf_text_string(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let units = bytes[2..]
            .as_chunks::<2>().0.iter()
            .map(|c| u16::from_be_bytes([c[0], c[1]]));
        let s: String = char::decode_utf16(units)
            .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
        return normalize_nfc(&s);
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units = bytes[2..]
            .as_chunks::<2>().0.iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]));
        let s: String = char::decode_utf16(units)
            .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
        return normalize_nfc(&s);
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return normalize_nfc(&String::from_utf8_lossy(&bytes[3..]));
    }

    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if let Some(ch) = PDF_DOC_ENCODING[b as usize] {
            out.push(ch);
        }
    }
    normalize_nfc(&out)
}

/// PDF sözlükleri (/Info, /Title, /T, /Contents vb.) için UTF-16BE güvenli `lopdf::Object` üretir.
pub fn pdf_text_object(text: &str) -> Object {
    let nfc = normalize_nfc(text);
    if nfc.is_ascii() {
        Object::String(nfc.into_bytes(), StringFormat::Literal)
    } else {
        Object::String(encode_pdf_text_string(&nfc), StringFormat::Hexadecimal)
    }
}

/// Verilen `lopdf::Object` içinden Türkçe-güvenli UTF-8 metin okur.
pub fn object_to_text(obj: &Object) -> Option<String> {
    match obj {
        Object::String(bytes, _) => Some(decode_pdf_text_string(bytes)),
        Object::Name(bytes) => Some(normalize_nfc(&String::from_utf8_lossy(bytes))),
        _ => None,
    }
}

/// Yerel zamanı ISO 32000 PDF tarih formatında (`D:YYYYMMDDHHmmSS+HH'mm'`) biçimlendirir.
pub fn encode_pdf_date(dt: DateTime<Local>) -> String {
    let offset_secs = dt.offset().local_minus_utc();
    let sign = if offset_secs >= 0 { '+' } else { '-' };
    let abs = offset_secs.abs();
    let hours = abs / 3600;
    let mins = (abs % 3600) / 60;
    format!(
        "D:{}{}{:02}'{:02}'",
        dt.format("%Y%m%d%H%M%S"),
        sign,
        hours,
        mins
    )
}
