use std::collections::HashMap;
use std::path::Path;

use chrono::Utc;
use image::GenericImageView;
use lopdf::Document;
use odak_fonts::FontRegistry;
use odak_tr_locale::normalize_nfc;
use serde::{Deserialize, Serialize};

use crate::error::ConvertOcrError;
use crate::layout::{encode_dynamic_image_png, extract_page_layout, parse_page_range_spec, LayoutBlock};
use crate::office_bridge::ConversionReport;
use crate::pdf_builder::{
    render_rich_document_to_session, RichBlock, RichDocument, RichRun, RichTableCell, TextAlign,
};
use crate::xml_util::{parse_xml, xml_escape_text, XmlChild, XmlNode};
use crate::zip_io::{ZipArchive, ZipWriter};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocxExportOptions {
    pub page_range: Option<String>,
    pub detect_tables: bool,
    pub include_images: bool,
    pub preserve_page_breaks: bool,
}

impl Default for DocxExportOptions {
    fn default() -> Self {
        Self {
            page_range: None,
            detect_tables: true,
            include_images: true,
            preserve_page_breaks: true,
        }
    }
}

/// PDF belgesini Türkçe UTF-8 uyumlu yerel OOXML Word (`.docx`) dosyasına dönüştürür.
pub fn pdf_to_docx(
    doc: &Document,
    output_path: &Path,
    options: &DocxExportOptions,
) -> Result<ConversionReport, ConvertOcrError> {
    let total_pages = doc.get_pages().len() as u32;
    let pages = parse_page_range_spec(options.page_range.as_deref(), total_pages)?;

    let mut body_xml = String::with_capacity(16_384);
    let mut media_files: Vec<(String, String, Vec<u8>)> = Vec::new();
    let mut img_seq = 1usize;
    let mut items_exported = 0usize;

    for (idx, &page_num) in pages.iter().enumerate() {
        let layout =
            extract_page_layout(doc, page_num, options.detect_tables, options.include_images)?;

        if idx > 0 && options.preserve_page_breaks {
            body_xml.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>\n");
        }

        for block in &layout.blocks {
            match block {
                LayoutBlock::Heading { level, runs, .. } => {
                    items_exported += 1;
                    let style = if *level <= 1 { "Heading1" } else { "Heading2" };
                    body_xml.push_str("<w:p><w:pPr><w:pStyle w:val=\"");
                    body_xml.push_str(style);
                    body_xml.push_str("\"/></w:pPr>");
                    for r in runs {
                        append_w_run(&mut body_xml, &r.text, true, r.italic, r.font_size);
                    }
                    body_xml.push_str("</w:p>\n");
                }
                LayoutBlock::ListItem { runs, text, .. } => {
                    items_exported += 1;
                    body_xml.push_str(
                        "<w:p><w:pPr><w:pStyle w:val=\"ListParagraph\"/><w:ind w:left=\"420\" w:hanging=\"220\"/></w:pPr>",
                    );
                    append_w_run(&mut body_xml, "• ", true, false, 11.0);
                    if runs.is_empty() {
                        append_w_run(&mut body_xml, text, false, false, 11.0);
                    } else {
                        for r in runs {
                            let clean = r
                                .text
                                .trim_start_matches(['•', '-', '*', '–'])
                                .trim_start();
                            if !clean.is_empty() {
                                append_w_run(&mut body_xml, clean, r.bold, r.italic, r.font_size);
                            }
                        }
                    }
                    body_xml.push_str("</w:p>\n");
                }
                LayoutBlock::Paragraph { runs, text, font_size, .. } => {
                    items_exported += 1;
                    body_xml.push_str("<w:p><w:pPr><w:spacing w:after=\"120\"/></w:pPr>");
                    if runs.is_empty() {
                        append_w_run(&mut body_xml, text, false, false, *font_size);
                    } else {
                        for r in runs {
                            append_w_run(&mut body_xml, &r.text, r.bold, r.italic, r.font_size);
                        }
                    }
                    body_xml.push_str("</w:p>\n");
                }
                LayoutBlock::Table(tbl) => {
                    items_exported += 1;
                    append_w_table(&mut body_xml, tbl);
                }
                LayoutBlock::Image(im) => {
                    items_exported += 1;
                    let rid = format!("rIdImg{img_seq}");
                    let media_name = format!("media/image{img_seq}.png");
                    img_seq += 1;
                    media_files.push((rid.clone(), media_name, im.png_bytes.clone()));

                    let nat_w_pt = (im.width_px as f32) * 0.75;
                    let nat_h_pt = (im.height_px as f32) * 0.75;
                    let max_w_pt = 460.0f32;
                    let s = (max_w_pt / nat_w_pt.max(1.0)).min(1.0);
                    let cx_emu = ((nat_w_pt * s) * 12700.0).round() as i64;
                    let cy_emu = ((nat_h_pt * s) * 12700.0).round() as i64;

                    body_xml.push_str(&format!(
                        "<w:p><w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">\
                        <wp:extent cx=\"{cx_emu}\" cy=\"{cy_emu}\"/>\
                        <wp:docPr id=\"{img_seq}\" name=\"Gorsel{img_seq}\"/>\
                        <a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">\
                        <a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
                        <pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
                        <pic:nvPicPr><pic:cNvPr id=\"{img_seq}\" name=\"Gorsel{img_seq}\"/><pic:cNvPicPr/></pic:nvPicPr>\
                        <pic:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
                        <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx_emu}\" cy=\"{cy_emu}\"/></a:xfrm>\
                        <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr>\
                        </pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>\n"
                    ));
                }
            }
        }
    }

    if body_xml.is_empty() {
        body_xml.push_str("<w:p><w:r><w:t></w:t></w:r></w:p>\n");
    }

    let document_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
        xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
        xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\">\n\
        <w:body>\n{body_xml}\
        <w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\"/></w:sectPr>\n\
        </w:body></w:document>\n"
    );

    let mut rels_xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n\
        <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\n",
    );
    for (rid, media_name, _) in &media_files {
        rels_xml.push_str(&format!(
            "<Relationship Id=\"{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"{media_name}\"/>\n"
        ));
    }
    rels_xml.push_str("</Relationships>\n");

    let content_types = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n\
        <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n\
        <Default Extension=\"xml\" ContentType=\"application/xml\"/>\n\
        <Default Extension=\"png\" ContentType=\"image/png\"/>\n\
        <Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\n\
        <Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/>\n\
        <Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\n\
        </Types>\n";

    let root_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n\
        <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\n\
        <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>\n\
        </Relationships>\n";

    let styles_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\n\
        <w:docDefaults><w:rPrDefault><w:rPr>\
        <w:rFonts w:ascii=\"Liberation Sans\" w:hAnsi=\"Liberation Sans\" w:cs=\"Liberation Sans\"/>\
        <w:sz w:val=\"22\"/><w:szCs w:val=\"22\"/><w:lang w:val=\"tr-TR\" w:eastAsia=\"tr-TR\" w:bidi=\"tr-TR\"/>\
        </w:rPr></w:rPrDefault></w:docDefaults>\n\
        <w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style>\n\
        <w:style w:type=\"paragraph\" w:styleId=\"Heading1\"><w:name w:val=\"heading 1\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:outlineLvl w:val=\"0\"/><w:spacing w:before=\"200\" w:after=\"100\"/></w:pPr><w:rPr><w:b/><w:color w:val=\"1E3A8A\"/><w:sz w:val=\"36\"/></w:rPr></w:style>\n\
        <w:style w:type=\"paragraph\" w:styleId=\"Heading2\"><w:name w:val=\"heading 2\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:outlineLvl w:val=\"1\"/><w:spacing w:before=\"160\" w:after=\"80\"/></w:pPr><w:rPr><w:b/><w:color w:val=\"1E40AF\"/><w:sz w:val=\"28\"/></w:rPr></w:style>\n\
        <w:style w:type=\"paragraph\" w:styleId=\"ListParagraph\"><w:name w:val=\"List Paragraph\"/><w:basedOn w:val=\"Normal\"/></w:style>\n\
        </w:styles>\n";

    let now_iso = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let core_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" \
        xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
        xmlns:dcterms=\"http://purl.org/dc/terms/\" \
        xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\n\
        <dc:creator>OdakPDF</dc:creator>\n\
        <dcterms:created xsi:type=\"dcterms:W3CDTF\">{now_iso}</dcterms:created>\n\
        <dcterms:modified xsi:type=\"dcterms:W3CDTF\">{now_iso}</dcterms:modified>\n\
        </cp:coreProperties>\n"
    );

    let mut zip = ZipWriter::new();
    zip.add_utf8_text("[Content_Types].xml", content_types)?;
    zip.add_utf8_text("_rels/.rels", root_rels)?;
    zip.add_utf8_text("docProps/core.xml", &core_xml)?;
    zip.add_utf8_text("word/_rels/document.xml.rels", &rels_xml)?;
    zip.add_utf8_text("word/styles.xml", styles_xml)?;
    zip.add_utf8_text("word/document.xml", &document_xml)?;
    for (_, media_name, bytes) in media_files {
        zip.add_stored(&format!("word/{media_name}"), &bytes)?;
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
        format_label: "Word (.docx)".to_string(),
        pages_processed: pages.len() as u32,
        items_exported,
        bytes_written: bytes.len(),
        engine_used: "OdakPDF Yerleşik OOXML Motoru".to_string(),
        warnings: Vec::new(),
    })
}

