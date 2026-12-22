use std::path::Path;

use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use image::GenericImageView;
use lopdf::Document;
use odak_fonts::FontRegistry;
use odak_render::{build_ocg_filtered_pdf_bytes, PdfRenderEngine, TileRequest};
use odak_tr_locale::normalize_nfc;
use serde::{Deserialize, Serialize};

use crate::error::ConvertOcrError;
use crate::layout::{
    encode_dynamic_image_png, extract_page_layout, parse_page_range_spec, LayoutBlock,
};
use crate::office_bridge::ConversionReport;
use crate::pdf_builder::{
    render_rich_document_to_session, RichBlock, RichDocument, RichRun, RichTableCell, TextAlign,
};
use crate::xml_util::{xml_escape_attr, xml_escape_text, xml_unescape};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HtmlExportMode {
    #[default]
    SemanticFlow,
    FixedVisual,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HtmlExportOptions {
    pub page_range: Option<String>,
    pub mode: HtmlExportMode,
    pub embed_images_base64: bool,
    pub dpi: f32,
}

impl Default for HtmlExportOptions {
    fn default() -> Self {
        Self {
            page_range: None,
            mode: HtmlExportMode::SemanticFlow,
            embed_images_base64: true,
            dpi: 144.0,
        }
    }
}

/// PDF belgesini sıfır dış bağımlılıklı, çevrimdışı UTF-8 HTML5 dosyasına dönüştürür.
pub fn pdf_to_html(
    doc: &Document,
    render_engine: &PdfRenderEngine,
    output_path: &Path,
    options: &HtmlExportOptions,
) -> Result<ConversionReport, ConvertOcrError> {
    let total_pages = doc.get_pages().len() as u32;
    let pages = parse_page_range_spec(options.page_range.as_deref(), total_pages)?;

    let title = output_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(normalize_nfc)
        .unwrap_or_else(|| "OdakPDF Belgesi".to_string());

    let mut body = String::with_capacity(16_384);
    let mut items_exported = 0usize;
    let mut img_seq = 1usize;

    let pdf_bytes_opt = if options.mode == HtmlExportMode::FixedVisual {
        Some(build_ocg_filtered_pdf_bytes(doc)?)
    } else {
        None
    };

    for &page_num in &pages {
        body.push_str(&format!(
            "<section class=\"pdf-page\" data-page=\"{page_num}\">\n"
        ));

        if options.mode == HtmlExportMode::FixedVisual {
            let pdf_bytes = pdf_bytes_opt.as_deref().unwrap();
            let rendered = render_engine.render_page(
                pdf_bytes,
                &TileRequest {
                    page_number: page_num,
                    dpi: options.dpi.clamp(72.0, 300.0),
                    clip_px: None,
                },
            )?;
            let png = rendered.to_png_bytes()?;
            let b64 = BASE64_STD.encode(&png);
            body.push_str(&format!(
                "  <figure class=\"page-visual\"><img src=\"data:image/png;base64,{b64}\" alt=\"Sayfa {page_num}\" /></figure>\n"
            ));
            let layout = extract_page_layout(doc, page_num, false, false)?;
            let plain: String = layout
                .lines
                .iter()
                .map(|l| l.full_text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            if !plain.trim().is_empty() {
                body.push_str(&format!(
                    "  <div class=\"sr-text\">{}</div>\n",
                    xml_escape_text(&plain)
                ));
            }
            items_exported += 1;
        } else {
            let layout = extract_page_layout(doc, page_num, true, true)?;
            let mut in_list = false;
            for block in &layout.blocks {
                if !matches!(block, LayoutBlock::ListItem { .. }) && in_list {
                    body.push_str("  </ul>\n");
                    in_list = false;
                }
                match block {
                    LayoutBlock::Heading { level, text, .. } => {
                        let tag = if *level <= 1 { "h1" } else { "h2" };
                        body.push_str(&format!(
                            "  <{tag}>{}</{tag}>\n",
                            xml_escape_text(text)
                        ));
                        items_exported += 1;
                    }
                    LayoutBlock::ListItem { text, .. } => {
                        if !in_list {
                            body.push_str("  <ul>\n");
                            in_list = true;
                        }
                        body.push_str(&format!("    <li>{}</li>\n", xml_escape_text(text)));
                        items_exported += 1;
                    }
                    LayoutBlock::Paragraph { runs, text, .. } => {
                        body.push_str("  <p>");
                        if runs.is_empty() {
                            body.push_str(&xml_escape_text(text));
                        } else {
                            for r in runs {
                                let esc = xml_escape_text(&r.text);
                                match (r.bold, r.italic) {
                                    (true, true) => {
                                        body.push_str(&format!("<strong><em>{esc}</em></strong>"));
                                    }
                                    (true, false) => {
                                        body.push_str(&format!("<strong>{esc}</strong>"));
                                    }
                                    (false, true) => {
                                        body.push_str(&format!("<em>{esc}</em>"));
                                    }
                                    (false, false) => body.push_str(&esc),
                                }
                            }
                        }
                        body.push_str("</p>\n");
                        items_exported += 1;
                    }
                    LayoutBlock::Table(tbl) => {
                        body.push_str("  <table>\n");
                        for (ri, row) in tbl.rows.iter().enumerate() {
                            let is_hdr = ri == 0 && tbl.has_header;
                            let cell_tag = if is_hdr { "th" } else { "td" };
                            body.push_str("    <tr>");
                            for cell in row {
                                body.push_str(&format!(
                                    "<{cell_tag}>{}</{cell_tag}>",
                                    xml_escape_text(cell)
                                ));
                            }
                            body.push_str("</tr>\n");
                        }
                        body.push_str("  </table>\n");
                        items_exported += 1;
                    }
                    LayoutBlock::Image(im) => {
                        let src = if options.embed_images_base64 {
                            format!("data:image/png;base64,{}", BASE64_STD.encode(&im.png_bytes))
                        } else {
                            let sidecar_name = format!(
                                "{}_gorsel_{img_seq}.png",
                                output_path
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("belge")
                            );
                            if let Some(dir) = output_path.parent() {
                                let _ = std::fs::write(dir.join(&sidecar_name), &im.png_bytes);
                            }
                            sidecar_name
                        };
                        img_seq += 1;
                        body.push_str(&format!(
                            "  <figure><img src=\"{}\" alt=\"Görsel\" /></figure>\n",
                            xml_escape_attr(&src)
                        ));
                        items_exported += 1;
                    }
                }
            }
            if in_list {
                body.push_str("  </ul>\n");
            }
        }

        body.push_str("</section>\n");
    }

    let html = format!(
        "<!DOCTYPE html>\n\
        <html lang=\"tr\">\n\
        <head>\n\
          <meta charset=\"UTF-8\">\n\
          <meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\n\
          <title>{}</title>\n\
          <style>\n\
            body {{ font-family: 'Liberation Sans', 'Segoe UI', Arial, sans-serif; color: #0f172a; background: #f1f5f9; margin: 0; padding: 24px; line-height: 1.55; }}\n\
            .pdf-page {{ max-width: 820px; margin: 0 auto 24px; background: #ffffff; padding: 36px 44px; border: 1px solid #cbd5e1; border-radius: 6px; box-shadow: 0 2px 6px rgba(15,23,42,0.06); }}\n\
            h1 {{ font-size: 1.6rem; color: #1e3a8a; margin: 0 0 12px; }}\n\
            h2 {{ font-size: 1.25rem; color: #1e40af; margin: 18px 0 8px; }}\n\
            p {{ margin: 0 0 10px; }}\n\
            table {{ width: 100%; border-collapse: collapse; margin: 14px 0; font-size: 0.92rem; }}\n\
            th, td {{ border: 1px solid #94a3b8; padding: 6px 10px; text-align: left; vertical-align: top; }}\n\
            th {{ background: #e2e8f0; font-weight: 700; }}\n\
            figure {{ margin: 12px 0; text-align: center; }}\n\
            img {{ max-width: 100%; height: auto; }}\n\
            .sr-text {{ font-size: 0.78rem; color: #475569; white-space: pre-wrap; margin-top: 8px; border-top: 1px dashed #cbd5e1; padding-top: 8px; }}\n\
          </style>\n\
        </head>\n\
        <body>\n\
        {body}\
        </body>\n\
        </html>\n",
        xml_escape_text(&title)
    );

    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(output_path, html.as_bytes())?;

    Ok(ConversionReport {
        output_path: Some(output_path.to_string_lossy().into_owned()),
        format_label: "HTML (.html)".to_string(),
        pages_processed: pages.len() as u32,
        items_exported,
        bytes_written: html.len(),
        engine_used: "OdakPDF Yerleşik Çevrimdışı HTML5 Motoru".to_string(),
        warnings: Vec::new(),
    })
}

/// Yerel HTML dosyasını %100 çevrimdışı (harici URL engelli) olarak Türkçe Unicode PDF oturumuna dönüştürür.
pub fn html_to_pdf_session(
    input_path: &Path,
    registry: &FontRegistry,
) -> Result<odak_core::PdfSession, ConvertOcrError> {
    let raw = std::fs::read(input_path)?;
    let html_str = decode_utf8_or_windows1254(&raw);
    let base_dir = input_path.parent().unwrap_or_else(|| Path::new("."));

    let (title_opt, blocks) = parse_html_to_rich_blocks(&html_str, base_dir);
    let title = title_opt.unwrap_or_else(|| {
        input_path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(normalize_nfc)
            .unwrap_or_else(|| "HTML Belgesi".to_string())
    });

    render_rich_document_to_session(
        &RichDocument {
            title,
            blocks,
            ..RichDocument::default()
        },
        registry,
    )
}

fn decode_utf8_or_windows1254(bytes: &[u8]) -> String {
    let slice = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if let Ok(s) = std::str::from_utf8(slice) {
        return normalize_nfc(s);
    }
    let mut out = String::with_capacity(slice.len());
    for &b in slice {
        let ch = match b {
            0xD0 => 'Ğ',
            0xDD => 'İ',
            0xDE => 'Ş',
            0xF0 => 'ğ',
            0xFD => 'ı',
            0xFE => 'ş',
            0x80 => '€',
            0x95 => '•',
            0x96 => '–',
            0x97 => '—',
            _ => b as char,
        };
        out.push(ch);
    }
    normalize_nfc(&out)
}

enum HtmlToken {
    Open {
        tag: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
    },
    Close(String),
    Text(String),
}

fn tokenize_html(input: &str) -> Vec<HtmlToken> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if let Some(rel) = input[i..].find('<') {
            if rel > 0 {
                tokens.push(HtmlToken::Text(xml_unescape(&input[i..i + rel])));
                i += rel;
            }
        } else {
            tokens.push(HtmlToken::Text(xml_unescape(&input[i..])));
            break;
        }

        if input[i..].starts_with("<!--") {
            if let Some(end) = input[i + 4..].find("-->") {
                i += 4 + end + 3;
                continue;
            }
            break;
        }
        if input[i..].starts_with("<!") || input[i..].starts_with("<?") {
            if let Some(end) = input[i + 2..].find('>') {
                i += 2 + end + 1;
                continue;
            }
            break;
        }
        if input[i..].starts_with("</") {
            if let Some(end) = input[i + 2..].find('>') {
                let tag = input[i + 2..i + 2 + end].trim().to_ascii_lowercase();
                tokens.push(HtmlToken::Close(tag));
                i += 2 + end + 1;
                continue;
            }
            break;
        }

        let Some((tag, attrs, self_closing, next_i)) = scan_html_open_tag(input, i) else {
            i += 1;
            continue;
        };
        let is_void = matches!(
            tag.as_str(),
            "br" | "hr" | "img" | "meta" | "link" | "input" | "area" | "base" | "col" | "source"
        );
        tokens.push(HtmlToken::Open {
            tag,
            attrs,
            self_closing: self_closing || is_void,
        });
        i = next_i;
    }

    tokens
}

