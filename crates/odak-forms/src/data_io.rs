use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use lopdf::{Dictionary, Document, Object};
use odak_core::{object_to_text, pdf_text_object, PdfSession};
use odak_fonts::FontRegistry;
use odak_tr_locale::{
    equals_ignore_case_tr, normalize_nfc, parse_number_tr, to_lowercase_tr, utf8_csv_with_bom,
};
use odak_convert_ocr::xml_util::{parse_xml, xml_escape_attr, xml_escape_text, XmlNode};
use odak_convert_ocr::zip_io::ZipWriter;

use crate::acroform::{
    apply_field_value_in_tx, list_form_fields, recalculate_and_validate_in_tx,
};
use crate::error::FormError;
use crate::model::{
    FormAggregateFormat, FormAggregateOptions, FormAggregationReport, FormDataFormat,
    FormFieldKind, FormImportReport,
};

/// Belgedeki tekil alan adları ve güncel değerlerini okur (`/FT /Sig` hariçtir).
pub fn collect_unique_field_values(doc: &Document) -> Vec<(String, String)> {
    let fields = list_form_fields(doc);
    let mut order: Vec<String> = Vec::new();
    let mut map: HashMap<String, (String, FormFieldKind)> = HashMap::new();

    for f in fields {
        let key = to_lowercase_tr(f.name.trim());
        if key.is_empty() {
            continue;
        }
        if let Some((existing_val, _kind)) = map.get_mut(&key) {
            if existing_val.is_empty() && !f.value.is_empty() {
                *existing_val = f.value.clone();
            }
        } else {
            order.push(f.name.clone());
            map.insert(key, (f.value.clone(), f.kind));
        }
    }

    order
        .into_iter()
        .map(|canon_name| {
            let k = to_lowercase_tr(canon_name.trim());
            let val = map.remove(&k).map(|(v, _)| v).unwrap_or_default();
            (canon_name, val)
        })
        .collect()
}

fn ensure_parent_dir(path: &Path) -> Result<(), FormError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    Ok(())
}

/// Form alan verilerini FDF, XFDF, XML veya UTF-8 BOM'lu CSV olarak dışa aktarır.
pub fn export_form_data(
    session: &PdfSession,
    format: FormDataFormat,
    output_path: &Path,
) -> Result<usize, FormError> {
    let pairs = collect_unique_field_values(&session.doc);
    let source_name = session.display_name();
    let bytes = match format {
        FormDataFormat::Xfdf => build_xfdf_bytes(&source_name, &pairs),
        FormDataFormat::Fdf => build_fdf_bytes(&source_name, &pairs)?,
        FormDataFormat::Xml => build_xml_bytes(&source_name, &pairs),
        FormDataFormat::Csv => {
            let headers: Vec<String> = pairs.iter().map(|(k, _)| k.clone()).collect();
            let row: Vec<String> = pairs.iter().map(|(_, v)| v.clone()).collect();
            utf8_csv_with_bom(&headers, &[row], ';')
        }
    };

    ensure_parent_dir(output_path)?;
    std::fs::write(output_path, &bytes)?;
    Ok(pairs.len())
}

fn build_xfdf_bytes(source_name: &str, pairs: &[(String, String)]) -> Vec<u8> {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <xfdf xmlns=\"http://ns.adobe.com/xfdf/\" xml:space=\"preserve\">\n",
    );
    xml.push_str(&format!("  <f href=\"{}\"/>\n", xml_escape_attr(source_name)));
    xml.push_str("  <fields>\n");
    for (name, value) in pairs {
        xml.push_str(&format!(
            "    <field name=\"{}\"><value>{}</value></field>\n",
            xml_escape_attr(name),
            xml_escape_text(value)
        ));
    }
    xml.push_str("  </fields>\n</xfdf>\n");
    xml.into_bytes()
}

fn build_xml_bytes(source_name: &str, pairs: &[(String, String)]) -> Vec<u8> {
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <odakFormData version=\"1.0\" source=\"{}\">\n  <alanlar>\n",
        xml_escape_attr(source_name)
    );
    for (name, value) in pairs {
        xml.push_str(&format!(
            "    <alan ad=\"{}\"><deger>{}</deger></alan>\n",
            xml_escape_attr(name),
            xml_escape_text(value)
        ));
    }
    xml.push_str("  </alanlar>\n</odakFormData>\n");
    xml.into_bytes()
}

