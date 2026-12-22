use std::collections::{HashMap, HashSet};

use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId};
use odak_tr_locale::{find_all_matches, normalize_nfc, SearchOptions};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::error::RenderError;

/// Sayfadan çıkarılan tek bir metin parçasının içerik, konum ve yazıtipi bilgisi.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextSpan {
    pub text: String,
    /// PDF nokta koordinatları (sol-alt kökenli): `[x0, y0, x1, y1]`.
    pub bbox: [f32; 4],
    pub font_name: String,
    pub font_size: f32,
    pub is_bold: bool,
    pub is_italic: bool,
}

#[derive(Debug, Clone)]
struct SpanCharRange {
    span_index: usize,
    char_start: usize,
    char_end: usize,
}

/// Tek bir sayfanın çıkarılmış tam metni ve görsel parçaları.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageTextContent {
    pub page_number: u32,
    pub full_text: String,
    pub spans: Vec<TextSpan>,
    #[serde(skip)]
    pub image_bboxes: Vec<[f32; 4]>,
    #[serde(skip)]
    char_ranges: Vec<SpanCharRange>,
}

/// Yeniden Akış (Reflow) Modu blok türü.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReflowBlockKind {
    Heading1,
    Heading2,
    Paragraph,
    ListItem,
    ImagePlaceholder,
}

/// Yeniden Akış (Reflow) Modu için yapılandırılmış metin/görsel bloğu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReflowBlock {
    pub kind: ReflowBlockKind,
    pub page_number: u32,
    pub text: String,
    pub font_size: f32,
    pub is_bold: bool,
    pub is_italic: bool,
}

/// Tekil belge içi arama sonucu ve sayfa üstü vurgulama kutuları.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentSearchHit {
    pub page_number: u32,
    pub match_index: usize,
    pub matched_text: String,
    pub snippet: String,
    pub rects: Vec<[f32; 4]>,
}

#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
enum FontEncodingMode {
    SingleByte {
        table: [Option<char>; 256],
    },
    TwoByteIdentity,
}

#[derive(Debug, Clone)]
pub struct FontDecoder {
    pub name: String,
    pub is_bold: bool,
    pub is_italic: bool,
    to_unicode: HashMap<Vec<u8>, String>,
    code_lengths: Vec<usize>,
    encoding: FontEncodingMode,
    widths: HashMap<u32, f32>,
    default_width: f32,
}