type HtmlOpenTagScan = (String, Vec<(String, String)>, bool, usize);

fn scan_html_open_tag(
    input: &str,
    start: usize,
) -> Option<HtmlOpenTagScan> {
    let bytes = input.as_bytes();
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
        return None;
    }
    let tag = input[name_start..i].to_ascii_lowercase();
    let mut attrs = Vec::new();

    loop {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        if bytes[i] == b'>' {
            return Some((tag, attrs, false, i + 1));
        }
        if input[i..].starts_with("/>") {
            return Some((tag, attrs, true, i + 2));
        }
        let k_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'>'
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let key = input[k_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() {
                return None;
            }
            let q = bytes[i];
            let val = if q == b'"' || q == b'\'' {
                i += 1;
                let v_start = i;
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                let v = xml_unescape(&input[v_start..i]);
                if i < bytes.len() {
                    i += 1;
                }
                v
            } else {
                let v_start = i;
                while i < bytes.len()
                    && !bytes[i].is_ascii_whitespace()
                    && bytes[i] != b'>'
                {
                    i += 1;
                }
                xml_unescape(&input[v_start..i])
            };
            if !key.is_empty() {
                attrs.push((key, val));
            }
        } else if !key.is_empty() {
            attrs.push((key, String::new()));
        }
    }
}