fn build_fdf_bytes(source_name: &str, pairs: &[(String, String)]) -> Result<Vec<u8>, FormError> {
    let mut doc = Document::with_version("1.2");
    let mut field_refs = Vec::with_capacity(pairs.len());
    for (name, value) in pairs {
        let mut fd = Dictionary::new();
        fd.set("T", pdf_text_object(name));
        fd.set("V", pdf_text_object(value));
        let fid = doc.add_object(fd);
        field_refs.push(Object::Reference(fid));
    }

    let mut fdf_dict = Dictionary::new();
    fdf_dict.set("F", pdf_text_object(source_name));
    fdf_dict.set("Fields", Object::Array(field_refs));

    let mut root_dict = Dictionary::new();
    root_dict.set("FDF", Object::Dictionary(fdf_dict));
    let root_id = doc.add_object(root_dict);
    doc.trailer.set("Root", Object::Reference(root_id));

    let mut buf = Vec::new();
    doc.save_to(&mut buf)?;
    // Adobe FDF 1.2 başlığı (`%PDF-` ile aynı uzunlukta olduğu için xref konumları korunur)
    if buf.starts_with(b"%PDF-") {
        buf[..5].copy_from_slice(b"%FDF-");
    }
    Ok(buf)
}

/// Dosya uzantısı veya içerik başlığından form veri biçimini algılar.
fn detect_form_data_format(path: &Path, bytes: &[u8]) -> FormDataFormat {
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        match ext.to_ascii_lowercase().as_str() {
            "fdf" => return FormDataFormat::Fdf,
            "xfdf" => return FormDataFormat::Xfdf,
            "xml" => return FormDataFormat::Xml,
            "csv" => return FormDataFormat::Csv,
            _ => {}
        }
    }
    let trimmed = String::from_utf8_lossy(&bytes[..bytes.len().min(256)]);
    if bytes.starts_with(b"%FDF-") || bytes.starts_with(b"%PDF-") {
        FormDataFormat::Fdf
    } else if trimmed.contains("<xfdf") {
        FormDataFormat::Xfdf
    } else if trimmed.trim_start().starts_with('<') {
        FormDataFormat::Xml
    } else {
        FormDataFormat::Csv
    }
}

/// FDF, XFDF, XML veya CSV dosyasından form değerlerini içe aktarır, görünümleri yeniler
/// ve bağımlı hesaplama/doğrulama kurallarını çalıştırır.
pub fn import_form_data(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
    input_path: &Path,
    explicit_format: Option<FormDataFormat>,
) -> Result<FormImportReport, FormError> {
    let bytes = std::fs::read(input_path)?;
    let format = explicit_format.unwrap_or_else(|| detect_form_data_format(input_path, &bytes));
    let pairs = match format {
        FormDataFormat::Xfdf => parse_xfdf_pairs(&bytes)?,
        FormDataFormat::Fdf => parse_fdf_pairs(&bytes)?,
        FormDataFormat::Xml => parse_xml_pairs(&bytes)?,
        FormDataFormat::Csv => parse_csv_pairs(&bytes)?,
    };

    let mut warnings_tr = Vec::new();
    if pairs.is_empty() {
        warnings_tr.push("İçe aktarılacak form alanı verisi bulunamadı.".to_string());
    }

    let (fields_imported, unmatched_names) =
        session.apply_mutation_with("Form Verisi İçe Aktar", |tx| {
            let mut imported = 0u32;
            let mut unmatched = Vec::new();

            for (raw_name, raw_val) in &pairs {
                let name = normalize_nfc(raw_name.trim());
                if name.is_empty() {
                    continue;
                }
                let lower = to_lowercase_tr(&name);
                if lower.contains("imza") || lower.contains("signature") {
                    continue;
                }
                let val = normalize_nfc(raw_val);
                let matched = apply_field_value_in_tx(tx, font_registry, &name, &val)?;
                if matched {
                    imported += 1;
                } else if !unmatched.contains(&name) {
                    unmatched.push(name);
                }
            }

            let recalc = recalculate_and_validate_in_tx(tx, font_registry)?;
            Ok::<_, FormError>((imported, (unmatched, recalc.js_warnings_tr)))
        })?;

    let (unmatched_names, js_warnings) = unmatched_names;
    warnings_tr.extend(js_warnings);

    Ok(FormImportReport {
        format,
        fields_imported,
        fields_unmatched: unmatched_names.len() as u32,
        unmatched_names,
        warnings_tr,
    })
}