fn append_w_run(out: &mut String, text: &str, bold: bool, italic: bool, font_size_pt: f32) {
    let clean = crate::xml_util::sanitize_xml_text(text);
    if clean.is_empty() {
        return;
    }
    let half_pts = (font_size_pt.clamp(6.0, 72.0) * 2.0).round() as i32;
    out.push_str("<w:r><w:rPr>");
    if bold {
        out.push_str("<w:b/>");
    }
    if italic {
        out.push_str("<w:i/>");
    }
    out.push_str(&format!("<w:sz w:val=\"{half_pts}\"/><w:szCs w:val=\"{half_pts}\"/></w:rPr>"));
    out.push_str("<w:t xml:space=\"preserve\">");
    out.push_str(&xml_escape_text(&clean));
    out.push_str("</w:t></w:r>");
}

fn append_w_table(out: &mut String, tbl: &crate::layout::DetectedTable) {
    out.push_str(
        "<w:tbl><w:tblPr><w:tblW w:w=\"5000\" w:type=\"pct\"/>\
        <w:tblBorders>\
        <w:top w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"94A3B8\"/>\
        <w:left w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"94A3B8\"/>\
        <w:bottom w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"94A3B8\"/>\
        <w:right w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"94A3B8\"/>\
        <w:insideH w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"CBD5E1\"/>\
        <w:insideV w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"CBD5E1\"/>\
        </w:tblBorders></w:tblPr><w:tblGrid>",
    );
    for w_pt in &tbl.col_widths_pt {
        let twips = (*w_pt * 20.0).round().max(600.0) as i32;
        out.push_str(&format!("<w:gridCol w:w=\"{twips}\"/>"));
    }
    out.push_str("</w:tblGrid>\n");

    for (r_idx, row) in tbl.rows.iter().enumerate() {
        let is_hdr = r_idx == 0 && tbl.has_header;
        out.push_str("<w:tr>");
        for cell_txt in row {
            out.push_str("<w:tc>");
            if is_hdr {
                out.push_str("<w:tcPr><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"E2E8F0\"/></w:tcPr>");
            }
            out.push_str("<w:p>");
            append_w_run(out, cell_txt, is_hdr, false, 10.0);
            out.push_str("</w:p></w:tc>");
        }
        out.push_str("</w:tr>\n");
    }
    out.push_str("</w:tbl>\n");
}

