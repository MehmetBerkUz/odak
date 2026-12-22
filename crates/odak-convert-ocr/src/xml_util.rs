use std::collections::HashMap;

use odak_tr_locale::normalize_nfc;

use crate::error::ConvertOcrError;

/// DOM ağacı çocuk düğümü.
#[derive(Debug, Clone)]
pub enum XmlChild {
    Element(XmlNode),
    Text(String),
}

/// Hafif UTF-8 XML öğe düğümü.
#[derive(Debug, Clone)]
pub struct XmlNode {
    pub name: String,
    pub attrs: HashMap<String, String>,
    pub children: Vec<XmlChild>,
}

impl XmlNode {
    pub fn local_name(&self) -> &str {
        local_tag(&self.name)
    }

    pub fn attr(&self, key: &str) -> Option<&str> {
        if let Some(v) = self.attrs.get(key) {
            return Some(v.as_str());
        }
        let target_local = local_tag(key);
        for (k, v) in &self.attrs {
            if local_tag(k) == target_local {
                return Some(v.as_str());
            }
        }
        None
    }

    pub fn child(&self, local: &str) -> Option<&XmlNode> {
        for c in &self.children {
            if let XmlChild::Element(el) = c {
                if el.local_name() == local {
                    return Some(el);
                }
            }
        }
        None
    }

    pub fn children_named<'a>(&'a self, local: &str) -> Vec<&'a XmlNode> {
        let mut out = Vec::new();
        for c in &self.children {
            if let XmlChild::Element(el) = c {
                if el.local_name() == local {
                    out.push(el);
                }
            }
        }
        out
    }

    pub fn element_children(&self) -> Vec<&XmlNode> {
        let mut out = Vec::new();
        for c in &self.children {
            if let XmlChild::Element(el) = c {
                out.push(el);
            }
        }
        out
    }

    pub fn descendants_named<'a>(&'a self, local: &str) -> Vec<&'a XmlNode> {
        let mut out = Vec::new();
        collect_descendants(self, local, &mut out);
        out
    }

    pub fn collect_text(&self) -> String {
        let mut buf = String::new();
        append_text(self, &mut buf);
        buf
    }
}

fn collect_descendants<'a>(node: &'a XmlNode, local: &str, out: &mut Vec<&'a XmlNode>) {
    for c in &node.children {
        if let XmlChild::Element(el) = c {
            if el.local_name() == local {
                out.push(el);
            }
            collect_descendants(el, local, out);
        }
    }
}

fn append_text(node: &XmlNode, buf: &mut String) {
    for c in &node.children {
        match c {
            XmlChild::Text(t) => buf.push_str(t),
            XmlChild::Element(el) => append_text(el, buf),
        }
    }
}

pub fn local_tag(name: &str) -> &str {
    name.rsplit_once(':').map(|(_, l)| l).unwrap_or(name)
}

/// XML 1.0 için geçersiz denetim karakterlerini temizler ve Türkçe metni NFC biçimine getirir.
pub fn sanitize_xml_text(s: &str) -> String {
    let nfc = normalize_nfc(s);
    nfc.chars()
        .filter(|&ch| {
            let c = ch as u32;
            c == 0x09
                || c == 0x0A
                || c == 0x0D
                || (0x20..=0xD7FF).contains(&c)
                || (0xE000..=0xFFFD).contains(&c)
                || (0x10000..=0x10FFFF).contains(&c)
        })
        .collect()
}