fn strip_utf8_bom(bytes: &[u8]) -> &str {
    let s = std::str::from_utf8(bytes).unwrap_or("");
    s.strip_prefix('\u{FEFF}').unwrap_or(s)
}

fn parse_xfdf_pairs(bytes: &[u8]) -> Result<Vec<(String, String)>, FormError> {
    let text = strip_utf8_bom(bytes);
    if text.is_empty() {
        return Err(FormError::Parse("XFDF içeriği geçerli UTF-8 değil veya boş.".into()));
    }
    let root = parse_xml(text)?;
    let mut pairs = Vec::new();

    if let Some(fields_node) = root.descendants_named("fields").into_iter().next() {
        for field in fields_node.children_named("field") {
            collect_xfdf_field_recursive(field, "", &mut pairs);
        }
    } else {
        for field in root.descendants_named("field") {
            collect_xfdf_field_recursive(field, "", &mut pairs);
        }
    }
    Ok(pairs)
}

fn collect_xfdf_field_recursive(
    node: &XmlNode,
    prefix: &str,
    out: &mut Vec<(String, String)>,
) {
    let local = node.attr("name").unwrap_or("").trim();
    if local.is_empty() {
        return;
    }
    let full_name = if prefix.is_empty() {
        normalize_nfc(local)
    } else {
        normalize_nfc(&format!("{prefix}.{local}"))
    };

    let child_fields = node.children_named("field");
    if child_fields.is_empty() {
        let values = node.children_named("value");
        if let Some(first) = values.first() {
            out.push((full_name, normalize_nfc(&first.collect_text())));
        } else {
            out.push((full_name, String::new()));
        }
    } else {
        for cf in child_fields {
            collect_xfdf_field_recursive(cf, &full_name, out);
        }
    }
}

fn parse_xml_pairs(bytes: &[u8]) -> Result<Vec<(String, String)>, FormError> {
    let text = strip_utf8_bom(bytes);
    if text.is_empty() {
        return Err(FormError::Parse("XML içeriği geçerli UTF-8 değil veya boş.".into()));
    }
    let root = parse_xml(text)?;

    // 1) Yerel OdakPDF biçimi: <alan ad="..."><deger>...</deger></alan>
    let tr_nodes = root.descendants_named("alan");
    if !tr_nodes.is_empty() {
        let mut pairs = Vec::new();
        for node in tr_nodes {
            let name = node
                .attr("ad")
                .or_else(|| node.attr("name"))
                .unwrap_or("")
                .trim();
            if name.is_empty() {
                continue;
            }
            let val = node
                .child("deger")
                .or_else(|| node.child("value"))
                .map(|c| c.collect_text())
                .unwrap_or_else(|| node.collect_text());
            pairs.push((normalize_nfc(name), normalize_nfc(&val)));
        }
        return Ok(pairs);
    }

    // 2) Genel <field name="..."><value>...</value></field>
    let field_nodes = root.descendants_named("field");
    if !field_nodes.is_empty() {
        let mut pairs = Vec::new();
        for node in field_nodes {
            if let Some(name) = node.attr("name") {
                let val = node
                    .child("value")
                    .map(|c| c.collect_text())
                    .unwrap_or_else(|| node.collect_text());
                pairs.push((normalize_nfc(name), normalize_nfc(&val)));
            }
        }
        return Ok(pairs);
    }

    // 3) Düz etiket-değer biçimi: <Form><AdSoyad>Ahmet</AdSoyad></Form>
    let mut pairs = Vec::new();
    for ch in root.element_children() {
        if ch.element_children().is_empty() {
            pairs.push((normalize_nfc(ch.local_name()), normalize_nfc(&ch.collect_text())));
        }
    }
    Ok(pairs)
}