/// Yerel Word (`.docx`) belgesini Türkçe karakter, başlık, tablo ve görselleriyle `PdfSession` oturumuna çevirir.
pub fn docx_to_pdf_session(
    input_path: &Path,
    registry: &FontRegistry,
) -> Result<odak_core::PdfSession, ConvertOcrError> {
    let bytes = std::fs::read(input_path)?;
    let archive = ZipArchive::from_bytes(&bytes)?;
    let doc_xml = archive.get_utf8("word/document.xml")?;
    let root = parse_xml(&doc_xml)?;

    let mut rel_targets: HashMap<String, String> = HashMap::new();
    if let Ok(rels_xml) = archive.get_utf8("word/_rels/document.xml.rels") {
        if let Ok(rels_root) = parse_xml(&rels_xml) {
            for rel in rels_root.children_named("Relationship") {
                if let (Some(id), Some(target)) = (rel.attr("Id"), rel.attr("Target")) {
                    rel_targets.insert(id.to_string(), target.trim_start_matches('/').to_string());
                }
            }
        }
    }

    let mut heading_styles: HashMap<String, u8> = HashMap::new();
    if let Ok(styles_xml) = archive.get_utf8("word/styles.xml") {
        if let Ok(styles_root) = parse_xml(&styles_xml) {
            for st in styles_root.children_named("style") {
                if let Some(sid) = st.attr("styleId") {
                    let sname = st
                        .child("name")
                        .and_then(|n| n.attr("val"))
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let outline = st
                        .child("pPr")
                        .and_then(|p| p.child("outlineLvl"))
                        .and_then(|o| o.attr("val"))
                        .and_then(|v| v.parse::<u8>().ok());
                    if let Some(lvl) = outline {
                        heading_styles.insert(sid.to_string(), (lvl + 1).min(3));
                    } else if sname.contains("heading 1") || sname == "başlık 1" {
                        heading_styles.insert(sid.to_string(), 1);
                    } else if sname.contains("heading 2") || sname == "başlık 2" {
                        heading_styles.insert(sid.to_string(), 2);
                    } else if sname.contains("heading") || sname.contains("başlık") {
                        heading_styles.insert(sid.to_string(), 3);
                    }
                }
            }
        }
    }

    let body = root
        .child("body")
        .ok_or_else(|| ConvertOcrError::InvalidArchive("word/document.xml içinde <w:body> eksik.".into()))?;

    let mut blocks = Vec::new();
    for el in body.element_children() {
        match el.local_name() {
            "p" => parse_docx_paragraph(el, &heading_styles, &rel_targets, &archive, &mut blocks),
            "tbl" => {
                if let Some(tbl) = parse_docx_table(el) {
                    blocks.push(tbl);
                }
            }
            _ => {}
        }
    }

    let title = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(normalize_nfc)
        .unwrap_or_else(|| "Word Belgesi".to_string());

    render_rich_document_to_session(
        &RichDocument {
            title,
            blocks,
            ..RichDocument::default()
        },
        registry,
    )
}

