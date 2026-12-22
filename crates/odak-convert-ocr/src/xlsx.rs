use std::collections::HashMap;
use std::path::Path;

use lopdf::Document;
use odak_fonts::FontRegistry;
use odak_tr_locale::{normalize_nfc, parse_number_tr};
use serde::{Deserialize, Serialize};

use crate::error::ConvertOcrError;
use crate::layout::{extract_page_layout, parse_page_range_spec, LayoutBlock};
use crate::office_bridge::ConversionReport;
use crate::pdf_builder::{
    render_rich_document_to_session, RichBlock, RichDocument, RichRun, RichTableCell,
};
use crate::xml_util::{parse_xml, sanitize_xml_text, xml_escape_attr, xml_escape_text};
use crate::zip_io::{ZipArchive, ZipWriter};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum XlsxSheetMode {
    #[default]
    OneSheetPerPage,
    SingleCombinedSheet,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XlsxExportOptions {
    pub page_range: Option<String>,
    pub sheet_mode: XlsxSheetMode,
    pub parse_turkish_numbers: bool,
}

impl Default for XlsxExportOptions {
    fn default() -> Self {
        Self {
            page_range: None,
            sheet_mode: XlsxSheetMode::OneSheetPerPage,
            parse_turkish_numbers: true,
        }
    }
}

struct SheetData {
    name: String,
    rows: Vec<(bool, Vec<String>)>,
}

/// PDF belgesindeki tablo ve sütunlu metin verilerini yerel Excel (`.xlsx`) çalışma kitabına dönüştürür.
pub fn pdf_to_xlsx(
    doc: &Document,
    output_path: &Path,
    options: &XlsxExportOptions,
) -> Result<ConversionReport, ConvertOcrError> {
    let total_pages = doc.get_pages().len() as u32;
    let pages = parse_page_range_spec(options.page_range.as_deref(), total_pages)?;

    let mut sheets: Vec<SheetData> = Vec::new();
    let mut combined_rows: Vec<(bool, Vec<String>)> = Vec::new();
    let mut items_exported = 0usize;

    for &page_num in &pages {
        let layout = extract_page_layout(doc, page_num, true, false)?;
        let mut page_rows: Vec<(bool, Vec<String>)> = Vec::new();
        let mut table_top_ys: Vec<f32> = layout.tables.iter().map(|t| t.bbox[3]).collect();
        table_top_ys.sort_by(|a, b| b.total_cmp(a));
        let mut emitted_tables = vec![false; layout.tables.len()];

        for block in &layout.blocks {
            match block {
                LayoutBlock::Table(t) => {
                    for (ti, cand) in layout.tables.iter().enumerate() {
                        if !emitted_tables[ti] && cand.bbox == t.bbox {
                            emitted_tables[ti] = true;
                            for (ri, r) in cand.rows.iter().enumerate() {
                                page_rows.push((ri == 0 && cand.has_header, r.clone()));
                                items_exported += 1;
                            }
                            break;
                        }
                    }
                }
                LayoutBlock::Heading { text, .. } => {
                    page_rows.push((true, vec![text.clone()]));
                    items_exported += 1;
                }
                LayoutBlock::Paragraph { text, .. } | LayoutBlock::ListItem { text, .. } => {
                    if !text.trim().is_empty() {
                        page_rows.push((false, vec![text.clone()]));
                        items_exported += 1;
                    }
                }
                LayoutBlock::Image(_) => {}
            }
        }

        match options.sheet_mode {
            XlsxSheetMode::OneSheetPerPage => {
                if page_rows.is_empty() {
                    page_rows.push((false, vec![String::new()]));
                }
                sheets.push(SheetData {
                    name: sanitize_sheet_name(&format!("Sayfa {page_num}")),
                    rows: page_rows,
                });
            }
            XlsxSheetMode::SingleCombinedSheet => {
                if !combined_rows.is_empty() {
                    combined_rows.push((true, vec![format!("— Sayfa {page_num} —")]));
                }
                combined_rows.extend(page_rows);
            }
        }
    }

    if options.sheet_mode == XlsxSheetMode::SingleCombinedSheet {
        if combined_rows.is_empty() {
            combined_rows.push((false, vec![String::new()]));
        }
        sheets.push(SheetData {
            name: "Belge Verisi".to_string(),
            rows: combined_rows,
        });
    }

    let mut shared_strings: Vec<String> = Vec::new();
    let mut ss_index: HashMap<String, usize> = HashMap::new();
    let mut intern = |txt: &str| -> usize {
        let clean = sanitize_xml_text(txt);
        if let Some(&idx) = ss_index.get(&clean) {
            return idx;
        }
        let idx = shared_strings.len();
        shared_strings.push(clean.clone());
        ss_index.insert(clean, idx);
        idx
    };

    let mut worksheet_xmls: Vec<String> = Vec::with_capacity(sheets.len());
    for sheet in &sheets {
        let max_cols = sheet.rows.iter().map(|(_, r)| r.len()).max().unwrap_or(1).max(1);
        let mut col_widths = vec![14.0f32; max_cols];
        for (_, r) in &sheet.rows {
            for (ci, val) in r.iter().enumerate() {
                let w = (val.chars().count() as f32 + 4.0).clamp(10.0, 56.0);
                if w > col_widths[ci] {
                    col_widths[ci] = w;
                }
            }
        }

        let mut rows_xml = String::new();
        for (ri, (is_hdr, row)) in sheet.rows.iter().enumerate() {
            let r_num = ri + 1;
            rows_xml.push_str(&format!("<row r=\"{r_num}\">"));
            for (ci, cell_val) in row.iter().enumerate() {
                let col_ref = format!("{}{}", col_index_to_letters(ci), r_num);
                let trimmed = cell_val.trim();
                let style_idx = if *is_hdr { 1 } else { 0 };

                if options.parse_turkish_numbers {
                    if let Some(num) = try_parse_strict_turkish_number(trimmed) {
                        rows_xml.push_str(&format!(
                            "<c r=\"{col_ref}\" s=\"{style_idx}\" t=\"n\"><v>{num}</v></c>"
                        ));
                        continue;
                    }
                }

                let idx = intern(trimmed);
                rows_xml.push_str(&format!(
                    "<c r=\"{col_ref}\" s=\"{style_idx}\" t=\"s\"><v>{idx}</v></c>"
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
        worksheet_xmls.push(sheet_xml);
    }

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

    let mut ct_overrides = String::new();
    let mut wb_sheets = String::new();
    let mut wb_rels = String::new();
    for (idx, sheet) in sheets.iter().enumerate() {
        let num = idx + 1;
        let rid = format!("rIdSheet{num}");
        ct_overrides.push_str(&format!(
            "<Override PartName=\"/xl/worksheets/sheet{num}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\n"
        ));
        wb_sheets.push_str(&format!(
            "<sheet name=\"{}\" sheetId=\"{num}\" r:id=\"{rid}\"/>\n",
            xml_escape_attr(&sheet.name)
        ));
        wb_rels.push_str(&format!(
            "<Relationship Id=\"{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{num}.xml\"/>\n"
        ));
    }

    let content_types = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n\
        <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n\
        <Default Extension=\"xml\" ContentType=\"application/xml\"/>\n\
        <Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\n\
        <Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>\n\
        <Override PartName=\"/xl/sharedStrings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml\"/>\n\
        {ct_overrides}</Types>\n"
    );

    let root_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n\
        <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\n\
        </Relationships>\n";

    let workbook_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\n\
        <sheets>\n{wb_sheets}</sheets>\n</workbook>\n"
    );

    let workbook_rels = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n\
        <Relationship Id=\"rIdStyles\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\n\
        <Relationship Id=\"rIdStrings\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings\" Target=\"sharedStrings.xml\"/>\n\
        {wb_rels}</Relationships>\n"
    );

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
    zip.add_utf8_text("[Content_Types].xml", &content_types)?;
    zip.add_utf8_text("_rels/.rels", root_rels)?;
    zip.add_utf8_text("xl/workbook.xml", &workbook_xml)?;
    zip.add_utf8_text("xl/_rels/workbook.xml.rels", &workbook_rels)?;
    zip.add_utf8_text("xl/styles.xml", styles_xml)?;
    zip.add_utf8_text("xl/sharedStrings.xml", &ss_xml)?;
    for (idx, sxml) in worksheet_xmls.iter().enumerate() {
        zip.add_utf8_text(&format!("xl/worksheets/sheet{}.xml", idx + 1), sxml)?;
    }

    let bytes = zip.finish()?;
    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(output_path, &bytes)?;

    Ok(ConversionReport {
        output_path: Some(output_path.to_string_lossy().into_owned()),
        format_label: "Excel (.xlsx)".to_string(),
        pages_processed: pages.len() as u32,
        items_exported,
        bytes_written: bytes.len(),
        engine_used: "OdakPDF Yerleşik OOXML Motoru".to_string(),
        warnings: Vec::new(),
    })
}

/// Yerel Excel (`.xlsx`) çalışma kitabını tablo düzeni ve Türkçe UTF-8 metinle `PdfSession`'a dönüştürür.
pub fn xlsx_to_pdf_session(
    input_path: &Path,
    registry: &FontRegistry,
) -> Result<odak_core::PdfSession, ConvertOcrError> {
    let bytes = std::fs::read(input_path)?;
    let archive = ZipArchive::from_bytes(&bytes)?;

    let mut shared_strings: Vec<String> = Vec::new();
    if let Ok(ss_xml) = archive.get_utf8("xl/sharedStrings.xml") {
        let ss_root = parse_xml(&ss_xml)?;
        for si in ss_root.children_named("si") {
            let mut s = String::new();
            for t in si.descendants_named("t") {
                s.push_str(&t.collect_text());
            }
            shared_strings.push(normalize_nfc(&s));
        }
    }

    let mut rel_map: HashMap<String, String> = HashMap::new();
    if let Ok(rels_xml) = archive.get_utf8("xl/_rels/workbook.xml.rels") {
        if let Ok(rels_root) = parse_xml(&rels_xml) {
            for rel in rels_root.children_named("Relationship") {
                if let (Some(id), Some(target)) = (rel.attr("Id"), rel.attr("Target")) {
                    rel_map.insert(id.to_string(), target.trim_start_matches('/').to_string());
                }
            }
        }
    }

    let wb_xml = archive.get_utf8("xl/workbook.xml")?;
    let wb_root = parse_xml(&wb_xml)?;
    let mut sheet_entries: Vec<(String, String)> = Vec::new();
    for sh in wb_root.descendants_named("sheet") {
        let name = sh.attr("name").unwrap_or("Sayfa").to_string();
        if let Some(rid) = sh.attr("id") {
            if let Some(target) = rel_map.get(rid) {
                let zip_path = if target.starts_with("xl/") {
                    target.clone()
                } else {
                    format!("xl/{target}")
                };
                sheet_entries.push((name, zip_path));
            }
        }
    }
    if sheet_entries.is_empty() {
        for (i, n) in archive
            .list_names()
            .iter()
            .filter(|n| n.starts_with("xl/worksheets/sheet") && n.ends_with(".xml"))
            .enumerate()
        {
            sheet_entries.push((format!("Sayfa {}", i + 1), n.clone()));
        }
    }

    let mut max_global_cols = 1usize;
    let mut parsed_sheets: Vec<(String, Vec<Vec<RichTableCell>>)> = Vec::new();

    for (sheet_name, zip_path) in sheet_entries {
        let Ok(sxml) = archive.get_utf8(&zip_path) else {
            continue;
        };
        let Ok(sroot) = parse_xml(&sxml) else {
            continue;
        };

        let mut raw_rows: Vec<(usize, Vec<(usize, String)>)> = Vec::new();
        let mut sheet_max_col = 0usize;

        for row_el in sroot.descendants_named("row") {
            let mut row_cells: Vec<(usize, String)> = Vec::new();
            for c_el in row_el.children_named("c") {
                let c_ref = c_el.attr("r").unwrap_or("");
                let col_idx = parse_col_from_cell_ref(c_ref).unwrap_or(row_cells.len());
                let c_type = c_el.attr("t").unwrap_or("n");

                let val = match c_type {
                    "s" => c_el
                        .child("v")
                        .map(|v| v.collect_text())
                        .and_then(|s| s.trim().parse::<usize>().ok())
                        .and_then(|idx| shared_strings.get(idx).cloned())
                        .unwrap_or_default(),
                    "inlineStr" => c_el
                        .child("is")
                        .map(|is_el| {
                            is_el
                                .descendants_named("t")
                                .into_iter()
                                .map(|t| t.collect_text())
                                .collect::<String>()
                        })
                        .unwrap_or_default(),
                    "b" => {
                        let raw = c_el.child("v").map(|v| v.collect_text()).unwrap_or_default();
                        if raw.trim() == "1" {
                            "DOĞRU".to_string()
                        } else {
                            "YANLIŞ".to_string()
                        }
                    }
                    _ => c_el.child("v").map(|v| v.collect_text()).unwrap_or_default(),
                };
                if !val.trim().is_empty() {
                    sheet_max_col = sheet_max_col.max(col_idx + 1);
                }
                row_cells.push((col_idx, normalize_nfc(&val)));
            }
            if row_cells.iter().any(|(_, v)| !v.trim().is_empty()) {
                raw_rows.push((raw_rows.len(), row_cells));
            }
        }

        if raw_rows.is_empty() {
            continue;
        }
        let ncols = sheet_max_col.max(1);
        max_global_cols = max_global_cols.max(ncols);

        let mut grid_rows = Vec::with_capacity(raw_rows.len());
        for (r_idx, (_, sparse)) in raw_rows.iter().enumerate() {
            let mut row = vec![String::new(); ncols];
            for (ci, txt) in sparse {
                if *ci < ncols {
                    row[*ci] = txt.clone();
                }
            }
            let is_hdr = r_idx == 0;
            grid_rows.push(
                row.into_iter()
                    .map(|txt| RichTableCell::from_text(txt, is_hdr))
                    .collect(),
            );
        }
        parsed_sheets.push((sheet_name, grid_rows));
    }

    let (page_w, page_h) = if max_global_cols > 6 {
        (841.89, 595.28)
    } else {
        (595.28, 841.89)
    };

    let mut blocks = Vec::new();
    for (idx, (name, rows)) in parsed_sheets.into_iter().enumerate() {
        if idx > 0 {
            blocks.push(RichBlock::PageBreak);
        }
        blocks.push(RichBlock::Heading {
            level: 2,
            runs: vec![RichRun::plain(name)],
        });
        blocks.push(RichBlock::Table { rows });
    }

    let title = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(normalize_nfc)
        .unwrap_or_else(|| "Excel Çalışma Kitabı".to_string());

    render_rich_document_to_session(
        &RichDocument {
            title,
            page_width_pt: page_w,
            page_height_pt: page_h,
            margin_x_pt: 36.0,
            margin_y_pt: 42.0,
            blocks,
        },
        registry,
    )
}

fn try_parse_strict_turkish_number(trimmed: &str) -> Option<f64> {
    if trimmed.is_empty() || trimmed.len() > 24 {
        return None;
    }
    if trimmed.starts_with('0')
        && !trimmed.starts_with("0,")
        && !trimmed.starts_with("0.")
        && trimmed.len() > 1
    {
        return None;
    }
    // GG.AA.YYYY biçimindeki tarihleri sayıya dönüştürme
    let dot_parts: Vec<&str> = trimmed.split('.').collect();
    if dot_parts.len() == 3
        && dot_parts[0].len() <= 2
        && dot_parts[1].len() <= 2
        && dot_parts[2].len() == 4
        && dot_parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let allowed = trimmed
        .chars()
        .all(|c| c.is_ascii_digit() || c == ',' || c == '.' || c == '-' || c == '+');
    if !allowed {
        return None;
    }
    parse_number_tr(trimmed).ok().filter(|v| v.is_finite())
}

fn sanitize_sheet_name(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| match c {
            '\\' | '/' | '?' | '*' | '[' | ']' | ':' => '_',
            _ => c,
        })
        .collect();
    let trimmed = clean.trim();
    let limited: String = trimmed.chars().take(31).collect();
    if limited.is_empty() {
        "Sayfa1".to_string()
    } else {
        limited
    }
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

fn parse_col_from_cell_ref(cell_ref: &str) -> Option<usize> {
    let mut col = 0usize;
    let mut found = false;
    for b in cell_ref.bytes() {
        if b.is_ascii_alphabetic() {
            found = true;
            col = col * 26 + ((b.to_ascii_uppercase() - b'A') as usize + 1);
        } else {
            break;
        }
    }
    found.then(|| col.saturating_sub(1))
}