fn parse_fdf_pairs(bytes: &[u8]) -> Result<Vec<(String, String)>, FormError> {
    let mut normalized = bytes.to_vec();
    if normalized.starts_with(b"%FDF-") {
        normalized[..5].copy_from_slice(b"%PDF-");
    }

    if let Ok(doc) = Document::load_mem(&normalized) {
        if let Ok(root_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) {
            if let Ok(root_dict) = doc.get_dictionary(root_id) {
                if let Ok(fdf_obj) = root_dict.get(b"FDF") {
                    let fdf_dict = match fdf_obj {
                        Object::Reference(id) => doc.get_dictionary(*id).ok(),
                        Object::Dictionary(d) => Some(d),
                        _ => None,
                    };
                    if let Some(fdf) = fdf_dict {
                        let mut out = Vec::new();
                        if let Ok(fields_obj) = fdf.get(b"Fields") {
                            collect_fdf_fields_from_doc(&doc, fields_obj, "", &mut out);
                        }
                        if !out.is_empty() {
                            return Ok(out);
                        }
                    }
                }
            }
        }
    }

    // Xref'siz minimal Adobe/harici FDF'ler için doğrudan Cos tarayıcı yedeği
    parse_fdf_cos_fallback(bytes)
}

fn collect_fdf_fields_from_doc(
    doc: &Document,
    fields_obj: &Object,
    prefix: &str,
    out: &mut Vec<(String, String)>,
) {
    let arr = match fields_obj {
        Object::Reference(id) => doc.get_object(*id).and_then(|o| o.as_array()).ok(),
        Object::Array(a) => Some(a),
        _ => None,
    };
    let Some(items) = arr else {
        return;
    };

    for item in items {
        let dict = match item {
            Object::Reference(id) => doc.get_dictionary(*id).ok(),
            Object::Dictionary(d) => Some(d),
            _ => None,
        };
        let Some(d) = dict else {
            continue;
        };
        let local_name = d.get(b"T").ok().and_then(object_to_text).unwrap_or_default();
        let full_name = if prefix.is_empty() {
            normalize_nfc(local_name.trim())
        } else if local_name.trim().is_empty() {
            prefix.to_string()
        } else {
            normalize_nfc(&format!("{prefix}.{}", local_name.trim()))
        };

        if let Ok(kids) = d.get(b"Kids") {
            collect_fdf_fields_from_doc(doc, kids, &full_name, out);
        }
        if !full_name.is_empty() {
            if let Ok(v_obj) = d.get(b"V") {
                if let Some(v_txt) = object_to_text(v_obj) {
                    out.push((full_name, normalize_nfc(&v_txt)));
                }
            }
        }
    }
}