fn parse_docx_paragraph(
    p: &XmlNode,
    heading_styles: &HashMap<String, u8>,
    rel_targets: &HashMap<String, String>,
    archive: &ZipArchive,
    blocks: &mut Vec<RichBlock>,
) {
    let p_pr = p.child("pPr");
    let style_id = p_pr
        .and_then(|pr| pr.child("pStyle"))
        .and_then(|s| s.attr("val"))
        .unwrap_or("");
    let heading_level = heading_styles.get(style_id).copied().or_else(|| {
        match style_id.to_ascii_lowercase().as_str() {
            "heading1" | "title" | "baslik1" => Some(1),
            "heading2" | "subtitle" | "baslik2" => Some(2),
            "heading3" | "baslik3" => Some(3),
            _ => None,
        }
    });
    let is_list = p_pr.and_then(|pr| pr.child("numPr")).is_some()
        || style_id.to_ascii_lowercase().contains("list");
    let page_break_before = p_pr.and_then(|pr| pr.child("pageBreakBefore")).is_some();
    if page_break_before {
        blocks.push(RichBlock::PageBreak);
    }

    let align = match p_pr
        .and_then(|pr| pr.child("jc"))
        .and_then(|jc| jc.attr("val"))
    {
        Some("center") => TextAlign::Center,
        Some("right") | Some("end") => TextAlign::Right,
        _ => TextAlign::Left,
    };

    let mut runs = Vec::new();
    let mut embedded_imgs: Vec<(Vec<u8>, u32, u32)> = Vec::new();
    let mut has_page_break = false;

    for r_node in p.descendants_named("r") {
        // Çizim/görsel referansı denetle
        for blip in r_node.descendants_named("blip") {
            if let Some(rid) = blip.attr("embed") {
                if let Some(target) = rel_targets.get(rid) {
                    let zip_path = if target.starts_with("word/") {
                        target.clone()
                    } else {
                        format!("word/{target}")
                    };
                    if let Ok(raw) = archive.get_bytes(&zip_path) {
                        if let Ok(dyn_img) = image::load_from_memory(&raw) {
                            let (w, h) = dyn_img.dimensions();
                            if let Ok(png) = encode_dynamic_image_png(&dyn_img) {
                                embedded_imgs.push((png, w, h));
                            }
                        }
                    }
                }
            }
        }

        let r_pr = r_node.child("rPr");
        let bold = r_pr
            .and_then(|pr| pr.child("b"))
            .is_some_and(|b| b.attr("val") != Some("0") && b.attr("val") != Some("false"));
        let italic = r_pr
            .and_then(|pr| pr.child("i"))
            .is_some_and(|i| i.attr("val") != Some("0") && i.attr("val") != Some("false"));
        let font_size = r_pr
            .and_then(|pr| pr.child("sz"))
            .and_then(|s| s.attr("val"))
            .and_then(|v| v.parse::<f32>().ok())
            .map(|hp| (hp / 2.0).clamp(6.0, 48.0))
            .unwrap_or(11.0);
        let color_rgb = r_pr
            .and_then(|pr| pr.child("color"))
            .and_then(|c| c.attr("val"))
            .and_then(parse_hex_rgb)
            .unwrap_or([0.07, 0.09, 0.14]);

        let mut text = String::new();
        for ch in &r_node.children {
            if let XmlChild::Element(sub) = ch {
                match sub.local_name() {
                    "t" | "delText" | "instrText" => text.push_str(&sub.collect_text()),
                    "tab" => text.push_str("  "),
                    "br" => {
                        if sub.attr("type") == Some("page") {
                            has_page_break = true;
                        } else {
                            text.push('\n');
                        }
                    }
                    _ => {}
                }
            }
        }

        if !text.is_empty() {
            runs.push(RichRun {
                text: normalize_nfc(&text),
                bold,
                italic,
                font_size,
                color_rgb,
                font_family: "Liberation Sans".to_string(),
            });
        }
    }

    if !runs.is_empty() {
        if let Some(level) = heading_level {
            blocks.push(RichBlock::Heading { level, runs });
        } else {
            blocks.push(RichBlock::Paragraph {
                runs,
                align,
                space_after_pt: 5.0,
                is_list_item: is_list,
            });
        }
    }

    for (png_bytes, width_px, height_px) in embedded_imgs {
        blocks.push(RichBlock::Image {
            png_bytes,
            width_px,
            height_px,
            max_width_pt: None,
            align,
        });
    }

    if has_page_break {
        blocks.push(RichBlock::PageBreak);
    }
}