impl FontDecoder {
    pub fn decode_bytes(&self, bytes: &[u8]) -> Vec<(String, f32)> {
        let mut out = Vec::new();
        let mut i = 0usize;

        while i < bytes.len() {
            let mut matched = None;
            if !self.to_unicode.is_empty() {
                for &len in &self.code_lengths {
                    if i + len <= bytes.len() {
                        let slice = &bytes[i..i + len];
                        if let Some(s) = self.to_unicode.get(slice) {
                            let code = bytes_to_u32(slice);
                            let w = self.widths.get(&code).copied().unwrap_or(self.default_width);
                            matched = Some((len, s.clone(), w));
                            break;
                        }
                    }
                }
            }

            if let Some((len, s, w)) = matched {
                out.push((s, w));
                i += len;
                continue;
            }

            match &self.encoding {
                FontEncodingMode::TwoByteIdentity => {
                    if i + 2 <= bytes.len() {
                        let u = u16::from_be_bytes([bytes[i], bytes[i + 1]]);
                        let ch = char::from_u32(u as u32).unwrap_or(' ');
                        let w = self
                            .widths
                            .get(&(u as u32))
                            .copied()
                            .unwrap_or(self.default_width);
                        out.push((ch.to_string(), w));
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                FontEncodingMode::SingleByte { table } => {
                    let b = bytes[i];
                    let ch = table[b as usize].unwrap_or_else(|| {
                        if (0x20..=0x7E).contains(&b) {
                            b as char
                        } else {
                            '\u{FFFD}'
                        }
                    });
                    let w = self
                        .widths
                        .get(&(b as u32))
                        .copied()
                        .unwrap_or(if ch == ' ' { 278.0 } else { self.default_width });
                    out.push((ch.to_string(), w));
                    i += 1;
                }
            }
        }
        out
    }
}

fn bytes_to_u32(bytes: &[u8]) -> u32 {
    let mut val = 0u32;
    for &b in bytes {
        val = (val << 8) | (b as u32);
    }
    val
}

pub fn load_font_decoder(doc: &Document, font_obj: &Object) -> FontDecoder {
    let Some(dict) = deref_dict(doc, font_obj) else {
        return FontDecoder {
            name: "Unknown".into(),
            is_bold: false,
            is_italic: false,
            to_unicode: HashMap::new(),
            code_lengths: vec![1],
            encoding: FontEncodingMode::SingleByte {
                table: win_ansi_table(),
            },
            widths: HashMap::new(),
            default_width: 500.0,
        };
    };

    let base_font = dict
        .get(b"BaseFont")
        .ok()
        .and_then(|o| deref_obj(doc, o).as_name().ok())
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .unwrap_or_else(|| "Helvetica".to_string());

    let lower_font = base_font.to_ascii_lowercase();
    let is_bold = lower_font.contains("bold")
        || lower_font.contains("black")
        || lower_font.contains("heavy")
        || lower_font.contains("semibold");
    let is_italic = lower_font.contains("italic") || lower_font.contains("oblique");

    let subtype = dict
        .get(b"Subtype")
        .ok()
        .and_then(|o| deref_obj(doc, o).as_name().ok())
        .unwrap_or(b"Type1");

    let mut to_unicode = HashMap::new();
    let mut code_lengths_set = HashSet::new();
    if let Ok(tu_obj) = dict.get(b"ToUnicode") {
        if let Some(stream_bytes) = deref_stream_bytes(doc, tu_obj) {
            parse_tounicode_cmap(&stream_bytes, &mut to_unicode, &mut code_lengths_set);
        }
    }
    let mut code_lengths: Vec<usize> = code_lengths_set.into_iter().collect();
    code_lengths.sort_by(|a, b| b.cmp(a));
    if code_lengths.is_empty() {
        code_lengths.push(if subtype == b"Type0" { 2 } else { 1 });
    }

    let mut widths = HashMap::new();
    let mut default_width = 500.0f32;

    if subtype == b"Type0" {
        default_width = 600.0;
        if let Ok(desc_obj) = dict.get(b"DescendantFonts") {
            if let Some(desc_arr) = deref_array(doc, desc_obj) {
                if let Some(cid_font) = desc_arr.first().and_then(|o| deref_dict(doc, o)) {
                    if let Ok(dw) = cid_font.get(b"DW") {
                        if let Some(v) = obj_as_f32(deref_obj(doc, dw)) {
                            default_width = v;
                        }
                    }
                    if let Ok(w_obj) = cid_font.get(b"W") {
                        if let Some(w_arr) = deref_array(doc, w_obj) {
                            parse_cid_widths(doc, w_arr, &mut widths);
                        }
                    }
                }
            }
        }
        return FontDecoder {
            name: base_font,
            is_bold,
            is_italic,
            to_unicode,
            code_lengths,
            encoding: FontEncodingMode::TwoByteIdentity,
            widths,
            default_width,
        };
    }

    if let Ok(desc_obj) = dict.get(b"FontDescriptor") {
        if let Some(desc) = deref_dict(doc, desc_obj) {
            if let Ok(mw) = desc.get(b"MissingWidth") {
                if let Some(v) = obj_as_f32(deref_obj(doc, mw)) {
                    default_width = v;
                }
            }
        }
    }

    let first_char = dict
        .get(b"FirstChar")
        .ok()
        .and_then(|o| deref_obj(doc, o).as_i64().ok())
        .unwrap_or(0) as u32;
    if let Ok(w_obj) = dict.get(b"Widths") {
        if let Some(w_arr) = deref_array(doc, w_obj) {
            for (idx, item) in w_arr.iter().enumerate() {
                if let Some(w) = obj_as_f32(deref_obj(doc, item)) {
                    widths.insert(first_char + idx as u32, w);
                }
            }
        }
    }

    let mut table = win_ansi_table();
    if let Ok(enc_obj) = dict.get(b"Encoding") {
        match deref_obj(doc, enc_obj) {
            Object::Name(name) => {
                table = base_encoding_by_name(name);
            }
            Object::Dictionary(enc_dict) => {
                if let Ok(base_obj) = enc_dict.get(b"BaseEncoding") {
                    if let Ok(name) = deref_obj(doc, base_obj).as_name() {
                        table = base_encoding_by_name(name);
                    }
                }
                if let Ok(diff_obj) = enc_dict.get(b"Differences") {
                    if let Some(diff_arr) = deref_array(doc, diff_obj) {
                        apply_encoding_differences(doc, diff_arr, &mut table);
                    }
                }
            }
            _ => {}
        }
    }

    FontDecoder {
        name: base_font,
        is_bold,
        is_italic,
        to_unicode,
        code_lengths,
        encoding: FontEncodingMode::SingleByte { table },
        widths,
        default_width,
    }
}

fn parse_cid_widths(doc: &Document, arr: &[Object], widths: &mut HashMap<u32, f32>) {
    let mut i = 0usize;
    while i < arr.len() {
        let Ok(c_start) = deref_obj(doc, &arr[i]).as_i64() else {
            i += 1;
            continue;
        };
        if i + 1 >= arr.len() {
            break;
        }
        match deref_obj(doc, &arr[i + 1]) {
            Object::Array(sub) => {
                for (offset, item) in sub.iter().enumerate() {
                    if let Some(w) = obj_as_f32(deref_obj(doc, item)) {
                        widths.insert(c_start as u32 + offset as u32, w);
                    }
                }
                i += 2;
            }
            _ => {
                if i + 2 < arr.len() {
                    if let (Ok(c_end), Some(w)) = (
                        deref_obj(doc, &arr[i + 1]).as_i64(),
                        obj_as_f32(deref_obj(doc, &arr[i + 2])),
                    ) {
                        for code in c_start..=c_end {
                            widths.insert(code as u32, w);
                        }
                    }
                    i += 3;
                } else {
                    break;
                }
            }
        }
    }
}

fn parse_tounicode_cmap(
    data: &[u8],
    out: &mut HashMap<Vec<u8>, String>,
    lengths: &mut HashSet<usize>,
) {
    let text = String::from_utf8_lossy(data);
    let tokens = tokenize_cmap(&text);
    let mut i = 0usize;
    while i < tokens.len() {
        if tokens[i] == "beginbfchar" {
            i += 1;
            while i < tokens.len() && tokens[i] != "endbfchar" {
                if i + 1 < tokens.len()
                    && tokens[i].starts_with('<')
                    && tokens[i + 1].starts_with('<')
                {
                    if let (Some(src), Some(dst)) =
                        (parse_hex_bytes(&tokens[i]), parse_hex_utf16(&tokens[i + 1]))
                    {
                        lengths.insert(src.len());
                        out.insert(src, dst);
                    }
                    i += 2;
                } else {
                    i += 1;
                }
            }
        } else if tokens[i] == "beginbfrange" {
            i += 1;
            while i < tokens.len() && tokens[i] != "endbfrange" {
                if i + 2 < tokens.len()
                    && tokens[i].starts_with('<')
                    && tokens[i + 1].starts_with('<')
                {
                    let Some(lo) = parse_hex_bytes(&tokens[i]) else {
                        i += 1;
                        continue;
                    };
                    let Some(hi) = parse_hex_bytes(&tokens[i + 1]) else {
                        i += 1;
                        continue;
                    };
                    let len = lo.len();
                    lengths.insert(len);
                    let lo_val = bytes_to_u32(&lo);
                    let hi_val = bytes_to_u32(&hi);

                    if tokens[i + 2].starts_with('<') {
                        if let Some(mut dst_bytes) = parse_hex_bytes(&tokens[i + 2]) {
                            for code in lo_val..=hi_val {
                                let src = u32_to_bytes_len(code, len);
                                let dst_str = utf16be_bytes_to_string(&dst_bytes);
                                out.insert(src, dst_str);
                                increment_last_utf16(&mut dst_bytes);
                            }
                        }
                        i += 3;
                    } else if tokens[i + 2] == "[" {
                        i += 3;
                        let mut code = lo_val;
                        while i < tokens.len() && tokens[i] != "]" {
                            if code <= hi_val && tokens[i].starts_with('<') {
                                if let Some(dst_str) = parse_hex_utf16(&tokens[i]) {
                                    out.insert(u32_to_bytes_len(code, len), dst_str);
                                }
                            }
                            code += 1;
                            i += 1;
                        }
                        if i < tokens.len() && tokens[i] == "]" {
                            i += 1;
                        }
                    } else {
                        i += 1;
                    }
                } else {
                    i += 1;
                }
            }
        } else {
            i += 1;
        }
    }
}

fn tokenize_cmap(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
        } else if ch == '<' {
            let mut s = String::new();
            s.push(chars.next().unwrap());
            for c in chars.by_ref() {
                s.push(c);
                if c == '>' {
                    break;
                }
            }
            tokens.push(s);
        } else if ch == '[' || ch == ']' {
            tokens.push(ch.to_string());
            chars.next();
        } else if ch == '%' {
            for c in chars.by_ref() {
                if c == '\n' || c == '\r' {
                    break;
                }
            }
        } else {
            let mut s = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() || c == '<' || c == '[' || c == ']' || c == '%' {
                    break;
                }
                s.push(chars.next().unwrap());
            }
            tokens.push(s);
        }
    }
    tokens
}