fn parse_fdf_cos_fallback(bytes: &[u8]) -> Result<Vec<(String, String)>, FormError> {
    let mut pairs = Vec::new();
    let mut i = 0usize;
    let len = bytes.len();

    while i + 1 < len {
        if bytes[i] == b'<' && bytes[i + 1] == b'<' {
            let start = i;
            let mut depth = 0usize;
            while i + 1 < len {
                if bytes[i] == b'<' && bytes[i + 1] == b'<' {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'>' && bytes[i + 1] == b'>' {
                    depth = depth.saturating_sub(1);
                    i += 2;
                    if depth == 0 {
                        let slice = &bytes[start..i];
                        if let (Some(t), Some(v)) = (
                            extract_fdf_tag_value(slice, b"/T"),
                            extract_fdf_tag_value(slice, b"/V"),
                        ) {
                            pairs.push((normalize_nfc(&t), normalize_nfc(&v)));
                        }
                        break;
                    }
                } else {
                    i += 1;
                }
            }
        } else {
            i += 1;
        }
    }

    if pairs.is_empty() {
        return Err(FormError::Parse(
            "FDF dosyası geçerli form alanı verisi içermiyor.".into(),
        ));
    }
    Ok(pairs)
}

fn extract_fdf_tag_value(slice: &[u8], tag: &[u8]) -> Option<String> {
    let pos = slice.windows(tag.len()).position(|w| w == tag)?;
    let mut idx = pos + tag.len();
    while idx < slice.len() && slice[idx].is_ascii_whitespace() {
        idx += 1;
    }
    if idx >= slice.len() {
        return None;
    }
    if slice[idx] == b'(' {
        idx += 1;
        let mut raw = Vec::new();
        let mut paren_depth = 1usize;
        while idx < slice.len() && paren_depth > 0 {
            let b = slice[idx];
            if b == b'\\' && idx + 1 < slice.len() {
                let next = slice[idx + 1];
                match next {
                    b'n' => raw.push(b'\n'),
                    b'r' => raw.push(b'\r'),
                    b't' => raw.push(b'\t'),
                    _ => raw.push(next),
                }
                idx += 2;
                continue;
            }
            if b == b'(' {
                paren_depth += 1;
            } else if b == b')' {
                paren_depth -= 1;
                if paren_depth == 0 {
                    break;
                }
            }
            raw.push(b);
            idx += 1;
        }
        if raw.starts_with(&[0xFE, 0xFF]) {
            let units: Vec<u16> = raw[2..]
                .as_chunks::<2>().0.iter()
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            return Some(String::from_utf16_lossy(&units));
        }
        return Some(String::from_utf8_lossy(&raw).into_owned());
    }
    if slice[idx] == b'/' {
        idx += 1;
        let start = idx;
        while idx < slice.len()
            && !slice[idx].is_ascii_whitespace()
            && !matches!(slice[idx], b'/' | b'>' | b']')
        {
            idx += 1;
        }
        return Some(String::from_utf8_lossy(&slice[start..idx]).into_owned());
    }
    None
}

fn detect_csv_delimiter(first_line: &str) -> char {
    let mut in_quotes = false;
    let mut semis = 0usize;
    let mut commas = 0usize;
    for ch in first_line.chars() {
        if ch == '"' {
            in_quotes = !in_quotes;
        } else if !in_quotes {
            if ch == ';' {
                semis += 1;
            } else if ch == ',' {
                commas += 1;
            }
        }
    }
    if semis >= commas && semis > 0 {
        ';'
    } else if commas > 0 {
        ','
    } else {
        ';'
    }
}

fn parse_csv_rows(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut cur_row = Vec::new();
    let mut cur_cell = String::new();
    let mut in_quotes = false;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;

    while i < chars.len() {
        let ch = chars[i];
        if in_quotes {
            if ch == '"' {
                if i + 1 < chars.len() && chars[i + 1] == '"' {
                    cur_cell.push('"');
                    i += 2;
                    continue;
                }
                in_quotes = false;
            } else {
                cur_cell.push(ch);
            }
        } else if ch == '"' {
            in_quotes = true;
        } else if ch == delimiter {
            cur_row.push(std::mem::take(&mut cur_cell));
        } else if ch == '\r' || ch == '\n' {
            if ch == '\r' && i + 1 < chars.len() && chars[i + 1] == '\n' {
                i += 1;
            }
            cur_row.push(std::mem::take(&mut cur_cell));
            if !(cur_row.len() == 1 && cur_row[0].trim().is_empty()) {
                rows.push(std::mem::take(&mut cur_row));
            } else {
                cur_row.clear();
            }
        } else {
            cur_cell.push(ch);
        }
        i += 1;
    }

    if !cur_cell.is_empty() || !cur_row.is_empty() {
        cur_row.push(cur_cell);
        rows.push(cur_row);
    }
    rows
}

fn parse_csv_pairs(bytes: &[u8]) -> Result<Vec<(String, String)>, FormError> {
    let text = strip_utf8_bom(bytes);
    let first_line = text.lines().next().unwrap_or("");
    let delimiter = detect_csv_delimiter(first_line);
    let rows = parse_csv_rows(text, delimiter);
    if rows.is_empty() {
        return Ok(Vec::new());
    }

    // 2 sütunlu dikey anahtar/değer CSV biçimi algılama ("Alan Adı;Değer" veya başlık + çok satır)
    if rows[0].len() == 2 && rows.len() > 2 {
        let h0 = to_lowercase_tr(rows[0][0].trim());
        let start = if h0.contains("alan") || h0 == "field" || h0 == "name" || h0 == "ad" {
            1
        } else {
            0
        };
        let mut out = Vec::new();
        for r in &rows[start..] {
            if let (Some(k), Some(v)) = (r.first(), r.get(1)) {
                out.push((normalize_nfc(k.trim()), normalize_nfc(v)));
            }
        }
        return Ok(out);
    }

    if rows.len() == 2
        && rows[0].len() == 2
        && (equals_ignore_case_tr(rows[0][0].trim(), "alan adı")
            || equals_ignore_case_tr(rows[0][0].trim(), "field")
            || equals_ignore_case_tr(rows[0][0].trim(), "name"))
    {
        return Ok(vec![(
            normalize_nfc(rows[1][0].trim()),
            normalize_nfc(&rows[1][1]),
        )]);
    }

    // Geniş tablo CSV: 1. satır başlıklar (alan adları), 2. satır değerler
    if rows.len() >= 2 {
        let headers = &rows[0];
        let values = &rows[1];
        let mut out = Vec::new();
        for (idx, h) in headers.iter().enumerate() {
            let name = normalize_nfc(h.trim());
            if name.is_empty() || equals_ignore_case_tr(&name, "kaynak dosya") {
                continue;
            }
            let val = values.get(idx).cloned().unwrap_or_default();
            out.push((name, normalize_nfc(&val)));
        }
        return Ok(out);
    }

    Err(FormError::Parse(
        "CSV dosyasında en az başlık ve veri satırı bulunmalıdır.".into(),
    ))
}

/// Birden çok doldurulmuş PDF formundan verileri çıkarıp tek bir `.xlsx` veya `.csv` tabloda birleştirir.
pub fn aggregate_forms_to_spreadsheet(
    input_paths: &[PathBuf],
    output_path: &Path,
    options: &FormAggregateOptions,
) -> Result<FormAggregationReport, FormError> {
    if input_paths.is_empty() {
        return Err(FormError::InvalidInput(
            "Birleştirilecek en az bir PDF form dosyası seçilmelidir.".into(),
        ));
    }

    let mut canonical_cols: Vec<String> = Vec::new();
    let mut col_lookup: HashMap<String, usize> = HashMap::new();
    let mut extracted_forms: Vec<(String, Vec<(usize, String)>)> = Vec::new();
    let mut files_processed = 0u32;
    let mut files_skipped = 0u32;
    let mut warnings_tr = Vec::new();

    for path in input_paths {
        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("belge.pdf")
            .to_string();
        match PdfSession::open(path) {
            Ok(session) => {
                let pairs = collect_unique_field_values(&session.doc);
                if pairs.is_empty() {
                    warnings_tr.push(format!(
                        "'{filename}' dosyasında etkileşimli form alanı bulunamadı."
                    ));
                }
                let mut row_entries = Vec::with_capacity(pairs.len());
                for (name, val) in pairs {
                    let key = to_lowercase_tr(name.trim());
                    let col_idx = if let Some(&idx) = col_lookup.get(&key) {
                        idx
                    } else {
                        let idx = canonical_cols.len();
                        canonical_cols.push(name);
                        col_lookup.insert(key, idx);
                        idx
                    };
                    row_entries.push((col_idx, val));
                }
                extracted_forms.push((filename, row_entries));
                files_processed += 1;
            }
            Err(e) => {
                files_skipped += 1;
                warnings_tr.push(format!("'{filename}' okunamadı ve atlandı: {e}"));
            }
        }
    }

    if files_processed == 0 {
        return Err(FormError::Parse(
            "Seçilen PDF dosyalarının hiçbiri geçerli bir form olarak okunamadı.".into(),
        ));
    }

    let mut headers = Vec::new();
    if options.include_source_filename {
        headers.push("Kaynak Dosya".to_string());
    }
    headers.extend(canonical_cols.clone());

    let col_count = canonical_cols.len();
    let mut data_rows: Vec<Vec<String>> = Vec::with_capacity(extracted_forms.len());
    for (filename, entries) in extracted_forms {
        let mut cells = vec![String::new(); col_count];
        let mut filled: HashSet<usize> = HashSet::new();
        for (idx, val) in entries {
            if idx < cells.len() && filled.insert(idx) {
                cells[idx] = val;
            }
        }
        let mut row = Vec::with_capacity(headers.len());
        if options.include_source_filename {
            row.push(filename);
        }
        row.extend(cells);
        data_rows.push(row);
    }

    let bytes = match options.format {
        FormAggregateFormat::Csv => {
            utf8_csv_with_bom(&headers, &data_rows, options.csv_delimiter)
        }
        FormAggregateFormat::Xlsx => {
            build_aggregated_xlsx_bytes(&headers, &data_rows, options.parse_turkish_numbers)?
        }
    };

    ensure_parent_dir(output_path)?;
    std::fs::write(output_path, &bytes)?;

    Ok(FormAggregationReport {
        files_processed,
        files_skipped,
        columns_count: headers.len() as u32,
        rows_exported: data_rows.len() as u32,
        bytes_written: bytes.len() as u64,
        output_path: output_path.to_string_lossy().into_owned(),
        warnings_tr,
    })
}

fn col_index_to_letters(mut idx: usize) -> String {
    let mut chars = Vec::new();
    loop {
        let rem = idx % 26;
        chars.push((b'A' + rem as u8) as char);
        if idx < 26 {
            break;
        }
        idx = idx / 26 - 1;
    }
    chars.into_iter().rev().collect()
}

fn try_parse_spreadsheet_number_tr(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 24 {
        return None;
    }
    // Başında sıfır olan kimlik/posta kodlarını ve 11+ haneli tam sayıları (T.C. Kimlik vb.) metin olarak koru
    if trimmed.starts_with('0')
        && !trimmed.starts_with("0,")
        && !trimmed.starts_with("0.")
        && trimmed.len() > 1
    {
        return None;
    }
    if trimmed.chars().all(|c| c.is_ascii_digit()) && trimmed.len() >= 10 {
        return None;
    }
    // GG.AA.YYYY tarihlerini sayıya çevirme
    let dot_parts: Vec<&str> = trimmed.split('.').collect();
    if dot_parts.len() == 3
        && dot_parts[0].len() <= 2
        && dot_parts[1].len() <= 2
        && dot_parts[2].len() == 4
        && dot_parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let clean = trimmed.replace(['₺', ' '], "");
    let allowed = clean
        .chars()
        .all(|c| c.is_ascii_digit() || c == ',' || c == '.' || c == '-' || c == '+');
    if !allowed {
        return None;
    }
    parse_number_tr(&clean).ok().filter(|v| v.is_finite())
}

fn build_aggregated_xlsx_bytes(
    headers: &[String],
    rows: &[Vec<String>],
    parse_turkish_numbers: bool,
) -> Result<Vec<u8>, FormError> {
    let max_cols = headers.len().max(1);
    let mut col_widths = vec![14.0f32; max_cols];
    for (ci, h) in headers.iter().enumerate() {
        let w = (h.chars().count() as f32 + 5.0).clamp(12.0, 56.0);
        col_widths[ci] = col_widths[ci].max(w);
    }
    for row in rows {
        for (ci, cell) in row.iter().enumerate() {
            if ci < col_widths.len() {
                let w = (cell.chars().count() as f32 + 4.0).clamp(12.0, 56.0);
                col_widths[ci] = col_widths[ci].max(w);
            }
        }
    }

    let mut shared_strings: Vec<String> = Vec::new();
    let mut ss_index: HashMap<String, usize> = HashMap::new();
    let mut intern = |txt: &str| -> usize {
        let clean: String = txt
            .chars()
            .filter(|&c| matches!(c, '\t' | '\n' | '\r') || !c.is_control())
            .collect();
        if let Some(&idx) = ss_index.get(&clean) {
            return idx;
        }
        let idx = shared_strings.len();
        shared_strings.push(clean.clone());
        ss_index.insert(clean, idx);
        idx
    };

    let mut rows_xml = String::new();
    // 1. Satır: Başlıklar
    rows_xml.push_str("<row r=\"1\">");
    for (ci, h) in headers.iter().enumerate() {
        let col_ref = format!("{}1", col_index_to_letters(ci));
        let idx = intern(h);
        rows_xml.push_str(&format!(
            "<c r=\"{col_ref}\" s=\"1\" t=\"s\"><v>{idx}</v></c>"
        ));
    }
    rows_xml.push_str("</row>\n");

    // Veri satırları
    for (ri, row) in rows.iter().enumerate() {
        let r_num = ri + 2;
        rows_xml.push_str(&format!("<row r=\"{r_num}\">"));
        for (ci, cell_val) in row.iter().enumerate() {
            let col_ref = format!("{}{}", col_index_to_letters(ci), r_num);
            let trimmed = cell_val.trim();
            if parse_turkish_numbers {
                if let Some(num) = try_parse_spreadsheet_number_tr(trimmed) {
                    rows_xml.push_str(&format!(
                        "<c r=\"{col_ref}\" s=\"0\" t=\"n\"><v>{num}</v></c>"
                    ));
                    continue;
                }
            }
            let idx = intern(trimmed);
            rows_xml.push_str(&format!(
                "<c r=\"{col_ref}\" s=\"0\" t=\"s\"><v>{idx}</v></c>"
            ));
        }
        rows_xml.push_str("</row>\n");
    }

    let mut cols_xml = String::from("<cols>");
    for (ci, w) in col_widths.iter().enumerate() {
        let col_num = ci + 1;
        cols_xml.push_str(&format!(
            "<col min=\"{col_num}\" max=\"{col_num}\" width=\"{w:.1}\" customWidth=\"1\"/>"
        ));
    }
    cols_xml.push_str("</cols>");

    let sheet_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\n\
         {cols_xml}\n<sheetData>\n{rows_xml}</sheetData>\n</worksheet>\n"
    );

    let mut ss_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <sst xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" count=\"{}\" uniqueCount=\"{}\">\n",
        shared_strings.len(),
        shared_strings.len()
    );
    for s in &shared_strings {
        ss_xml.push_str("<si><t xml:space=\"preserve\">");
        ss_xml.push_str(&xml_escape_text(s));
        ss_xml.push_str("</t></si>\n");
    }
    ss_xml.push_str("</sst>\n");

    let content_types = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n\
        <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n\
        <Default Extension=\"xml\" ContentType=\"application/xml\"/>\n\
        <Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\n\
        <Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>\n\
        <Override PartName=\"/xl/sharedStrings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml\"/>\n\
        <Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\n\
        </Types>\n";

    let root_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n\
        <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\n\
        </Relationships>\n";

    let workbook_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\n\
        <sheets>\n<sheet name=\"Form Verileri\" sheetId=\"1\" r:id=\"rIdSheet1\"/>\n</sheets>\n</workbook>\n";

    let workbook_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n\
        <Relationship Id=\"rIdStyles\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\n\
        <Relationship Id=\"rIdStrings\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings\" Target=\"sharedStrings.xml\"/>\n\
        <Relationship Id=\"rIdSheet1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/>\n\
        </Relationships>\n";

    let styles_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\n\
        <fonts count=\"2\">\
        <font><sz val=\"11\"/><name val=\"Liberation Sans\"/></font>\
        <font><b/><sz val=\"11\"/><color rgb=\"FF0F172A\"/><name val=\"Liberation Sans\"/></font>\
        </fonts>\n\
        <fills count=\"3\">\
        <fill><patternFill patternType=\"none\"/></fill>\
        <fill><patternFill patternType=\"gray125\"/></fill>\
        <fill><patternFill patternType=\"solid\"><fgColor rgb=\"FFE2E8F0\"/></patternFill></fill>\
        </fills>\n\
        <borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders>\n\
        <cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\n\
        <cellXfs count=\"2\">\
        <xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>\
        <xf numFmtId=\"0\" fontId=\"1\" fillId=\"2\" borderId=\"0\" xfId=\"0\" applyFont=\"1\" applyFill=\"1\"/>\
        </cellXfs>\n\
        </styleSheet>\n";

    let mut zip = ZipWriter::new();
    zip.add_utf8_text("[Content_Types].xml", content_types)?;
    zip.add_utf8_text("_rels/.rels", root_rels)?;
    zip.add_utf8_text("xl/workbook.xml", workbook_xml)?;
    zip.add_utf8_text("xl/_rels/workbook.xml.rels", workbook_rels)?;
    zip.add_utf8_text("xl/styles.xml", styles_xml)?;
    zip.add_utf8_text("xl/sharedStrings.xml", &ss_xml)?;
    zip.add_utf8_text("xl/worksheets/sheet1.xml", &sheet_xml)?;
    Ok(zip.finish()?)
}