fn parse_docx_table(tbl: &XmlNode) -> Option<RichBlock> {
    let mut rows_out = Vec::new();
    for tr in tbl.children_named("tr") {
        let mut row_cells = Vec::new();
        let is_first_row = rows_out.is_empty();
        for tc in tr.children_named("tc") {
            let tc_pr = tc.child("tcPr");
            let col_span = tc_pr
                .and_then(|pr| pr.child("gridSpan"))
                .and_then(|g| g.attr("val"))
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1)
                .max(1);
            let bg_rgb = tc_pr
                .and_then(|pr| pr.child("shd"))
                .and_then(|s| s.attr("fill"))
                .and_then(parse_hex_rgb);

            let mut cell_runs = Vec::new();
            for (p_idx, p) in tc.children_named("p").iter().enumerate() {
                if p_idx > 0 && !cell_runs.is_empty() {
                    cell_runs.push(RichRun {
                        text: "\n".into(),
                        font_size: 9.5,
                        ..RichRun::default()
                    });
                }
                for r_node in p.children_named("r") {
                    let r_pr = r_node.child("rPr");
                    let bold = r_pr
                        .and_then(|pr| pr.child("b"))
                        .is_some_and(|b| b.attr("val") != Some("0"));
                    let italic = r_pr
                        .and_then(|pr| pr.child("i"))
                        .is_some_and(|i| i.attr("val") != Some("0"));
                    let mut txt = String::new();
                    for t in r_node.children_named("t") {
                        txt.push_str(&t.collect_text());
                    }
                    if !txt.is_empty() {
                        cell_runs.push(RichRun {
                            text: normalize_nfc(&txt),
                            bold: bold || (is_first_row && bg_rgb.is_some()),
                            italic,
                            font_size: 9.5,
                            ..RichRun::default()
                        });
                    }
                }
            }
            if cell_runs.is_empty() {
                cell_runs.push(RichRun {
                    text: String::new(),
                    font_size: 9.5,
                    ..RichRun::default()
                });
            }
            let is_header = is_first_row && (bg_rgb.is_some() || cell_runs.iter().all(|r| r.bold));
            row_cells.push(RichTableCell {
                runs: cell_runs,
                col_span,
                is_header,
                bg_rgb,
            });
        }
        if !row_cells.is_empty() {
            rows_out.push(row_cells);
        }
    }

    if rows_out.is_empty() {
        None
    } else {
        Some(RichBlock::Table { rows: rows_out })
    }
}

pub(crate) fn parse_hex_rgb(hex: &str) -> Option<[f32; 3]> {
    let h = hex.trim().trim_start_matches('#');
    if h.eq_ignore_ascii_case("auto") || h.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0])
}