fn parse_hex_bytes(token: &str) -> Option<Vec<u8>> {
    let inner: String = token
        .trim_start_matches('<')
        .trim_end_matches('>')
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if inner.is_empty() {
        return None;
    }
    let padded = if inner.len() % 2 == 1 {
        format!("{inner}0")
    } else {
        inner
    };
    if !padded.is_ascii() {
        return None;
    }
    let mut bytes = Vec::with_capacity(padded.len() / 2);
    for idx in (0..padded.len()).step_by(2) {
        let byte = u8::from_str_radix(&padded[idx..idx + 2], 16).ok()?;
        bytes.push(byte);
    }
    Some(bytes)
}

fn parse_hex_utf16(token: &str) -> Option<String> {
    let bytes = parse_hex_bytes(token)?;
    Some(utf16be_bytes_to_string(&bytes))
}

fn utf16be_bytes_to_string(bytes: &[u8]) -> String {
    if bytes.len() == 1 {
        return (bytes[0] as char).to_string();
    }
    let units = bytes
        .as_chunks::<2>().0.iter()
        .map(|c| u16::from_be_bytes([c[0], c[1]]));
    char::decode_utf16(units)
        .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

fn increment_last_utf16(bytes: &mut [u8]) {
    if bytes.len() >= 2 {
        let n = bytes.len();
        let last = u16::from_be_bytes([bytes[n - 2], bytes[n - 1]]).wrapping_add(1);
        let be = last.to_be_bytes();
        bytes[n - 2] = be[0];
        bytes[n - 1] = be[1];
    } else if let Some(b) = bytes.last_mut() {
        *b = b.wrapping_add(1);
    }
}

fn u32_to_bytes_len(val: u32, len: usize) -> Vec<u8> {
    let be = val.to_be_bytes();
    be[4usize.saturating_sub(len)..].to_vec()
}

fn apply_encoding_differences(
    doc: &Document,
    diff_arr: &[Object],
    table: &mut [Option<char>; 256],
) {
    let mut current_code: usize = 0;
    for obj in diff_arr {
        match deref_obj(doc, obj) {
            Object::Integer(code) => {
                if *code >= 0 {
                    current_code = *code as usize;
                }
            }
            Object::Name(name)
                if current_code < 256 => {
                    let glyph = String::from_utf8_lossy(name);
                    if let Some(ch) = glyph_name_to_char(&glyph) {
                        table[current_code] = Some(ch);
                    }
                    current_code += 1;
                }
            _ => {}
        }
    }
}

fn base_encoding_by_name(name: &[u8]) -> [Option<char>; 256] {
    match name {
        b"MacRomanEncoding" => mac_roman_table(),
        _ => win_ansi_table(),
    }
}

fn win_ansi_table() -> [Option<char>; 256] {
    let mut t = [None; 256];
    for c in 0x20u8..=0x7E {
        t[c as usize] = Some(c as char);
    }
    for c in 0xA0u8..=0xFF {
        t[c as usize] = Some(c as char);
    }
    // Windows-1252 / WinAnsiEncoding 0x80..0x9F aralığı
    let extra: &[(u8, char)] = &[
        (0x80, '\u{20AC}'),
        (0x82, '\u{201A}'),
        (0x83, '\u{0192}'),
        (0x84, '\u{201E}'),
        (0x85, '\u{2026}'),
        (0x86, '\u{2020}'),
        (0x87, '\u{2021}'),
        (0x88, '\u{02C6}'),
        (0x89, '\u{2030}'),
        (0x8A, '\u{0160}'),
        (0x8B, '\u{2039}'),
        (0x8C, '\u{0152}'),
        (0x8E, '\u{017D}'),
        (0x91, '\u{2018}'),
        (0x92, '\u{2019}'),
        (0x93, '\u{201C}'),
        (0x94, '\u{201D}'),
        (0x95, '\u{2022}'),
        (0x96, '\u{2013}'),
        (0x97, '\u{2014}'),
        (0x98, '\u{02DC}'),
        (0x99, '\u{2122}'),
        (0x9A, '\u{0161}'),
        (0x9B, '\u{203A}'),
        (0x9C, '\u{0153}'),
        (0x9E, '\u{017E}'),
        (0x9F, '\u{0178}'),
    ];
    for &(code, ch) in extra {
        t[code as usize] = Some(ch);
    }
    t
}

fn mac_roman_table() -> [Option<char>; 256] {
    let mut t = [None; 256];
    for c in 0x20u8..=0x7E {
        t[c as usize] = Some(c as char);
    }
    t[0x80] = Some('Ä');
    t[0x85] = Some('Ö');
    t[0x86] = Some('Ü');
    t[0x8A] = Some('ä');
    t[0x8D] = Some('ç');
    t[0x9A] = Some('ö');
    t[0x9F] = Some('ü');
    t[0xD0] = Some('–');
    t[0xD1] = Some('—');
    t[0xD2] = Some('“');
    t[0xD3] = Some('”');
    t[0xD4] = Some('‘');
    t[0xD5] = Some('’');
    t[0xDB] = Some('€');
    t
}

fn glyph_name_to_char(name: &str) -> Option<char> {
    if name.len() == 1 {
        return name.chars().next();
    }
    if let Some(hex) = name.strip_prefix("uni") {
        if hex.len() == 4 {
            if let Ok(code) = u32::from_str_radix(hex, 16) {
                return char::from_u32(code);
            }
        }
    }
    if let Some(hex) = name.strip_prefix('u') {
        if (4..=6).contains(&hex.len()) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            if let Ok(code) = u32::from_str_radix(hex, 16) {
                return char::from_u32(code);
            }
        }
    }
    match name {
        // Türkçe kritik glif adları
        "dotlessi" => Some('ı'),
        "Idotaccent" => Some('İ'),
        "gbreve" => Some('ğ'),
        "Gbreve" => Some('Ğ'),
        "scedilla" => Some('ş'),
        "Scedilla" => Some('Ş'),
        "ccedilla" => Some('ç'),
        "Ccedilla" => Some('Ç'),
        "odieresis" => Some('ö'),
        "Odieresis" => Some('Ö'),
        "udieresis" => Some('ü'),
        "Udieresis" => Some('Ü'),
        // Yaygın noktalama ve rakamlar
        "space" => Some(' '),
        "exclam" => Some('!'),
        "quotedbl" => Some('"'),
        "numbersign" => Some('#'),
        "dollar" => Some('$'),
        "percent" => Some('%'),
        "ampersand" => Some('&'),
        "quotesingle" => Some('\''),
        "parenleft" => Some('('),
        "parenright" => Some(')'),
        "asterisk" => Some('*'),
        "plus" => Some('+'),
        "comma" => Some(','),
        "hyphen" | "minus" => Some('-'),
        "period" => Some('.'),
        "slash" => Some('/'),
        "zero" => Some('0'),
        "one" => Some('1'),
        "two" => Some('2'),
        "three" => Some('3'),
        "four" => Some('4'),
        "five" => Some('5'),
        "six" => Some('6'),
        "seven" => Some('7'),
        "eight" => Some('8'),
        "nine" => Some('9'),
        "colon" => Some(':'),
        "semicolon" => Some(';'),
        "less" => Some('<'),
        "equal" => Some('='),
        "greater" => Some('>'),
        "question" => Some('?'),
        "at" => Some('@'),
        "bracketleft" => Some('['),
        "backslash" => Some('\\'),
        "bracketright" => Some(']'),
        "underscore" => Some('_'),
        "grave" => Some('`'),
        "braceleft" => Some('{'),
        "bar" => Some('|'),
        "braceright" => Some('}'),
        "asciitilde" => Some('~'),
        "endash" => Some('–'),
        "emdash" => Some('—'),
        "bullet" => Some('•'),
        "ellipsis" => Some('…'),
        "quoteleft" => Some('‘'),
        "quoteright" => Some('’'),
        "quotedblleft" => Some('“'),
        "quotedblright" => Some('”'),
        "Euro" => Some('€'),
        "degree" => Some('°'),
        "section" => Some('§'),
        "fi" => Some('ﬁ'),
        "fl" => Some('ﬂ'),
        _ => None,
    }
}