fn parse_html_to_rich_blocks(html: &str, base_dir: &Path) -> (Option<String>, Vec<RichBlock>) {
    let tokens = tokenize_html(html);
    let mut blocks: Vec<RichBlock> = Vec::new();
    let mut title_text = String::new();

    let mut skip_depth = 0usize;
    let mut in_title = false;
    let mut bold_depth = 0usize;
    let mut italic_depth = 0usize;
    let mut in_pre = false;
    let mut heading_level: Option<u8> = None;
    let mut in_list_item = false;

    let mut cur_runs: Vec<RichRun> = Vec::new();
    let mut in_table = false;
    let mut table_rows: Vec<Vec<RichTableCell>> = Vec::new();
    let mut cur_row: Vec<RichTableCell> = Vec::new();
    let mut in_cell = false;
    let mut cell_is_header = false;
    let mut cell_runs: Vec<RichRun> = Vec::new();

    let flush_para = |cur_runs: &mut Vec<RichRun>,
                      blocks: &mut Vec<RichBlock>,
                      heading_level: Option<u8>,
                      is_list_item: bool| {
        if cur_runs.iter().all(|r| r.text.trim().is_empty()) {
            cur_runs.clear();
            return;
        }
        let runs = std::mem::take(cur_runs);
        if let Some(lvl) = heading_level {
            blocks.push(RichBlock::Heading { level: lvl, runs });
        } else {
            blocks.push(RichBlock::Paragraph {
                runs,
                align: TextAlign::Left,
                space_after_pt: if is_list_item { 3.0 } else { 6.0 },
                is_list_item,
            });
        }
    };

    for tok in tokens {
        match tok {
            HtmlToken::Open {
                tag,
                attrs,
                self_closing,
            } => {
                if matches!(tag.as_str(), "script" | "style" | "head" | "noscript") {
                    if tag != "head" && !self_closing {
                        skip_depth += 1;
                    }
                    continue;
                }
                if skip_depth > 0 {
                    continue;
                }
                match tag.as_str() {
                    "title" => in_title = true,
                    "b" | "strong" => bold_depth += 1,
                    "i" | "em" => italic_depth += 1,
                    "pre" | "code" => in_pre = true,
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        flush_para(&mut cur_runs, &mut blocks, heading_level, in_list_item);
                        let lvl = tag[1..].parse::<u8>().unwrap_or(2).min(3);
                        heading_level = Some(lvl);
                    }
                    "p" | "div" | "section" | "article" => {
                        flush_para(&mut cur_runs, &mut blocks, heading_level, in_list_item);
                        heading_level = None;
                    }
                    "li" => {
                        flush_para(&mut cur_runs, &mut blocks, heading_level, in_list_item);
                        in_list_item = true;
                    }
                    "br" => {
                        let target = if in_cell { &mut cell_runs } else { &mut cur_runs };
                        target.push(RichRun::plain("\n"));
                    }
                    "hr" => {
                        flush_para(&mut cur_runs, &mut blocks, heading_level, in_list_item);
                        blocks.push(RichBlock::HorizontalRule);
                    }
                    "table" => {
                        flush_para(&mut cur_runs, &mut blocks, heading_level, in_list_item);
                        in_table = true;
                        table_rows.clear();
                    }
                    "tr" if in_table => {
                        if !cur_row.is_empty() {
                            table_rows.push(std::mem::take(&mut cur_row));
                        }
                    }
                    "th" | "td" if in_table => {
                        if in_cell {
                            let c = finish_html_cell(&mut cell_runs, cell_is_header);
                            cur_row.push(c);
                        }
                        in_cell = true;
                        cell_is_header = tag == "th";
                        cell_runs.clear();
                    }
                    "img" => {
                        flush_para(&mut cur_runs, &mut blocks, heading_level, in_list_item);
                        if let Some((_, src)) = attrs.iter().find(|(k, _)| k == "src") {
                            if let Some((png, w, h)) = load_offline_html_image(src, base_dir) {
                                blocks.push(RichBlock::Image {
                                    png_bytes: png,
                                    width_px: w,
                                    height_px: h,
                                    max_width_pt: None,
                                    align: TextAlign::Center,
                                });
                            }
                        }
                    }
                    _ => {}
                }
            }
            HtmlToken::Close(tag) => {
                if matches!(tag.as_str(), "script" | "style" | "noscript") {
                    skip_depth = skip_depth.saturating_sub(1);
                    continue;
                }
                if skip_depth > 0 {
                    continue;
                }
                match tag.as_str() {
                    "title" => in_title = false,
                    "b" | "strong" => bold_depth = bold_depth.saturating_sub(1),
                    "i" | "em" => italic_depth = italic_depth.saturating_sub(1),
                    "pre" | "code" => in_pre = false,
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        flush_para(&mut cur_runs, &mut blocks, heading_level, false);
                        heading_level = None;
                    }
                    "p" | "div" | "section" | "article" => {
                        flush_para(&mut cur_runs, &mut blocks, heading_level, in_list_item);
                    }
                    "li" => {
                        flush_para(&mut cur_runs, &mut blocks, None, true);
                        in_list_item = false;
                    }
                    "th" | "td" if in_table && in_cell => {
                        cur_row.push(finish_html_cell(&mut cell_runs, cell_is_header));
                        in_cell = false;
                    }
                    "tr" if in_table => {
                        if in_cell {
                            cur_row.push(finish_html_cell(&mut cell_runs, cell_is_header));
                            in_cell = false;
                        }
                        if !cur_row.is_empty() {
                            table_rows.push(std::mem::take(&mut cur_row));
                        }
                    }
                    "table" if in_table => {
                        if in_cell {
                            cur_row.push(finish_html_cell(&mut cell_runs, cell_is_header));
                            in_cell = false;
                        }
                        if !cur_row.is_empty() {
                            table_rows.push(std::mem::take(&mut cur_row));
                        }
                        if !table_rows.is_empty() {
                            blocks.push(RichBlock::Table {
                                rows: std::mem::take(&mut table_rows),
                            });
                        }
                        in_table = false;
                    }
                    _ => {}
                }
            }
            HtmlToken::Text(raw_txt) => {
                if skip_depth > 0 {
                    continue;
                }
                if in_title {
                    title_text.push_str(&raw_txt);
                    continue;
                }
                let txt = if in_pre {
                    raw_txt
                } else {
                    collapse_html_ws(&raw_txt)
                };
                if txt.is_empty() || (txt == " " && cur_runs.is_empty() && !in_cell) {
                    continue;
                }
                let run = RichRun {
                    text: txt,
                    bold: bold_depth > 0 || (in_cell && cell_is_header),
                    italic: italic_depth > 0,
                    font_size: if in_cell { 9.5 } else { 11.0 },
                    color_rgb: [0.07, 0.09, 0.14],
                    font_family: if in_pre {
                        "Liberation Mono".to_string()
                    } else {
                        "Liberation Sans".to_string()
                    },
                };
                if in_cell {
                    cell_runs.push(run);
                } else {
                    cur_runs.push(run);
                }
            }
        }
    }

    flush_para(&mut cur_runs, &mut blocks, heading_level, in_list_item);
    let clean_title = title_text.trim();
    (
        (!clean_title.is_empty()).then(|| normalize_nfc(clean_title)),
        blocks,
    )
}