pub fn xml_escape_text(s: &str) -> String {
    let clean = sanitize_xml_text(s);
    let mut out = String::with_capacity(clean.len() + 8);
    for ch in clean.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn xml_escape_attr(s: &str) -> String {
    let clean = sanitize_xml_text(s);
    let mut out = String::with_capacity(clean.len() + 8);
    for ch in clean.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn xml_unescape(raw: &str) -> String {
    if !raw.contains('&') {
        return normalize_nfc(raw);
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            if semi <= 12 {
                let entity = &after[..semi];
                if let Some(decoded) = decode_entity(entity) {
                    out.push(decoded);
                    rest = &after[semi + 1..];
                    continue;
                }
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    normalize_nfc(&out)
}

fn decode_entity(entity: &str) -> Option<char> {
    match entity {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{00A0}'),
        "ccedil" => Some('ç'),
        "Ccedil" => Some('Ç'),
        "ouml" => Some('ö'),
        "Ouml" => Some('Ö'),
        "uuml" => Some('ü'),
        "Uuml" => Some('Ü'),
        "mdash" => Some('—'),
        "ndash" => Some('–'),
        "hellip" => Some('…'),
        "euro" => Some('€'),
        "bull" => Some('•'),
        "copy" => Some('©'),
        "reg" => Some('®'),
        "trade" => Some('™'),
        _ if entity.starts_with("#x") || entity.starts_with("#X") => {
            u32::from_str_radix(&entity[2..], 16).ok().and_then(char::from_u32)
        }
        _ if entity.starts_with('#') => entity[1..].parse::<u32>().ok().and_then(char::from_u32),
        _ => None,
    }
}

/// UTF-8 XML belgesini ayrıştırır (prolog, yorum, CDATA ve ad alanlarını işler).
pub fn parse_xml(input: &str) -> Result<XmlNode, ConvertOcrError> {
    let clean = input.trim_start_matches('\u{FEFF}');
    let bytes = clean.as_bytes();
    let mut i = 0usize;
    let mut stack: Vec<XmlNode> = Vec::new();
    let mut root: Option<XmlNode> = None;

    while i < bytes.len() {
        if let Some(rel_lt) = clean[i..].find('<') {
            if rel_lt > 0 {
                let txt = xml_unescape(&clean[i..i + rel_lt]);
                if let Some(top) = stack.last_mut() {
                    if !txt.is_empty() {
                        top.children.push(XmlChild::Text(txt));
                    }
                }
                i += rel_lt;
            }
        } else {
            break;
        }

        if clean[i..].starts_with("<!--") {
            let end = clean[i + 4..]
                .find("-->")
                .map(|p| i + 4 + p + 3)
                .ok_or_else(|| ConvertOcrError::InvalidMarkup("Kapatılmamış XML yorumu.".into()))?;
            i = end;
            continue;
        }

        if clean[i..].starts_with("<![CDATA[") {
            let end = clean[i + 9..]
                .find("]]>")
                .ok_or_else(|| ConvertOcrError::InvalidMarkup("Kapatılmamış CDATA bloğu.".into()))?;
            let cdata = normalize_nfc(&clean[i + 9..i + 9 + end]);
            if let Some(top) = stack.last_mut() {
                top.children.push(XmlChild::Text(cdata));
            }
            i = i + 9 + end + 3;
            continue;
        }

        if clean[i..].starts_with("<?") {
            let end = clean[i + 2..]
                .find("?>")
                .map(|p| i + 2 + p + 2)
                .ok_or_else(|| {
                    ConvertOcrError::InvalidMarkup("Kapatılmamış XML işleme yönergesi.".into())
                })?;
            i = end;
            continue;
        }

        if clean[i..].starts_with("<!") {
            i = skip_doctype(clean, i)?;
            continue;
        }

        if clean[i..].starts_with("</") {
            let close_gt = clean[i + 2..]
                .find('>')
                .map(|p| i + 2 + p)
                .ok_or_else(|| ConvertOcrError::InvalidMarkup("Bozuk XML kapanış etiketi.".into()))?;
            let close_name = clean[i + 2..close_gt].trim();
            let node = stack.pop().ok_or_else(|| {
                ConvertOcrError::InvalidMarkup(format!("Fazla kapanış etiketi: </{close_name}>"))
            })?;
            if local_tag(&node.name) != local_tag(close_name) {
                return Err(ConvertOcrError::InvalidMarkup(format!(
                    "Eşleşmeyen XML etiketleri: <{}> ile </{}>",
                    node.name, close_name
                )));
            }
            if let Some(parent) = stack.last_mut() {
                parent.children.push(XmlChild::Element(node));
            } else if root.is_none() {
                root = Some(node);
            }
            i = close_gt + 1;
            continue;
        }

        let (node, self_closing, next_i) = parse_open_tag(clean, i)?;
        if self_closing {
            if let Some(parent) = stack.last_mut() {
                parent.children.push(XmlChild::Element(node));
            } else if root.is_none() {
                root = Some(node);
            }
        } else {
            stack.push(node);
        }
        i = next_i;
    }

    if let Some(unclosed) = stack.pop() {
        return Err(ConvertOcrError::InvalidMarkup(format!(
            "Kapatılmamış XML etiketi: <{}>",
            unclosed.name
        )));
    }

    root.ok_or_else(|| ConvertOcrError::InvalidMarkup("Kök XML öğesi bulunamadı.".into()))
}

fn skip_doctype(clean: &str, start: usize) -> Result<usize, ConvertOcrError> {
    let bytes = clean.as_bytes();
    let mut i = start + 2;
    let mut bracket_depth = 0usize;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else {
            match b {
                b'"' | b'\'' => quote = Some(b),
                b'[' => bracket_depth += 1,
                b']' => bracket_depth = bracket_depth.saturating_sub(1),
                b'>' if bracket_depth == 0 => return Ok(i + 1),
                _ => {}
            }
        }
        i += 1;
    }
    Err(ConvertOcrError::InvalidMarkup(
        "Kapatılmamış <!DOCTYPE> bildirimi.".into(),
    ))
}

fn parse_open_tag(clean: &str, start: usize) -> Result<(XmlNode, bool, usize), ConvertOcrError> {
    let bytes = clean.as_bytes();
    let mut i = start + 1;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let name_start = i;
    while i < bytes.len()
        && !bytes[i].is_ascii_whitespace()
        && bytes[i] != b'>'
        && bytes[i] != b'/'
    {
        i += 1;
    }
    if i == name_start {
        return Err(ConvertOcrError::InvalidMarkup("Boş XML etiket adı.".into()));
    }
    let name = clean[name_start..i].to_string();
    let mut attrs = HashMap::new();

    loop {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            return Err(ConvertOcrError::InvalidMarkup(format!(
                "<{name}> etiketi kapatılmamış."
            )));
        }
        if bytes[i] == b'>' {
            return Ok((
                XmlNode {
                    name,
                    attrs,
                    children: Vec::new(),
                },
                false,
                i + 1,
            ));
        }
        if clean[i..].starts_with("/>") {
            return Ok((
                XmlNode {
                    name,
                    attrs,
                    children: Vec::new(),
                },
                true,
                i + 2,
            ));
        }

        let key_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'>'
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let key = clean[key_start..i].to_string();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() {
                return Err(ConvertOcrError::InvalidMarkup(
                    "XML öznitelik değeri eksik.".into(),
                ));
            }
            let quote = bytes[i];
            if quote == b'"' || quote == b'\'' {
                i += 1;
                let val_start = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                if i >= bytes.len() {
                    return Err(ConvertOcrError::InvalidMarkup(
                        "Kapatılmamış XML öznitelik tırnağı.".into(),
                    ));
                }
                let val = xml_unescape(&clean[val_start..i]);
                i += 1;
                if !key.is_empty() {
                    attrs.insert(key, val);
                }
            } else {
                let val_start = i;
                while i < bytes.len()
                    && !bytes[i].is_ascii_whitespace()
                    && bytes[i] != b'>'
                    && bytes[i] != b'/'
                {
                    i += 1;
                }
                let val = xml_unescape(&clean[val_start..i]);
                if !key.is_empty() {
                    attrs.insert(key, val);
                }
            }
        } else if !key.is_empty() {
            attrs.insert(key, String::new());
        }
    }
}