#[derive(Debug, Clone)]
struct GraphicsState {
    ctm: [f32; 6],
    char_space: f32,
    word_space: f32,
    h_scale: f32,
    leading: f32,
    font_key: Vec<u8>,
    font_size: f32,
    rise: f32,
}

impl Default for GraphicsState {
    fn default() -> Self {
        Self {
            ctm: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            char_space: 0.0,
            word_space: 0.0,
            h_scale: 1.0,
            leading: 0.0,
            font_key: Vec::new(),
            font_size: 12.0,
            rise: 0.0,
        }
    }
}

/// Sayfanın içerik akışından tüm metinleri, koordinatlı sınır kutularını ve görsel yerleşimlerini çıkarır.
pub fn extract_page_text(doc: &Document, page_number: u32) -> Result<PageTextContent, RenderError> {
    let pages = doc.get_pages();
    let &page_id = pages
        .get(&page_number)
        .ok_or(RenderError::InvalidPage(page_number))?;

    let mut spans = Vec::new();
    let mut image_bboxes = Vec::new();
    let raw_bytes = doc
        .get_page_content_with_limit(page_id, 64 * 1024 * 1024)
        .unwrap_or_default();
    let res_dict = resolve_resources(doc, page_id);
    let mut font_cache = HashMap::new();
    let mut state = GraphicsState::default();

    interpret_stream(
        doc,
        &raw_bytes,
        res_dict,
        &mut state,
        &mut font_cache,
        &mut spans,
        &mut image_bboxes,
        0,
    );

    // Görsel okuma düzenine göre sırala (üstten alta satırlar, soldan sağa sütunlar)
    let (full_text, char_ranges) = assemble_reading_order_text(&mut spans);

    Ok(PageTextContent {
        page_number,
        full_text,
        spans,
        image_bboxes,
        char_ranges,
    })
}