fn finish_html_cell(runs: &mut Vec<RichRun>, is_header: bool) -> RichTableCell {
    let taken = std::mem::take(runs);
    let runs_out = if taken.is_empty() {
        vec![RichRun {
            text: String::new(),
            font_size: 9.5,
            bold: is_header,
            ..RichRun::default()
        }]
    } else {
        taken
    };
    RichTableCell {
        runs: runs_out,
        col_span: 1,
        is_header,
        bg_rgb: is_header.then_some([0.92, 0.95, 0.99]),
    }
}

fn collapse_html_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = false;
    for ch in s.chars() {
        if ch.is_whitespace() && ch != '\u{00A0}' {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out
}

/// %100 çevrimdışı görsel yükleyici: http/https/ftp bağlantılarını kesinlikle reddeder,
/// yalnızca gömülü `data:image/...;base64,...` veya yerel dosya yollarını okur.
fn load_offline_html_image(src: &str, base_dir: &Path) -> Option<(Vec<u8>, u32, u32)> {
    let trimmed = src.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("//")
        || lower.starts_with("ftp://")
    {
        return None;
    }

    let raw_bytes = if lower.starts_with("data:image/") {
        let (_, payload) = trimmed.split_once("base64,")?;
        let compact: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
        BASE64_STD.decode(compact).ok()?
    } else {
        let rel = trimmed.strip_prefix("file:///").unwrap_or(trimmed);
        let candidate = Path::new(rel);
        let resolved = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            base_dir.join(candidate)
        };
        std::fs::read(resolved).ok()?
    };

    let dyn_img = image::load_from_memory(&raw_bytes).ok()?;
    let (w, h) = dyn_img.dimensions();
    let png = encode_dynamic_image_png(&dyn_img).ok()?;
    Some((png, w, h))
}