#[allow(clippy::too_many_arguments)]
fn interpret_stream(
    doc: &Document,
    raw_bytes: &[u8],
    res_dict: Option<&Dictionary>,
    initial_state: &mut GraphicsState,
    font_cache: &mut HashMap<Vec<u8>, FontDecoder>,
    spans: &mut Vec<TextSpan>,
    image_bboxes: &mut Vec<[f32; 4]>,
    depth: usize,
) {
    if depth > 12 || raw_bytes.is_empty() {
        return;
    }
    let Ok(content) = Content::decode(raw_bytes) else {
        return;
    };

    let fonts_dict = res_dict
        .and_then(|r| r.get(b"Font").ok())
        .and_then(|o| deref_dict(doc, o));
    let xobj_dict = res_dict
        .and_then(|r| r.get(b"XObject").ok())
        .and_then(|o| deref_dict(doc, o));

    let mut gs_stack: Vec<GraphicsState> = Vec::new();
    let mut state = initial_state.clone();
    let mut tm: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mut tlm: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

    for op in &content.operations {
        match op.operator.as_str() {
            "q" => gs_stack.push(state.clone()),
            "Q" => {
                if let Some(prev) = gs_stack.pop() {
                    state = prev;
                }
            }
            "cm" if op.operands.len() >= 6 => {
                if let Some(m) = read_matrix(&op.operands) {
                    state.ctm = mat_mul(m, state.ctm);
                }
            }
            "BT" => {
                tm = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
                tlm = tm;
            }
            "ET" => {}
            "Tc" => {
                if let Some(v) = op.operands.first().and_then(obj_as_f32) {
                    state.char_space = v;
                }
            }
            "Tw" => {
                if let Some(v) = op.operands.first().and_then(obj_as_f32) {
                    state.word_space = v;
                }
            }
            "Tz" => {
                if let Some(v) = op.operands.first().and_then(obj_as_f32) {
                    state.h_scale = (v / 100.0).max(0.01);
                }
            }
            "TL" => {
                if let Some(v) = op.operands.first().and_then(obj_as_f32) {
                    state.leading = v;
                }
            }
            "Ts" => {
                if let Some(v) = op.operands.first().and_then(obj_as_f32) {
                    state.rise = v;
                }
            }
            "Tf" if op.operands.len() >= 2 => {
                if let Ok(name) = op.operands[0].as_name() {
                    state.font_key = name.to_vec();
                    if !font_cache.contains_key(name) {
                        if let Some(fd) = fonts_dict {
                            if let Ok(fobj) = fd.get(name) {
                                font_cache
                                    .insert(name.to_vec(), load_font_decoder(doc, fobj));
                            }
                        }
                    }
                }
                if let Some(sz) = obj_as_f32(&op.operands[1]) {
                    state.font_size = sz.abs().max(0.5);
                }
            }
            "Tm" if op.operands.len() >= 6 => {
                if let Some(m) = read_matrix(&op.operands) {
                    tm = m;
                    tlm = m;
                }
            }
            "Td" if op.operands.len() >= 2 => {
                let tx = obj_as_f32(&op.operands[0]).unwrap_or(0.0);
                let ty = obj_as_f32(&op.operands[1]).unwrap_or(0.0);
                tlm = mat_mul([1.0, 0.0, 0.0, 1.0, tx, ty], tlm);
                tm = tlm;
            }
            "TD" if op.operands.len() >= 2 => {
                let tx = obj_as_f32(&op.operands[0]).unwrap_or(0.0);
                let ty = obj_as_f32(&op.operands[1]).unwrap_or(0.0);
                state.leading = -ty;
                tlm = mat_mul([1.0, 0.0, 0.0, 1.0, tx, ty], tlm);
                tm = tlm;
            }
            "T*" => {
                tlm = mat_mul([1.0, 0.0, 0.0, 1.0, 0.0, -state.leading], tlm);
                tm = tlm;
            }
            "Tj" => {
                if let Some(Object::String(bytes, _)) = op.operands.first() {
                    emit_text_bytes(bytes, &state, &mut tm, font_cache, spans);
                }
            }
            "'" => {
                tlm = mat_mul([1.0, 0.0, 0.0, 1.0, 0.0, -state.leading], tlm);
                tm = tlm;
                if let Some(Object::String(bytes, _)) = op.operands.first() {
                    emit_text_bytes(bytes, &state, &mut tm, font_cache, spans);
                }
            }
            "\"" if op.operands.len() >= 3 => {
                state.word_space = obj_as_f32(&op.operands[0]).unwrap_or(state.word_space);
                state.char_space = obj_as_f32(&op.operands[1]).unwrap_or(state.char_space);
                tlm = mat_mul([1.0, 0.0, 0.0, 1.0, 0.0, -state.leading], tlm);
                tm = tlm;
                if let Object::String(bytes, _) = &op.operands[2] {
                    emit_text_bytes(bytes, &state, &mut tm, font_cache, spans);
                }
            }
            "TJ" => {
                if let Some(Object::Array(items)) = op.operands.first() {
                    for item in items {
                        match item {
                            Object::String(bytes, _) => {
                                emit_text_bytes(bytes, &state, &mut tm, font_cache, spans);
                            }
                            Object::Integer(adj) => {
                                let shift = -(*adj as f32 / 1000.0) * state.font_size * state.h_scale;
                                tm = mat_mul([1.0, 0.0, 0.0, 1.0, shift, 0.0], tm);
                            }
                            Object::Real(adj) => {
                                let shift = -(*adj as f32 / 1000.0) * state.font_size * state.h_scale;
                                tm = mat_mul([1.0, 0.0, 0.0, 1.0, shift, 0.0], tm);
                            }
                            _ => {}
                        }
                    }
                }
            }
            "Do" => {
                if let Some(Ok(xname)) = op.operands.first().map(|o| o.as_name()) {
                    if let Some(xd) = xobj_dict {
                        if let Ok(xref) = xd.get(xname) {
                            if let Ok(Object::Stream(stream)) =
                                xref.as_reference().and_then(|id| doc.get_object(id))
                            {
                                let subtype = stream
                                    .dict
                                    .get(b"Subtype")
                                    .ok()
                                    .and_then(|o| o.as_name().ok());
                                if subtype == Some(b"Image") {
                                    let p0 = apply_mat(state.ctm, 0.0, 0.0);
                                    let p1 = apply_mat(state.ctm, 1.0, 1.0);
                                    image_bboxes.push([
                                        p0.0.min(p1.0),
                                        p0.1.min(p1.1),
                                        p0.0.max(p1.0),
                                        p0.1.max(p1.1),
                                    ]);
                                } else if subtype == Some(b"Form") {
                                    let mut form_state = state.clone();
                                    if let Ok(Object::Array(m)) = stream.dict.get(b"Matrix") {
                                        if let Some(fm) = read_matrix(m) {
                                            form_state.ctm = mat_mul(fm, form_state.ctm);
                                        }
                                    }
                                    let form_res = stream
                                        .dict
                                        .get(b"Resources")
                                        .ok()
                                        .and_then(|o| deref_dict(doc, o))
                                        .or(res_dict);
                                    if let Ok(raw) = stream.decompressed_content() {
                                        let mut form_fonts = HashMap::new();
                                        interpret_stream(
                                            doc,
                                            &raw,
                                            form_res,
                                            &mut form_state,
                                            &mut form_fonts,
                                            spans,
                                            image_bboxes,
                                            depth + 1,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn emit_text_bytes(
    bytes: &[u8],
    state: &GraphicsState,
    tm: &mut [f32; 6],
    font_cache: &HashMap<Vec<u8>, FontDecoder>,
    spans: &mut Vec<TextSpan>,
) {
    let fallback;
    let decoder = match font_cache.get(&state.font_key) {
        Some(d) => d,
        None => {
            fallback = FontDecoder {
                name: "Helvetica".into(),
                is_bold: false,
                is_italic: false,
                to_unicode: HashMap::new(),
                code_lengths: vec![1],
                encoding: FontEncodingMode::SingleByte {
                    table: win_ansi_table(),
                },
                widths: HashMap::new(),
                default_width: 500.0,
            };
            &fallback
        }
    };

    let decoded = decoder.decode_bytes(bytes);
    if decoded.is_empty() {
        return;
    }

    let mut text = String::new();
    let mut total_tx = 0.0f32;
    for (glyph_str, width_1000) in &decoded {
        text.push_str(glyph_str);
        let word_extra = if glyph_str == " " { state.word_space } else { 0.0 };
        let tx = ((width_1000 / 1000.0) * state.font_size + state.char_space + word_extra)
            * state.h_scale;
        total_tx += tx;
    }

    let trm_start = mat_mul([1.0, 0.0, 0.0, 1.0, 0.0, state.rise], mat_mul(*tm, state.ctm));
    let eff_size = ((trm_start[0].hypot(trm_start[1]) + trm_start[2].hypot(trm_start[3])) * 0.5
        * state.font_size)
        .max(1.0);
    let x0 = trm_start[4];
    let y0 = trm_start[5] - eff_size * 0.2;
    let end_pt = apply_mat(trm_start, total_tx, 0.0);
    let x1 = end_pt.0.max(x0 + 1.0);
    let y1 = y0 + eff_size * 1.15;

    *tm = mat_mul([1.0, 0.0, 0.0, 1.0, total_tx, 0.0], *tm);

    let normalized = normalize_nfc(&text);
    if !normalized.is_empty() {
        spans.push(TextSpan {
            text: normalized,
            bbox: [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)],
            font_name: decoder.name.clone(),
            font_size: eff_size,
            is_bold: decoder.is_bold,
            is_italic: decoder.is_italic,
        });
    }
}

fn assemble_reading_order_text(spans: &mut [TextSpan]) -> (String, Vec<SpanCharRange>) {
    if spans.is_empty() {
        return (String::new(), Vec::new());
    }

    // Üstten alta (y azalan), aynı satırda soldan sağa (x artan) sıralama
    spans.sort_by(|a, b| {
        let ay = (a.bbox[1] + a.bbox[3]) * 0.5;
        let by = (b.bbox[1] + b.bbox[3]) * 0.5;
        let tol = a.font_size.max(b.font_size) * 0.45;
        if (ay - by).abs() <= tol {
            a.bbox[0].total_cmp(&b.bbox[0])
        } else {
            by.total_cmp(&ay)
        }
    });

    let mut full = String::new();
    let mut ranges = Vec::with_capacity(spans.len());
    let mut cur_chars = 0usize;

    for idx in 0..spans.len() {
        if idx > 0 {
            let prev = &spans[idx - 1];
            let curr = &spans[idx];
            let prev_cy = (prev.bbox[1] + prev.bbox[3]) * 0.5;
            let curr_cy = (curr.bbox[1] + curr.bbox[3]) * 0.5;
            let tol = prev.font_size.max(curr.font_size) * 0.45;

            if (prev_cy - curr_cy).abs() > tol {
                if !full.ends_with('\n') {
                    full.push('\n');
                    cur_chars += 1;
                }
            } else {
                let gap = curr.bbox[0] - prev.bbox[2];
                let space_thresh = prev.font_size.min(curr.font_size) * 0.16;
                if gap > space_thresh
                    && !full.ends_with(' ')
                    && !curr.text.starts_with(' ')
                {
                    full.push(' ');
                    cur_chars += 1;
                }
            }
        }

        let span_char_len = spans[idx].text.chars().count();
        let start = cur_chars;
        full.push_str(&spans[idx].text);
        cur_chars += span_char_len;
        ranges.push(SpanCharRange {
            span_index: idx,
            char_start: start,
            char_end: cur_chars,
        });
    }

    (full, ranges)
}

/// Tüm belge sayfalarının metinlerini paralel olarak (`rayon`) çıkarır.
pub fn extract_all_pages_text(doc: &Document) -> Vec<PageTextContent> {
    let mut page_nums: Vec<u32> = doc.get_pages().keys().copied().collect();
    page_nums.sort_unstable();
    let mut pages: Vec<PageTextContent> = page_nums
        .par_iter()
        .filter_map(|&num| extract_page_text(doc, num).ok())
        .collect();
    pages.sort_by_key(|p| p.page_number);
    pages
}

/// Belge genelinde Türkçe (`i/İ`, `ı/I`) duyarlı arama yapar ve sayfa üstü vurgulama kutularını döner.
pub fn search_document(
    doc: &Document,
    query: &str,
    opts: &SearchOptions,
) -> Result<Vec<DocumentSearchHit>, RenderError> {
    let nfc_query = normalize_nfc(query);
    if nfc_query.is_empty() {
        return Ok(Vec::new());
    }
    // Deseni önceden doğrula
    let _ = odak_tr_locale::compile_search_regex(&nfc_query, opts)?;

    let pages = extract_all_pages_text(doc);
    let mut hits = Vec::new();

    for page in &pages {
        if page.full_text.is_empty() {
            continue;
        }
        let matches = find_all_matches(&page.full_text, &nfc_query, opts)?;
        for (m_idx, m) in matches.into_iter().enumerate() {
            let mut rects = Vec::new();
            for range in &page.char_ranges {
                let ov_start = m.char_start.max(range.char_start);
                let ov_end = m.char_end.min(range.char_end);
                if ov_start < ov_end {
                    let span = &page.spans[range.span_index];
                    let span_len = (range.char_end - range.char_start).max(1) as f32;
                    let f0 = (ov_start - range.char_start) as f32 / span_len;
                    let f1 = (ov_end - range.char_start) as f32 / span_len;
                    let w = span.bbox[2] - span.bbox[0];
                    rects.push([
                        span.bbox[0] + w * f0,
                        span.bbox[1],
                        span.bbox[0] + w * f1,
                        span.bbox[3],
                    ]);
                }
            }

            let snippet = build_snippet(&page.full_text, m.byte_start, m.byte_end, 44);
            hits.push(DocumentSearchHit {
                page_number: page.page_number,
                match_index: m_idx,
                matched_text: m.matched_text,
                snippet,
                rects,
            });
        }
    }

    Ok(hits)
}

/// Dinamik Yeniden Akış (Reflow) Modu için başlık, paragraf, liste ve görsel bloklarını çıkarır.
pub fn extract_reflow_blocks(
    doc: &Document,
    page_range: Option<(u32, u32)>,
) -> Vec<ReflowBlock> {
    let mut pages = extract_all_pages_text(doc);
    if let Some((start_p, end_p)) = page_range {
        pages.retain(|p| p.page_number >= start_p && p.page_number <= end_p);
    }

    let mut all_sizes: Vec<f32> = pages
        .iter()
        .flat_map(|p| p.spans.iter().map(|s| s.font_size))
        .collect();
    all_sizes.sort_by(|a, b| a.total_cmp(b));
    let body_size = if all_sizes.is_empty() {
        12.0
    } else {
        all_sizes[all_sizes.len() / 2]
    };

    let mut blocks = Vec::new();
    for page in pages {
        // Satırlara grupla
        let mut lines: Vec<(f32, f32, bool, bool, String)> = Vec::new();
        for span in &page.spans {
            let trimmed = span.text.trim();
            if trimmed.is_empty() {
                continue;
            }
            let cy = (span.bbox[1] + span.bbox[3]) * 0.5;
            if let Some(last) = lines.last_mut() {
                let tol = last.1.max(span.font_size) * 0.45;
                if (last.0 - cy).abs() <= tol {
                    if !last.4.ends_with(' ') {
                        last.4.push(' ');
                    }
                    last.4.push_str(trimmed);
                    last.1 = last.1.max(span.font_size);
                    last.2 |= span.is_bold;
                    last.3 &= span.is_italic;
                    continue;
                }
            }
            lines.push((
                cy,
                span.font_size,
                span.is_bold,
                span.is_italic,
                trimmed.to_string(),
            ));
        }

        // Satırları paragraf/başlık bloklarında birleştir
        let mut idx = 0usize;
        while idx < lines.len() {
            let (cy, fsize, bold, italic, ref line_text) = lines[idx];
            let is_h1 = fsize >= body_size * 1.45 || (fsize >= 18.0 && bold);
            let is_h2 = !is_h1 && (fsize >= body_size * 1.2 || (bold && line_text.len() < 90));
            let is_list = line_text.starts_with("• ")
                || line_text.starts_with("- ")
                || line_text.starts_with("* ");

            if is_h1 || is_h2 || is_list {
                blocks.push(ReflowBlock {
                    kind: if is_h1 {
                        ReflowBlockKind::Heading1
                    } else if is_h2 {
                        ReflowBlockKind::Heading2
                    } else {
                        ReflowBlockKind::ListItem
                    },
                    page_number: page.page_number,
                    text: line_text.clone(),
                    font_size: fsize,
                    is_bold: bold,
                    is_italic: italic,
                });
                idx += 1;
                continue;
            }

            let mut para = line_text.clone();
            let mut prev_y = cy;
            idx += 1;
            while idx < lines.len() {
                let (ny, nfsize, nbold, _, ref ntext) = lines[idx];
                let gap = (prev_y - ny).abs();
                let next_is_special = nfsize >= body_size * 1.2
                    || (nbold && ntext.len() < 90)
                    || ntext.starts_with("• ")
                    || ntext.starts_with("- ");
                if gap > fsize.max(nfsize) * 1.9 || next_is_special {
                    break;
                }
                if para.ends_with('-') && !para.ends_with(" -") {
                    para.pop();
                    para.push_str(ntext);
                } else {
                    para.push(' ');
                    para.push_str(ntext);
                }
                prev_y = ny;
                idx += 1;
            }

            blocks.push(ReflowBlock {
                kind: ReflowBlockKind::Paragraph,
                page_number: page.page_number,
                text: para,
                font_size: fsize,
                is_bold: bold,
                is_italic: italic,
            });
        }

        for (img_idx, bbox) in page.image_bboxes.iter().enumerate() {
            blocks.push(ReflowBlock {
                kind: ReflowBlockKind::ImagePlaceholder,
                page_number: page.page_number,
                text: format!(
                    "Gömülü Görsel #{} ({}×{} pt)",
                    img_idx + 1,
                    (bbox[2] - bbox[0]).round(),
                    (bbox[3] - bbox[1]).round()
                ),
                font_size: body_size,
                is_bold: false,
                is_italic: true,
            });
        }
    }

    blocks
}

fn clamp_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn build_snippet(text: &str, match_start: usize, match_end: usize, radius_chars: usize) -> String {
    let nfc = normalize_nfc(text);
    let start = clamp_char_boundary(&nfc, match_start);
    let end = clamp_char_boundary(&nfc, match_end).max(start);
    let before = &nfc[..start];
    let after = &nfc[end..];

    let before_chars: Vec<char> = before.chars().collect();
    let prefix_start = before_chars.len().saturating_sub(radius_chars);
    let prefix: String = before_chars[prefix_start..].iter().collect();
    let matched = &nfc[start..end];
    let suffix: String = after.chars().take(radius_chars).collect();

    let mut out = String::new();
    if prefix_start > 0 {
        out.push('…');
    }
    out.push_str(prefix.trim_start());
    out.push_str(matched);
    out.push_str(suffix.trim_end());
    if after.chars().count() > radius_chars {
        out.push('…');
    }
    out.replace(['\r', '\n'], " ")
}

pub fn resolve_resources(doc: &Document, page_id: ObjectId) -> Option<&Dictionary> {
    let mut current = Some(page_id);
    for _ in 0..64 {
        let id = current?;
        let dict = doc.get_dictionary(id).ok()?;
        if let Ok(res_obj) = dict.get(b"Resources") {
            if let Some(res_dict) = deref_dict(doc, res_obj) {
                return Some(res_dict);
            }
        }
        current = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }
    None
}

fn read_matrix(ops: &[Object]) -> Option<[f32; 6]> {
    if ops.len() < 6 {
        return None;
    }
    Some([
        obj_as_f32(&ops[0])?,
        obj_as_f32(&ops[1])?,
        obj_as_f32(&ops[2])?,
        obj_as_f32(&ops[3])?,
        obj_as_f32(&ops[4])?,
        obj_as_f32(&ops[5])?,
    ])
}

#[inline]
fn mat_mul(a: [f32; 6], b: [f32; 6]) -> [f32; 6] {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

#[inline]
fn apply_mat(m: [f32; 6], x: f32, y: f32) -> (f32, f32) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

fn obj_as_f32(obj: &Object) -> Option<f32> {
    match obj {
        Object::Real(v) => Some(*v as f32),
        Object::Integer(v) => Some(*v as f32),
        _ => None,
    }
}

fn deref_obj<'a>(doc: &'a Document, mut obj: &'a Object) -> &'a Object {
    for _ in 0..32 {
        if let Object::Reference(id) = obj {
            if let Some(target) = doc.objects.get(id) {
                obj = target;
            } else {
                break;
            }
        } else {
            break;
        }
    }
    obj
}

fn deref_dict<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Dictionary> {
    match deref_obj(doc, obj) {
        Object::Dictionary(d) => Some(d),
        _ => None,
    }
}

fn deref_array<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a [Object]> {
    match deref_obj(doc, obj) {
        Object::Array(a) => Some(a.as_slice()),
        _ => None,
    }
}

fn deref_stream_bytes(doc: &Document, obj: &Object) -> Option<Vec<u8>> {
    match deref_obj(doc, obj) {
        Object::Stream(s) => s
            .decompressed_content()
            .ok()
            .or_else(|| Some(s.content.clone())),
        _ => None,
    }
}
