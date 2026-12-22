use std::collections::{BTreeSet, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Local;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use image::codecs::png::PngEncoder;
use image::{ColorType, ImageEncoder};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use odak_core::save_document_atomic;
use odak_fonts::{
    collect_used_glyphs, embed_subset_font_in_tx, encode_shaped_line_to_tj, wrap_paragraph_tr,
    FontRegistry,
};
use odak_render::{
    build_ocg_filtered_pdf_bytes, extract_page_text, PdfRenderEngine, TextSpan, TileRequest,
};
use odak_tr_locale::{fold_for_search_tr, format_datetime_tr, normalize_nfc};
use serde::{Deserialize, Serialize};

use crate::error::AnnotError;

/// İki PDF belgesini yan yana karşılaştırma seçenekleri.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompareOptions {
    pub case_sensitive: bool,
    pub turkish_locale: bool,
    pub ignore_whitespace: bool,
    pub include_formatting: bool,
    pub include_visual_diff: bool,
    pub visual_dpi: f32,
    pub pixel_threshold: u8,
}

impl Default for CompareOptions {
    fn default() -> Self {
        Self {
            case_sensitive: true,
            turkish_locale: true,
            ignore_whitespace: true,
            include_formatting: true,
            include_visual_diff: true,
            visual_dpi: 96.0,
            pixel_threshold: 24,
        }
    }
}

/// Metin farkı türü.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextDiffKind {
    Added,
    Removed,
    Modified,
}

/// Tek bir sayfadaki metin değişikliği kaydı.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextDiffItem {
    pub id: String,
    pub page_old: Option<u32>,
    pub page_new: Option<u32>,
    pub kind: TextDiffKind,
    pub old_text: String,
    pub new_text: String,
    pub old_rects: Vec<[f32; 4]>,
    pub new_rects: Vec<[f32; 4]>,
}

/// Metin biçimlendirme (yazıtipi/boyut/kalın/italik) farkı kaydı.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormattingDiffItem {
    pub page_number: u32,
    pub text: String,
    pub description_tr: String,
    pub rect: [f32; 4],
}

/// Sayfa karşılaştırma durum özeti.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageCompareStatus {
    Identical,
    TextChanged,
    VisualChanged,
    Added,
    Removed,
}

/// Sayfa bazında birleştirilmiş karşılaştırma sonucu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageCompareResult {
    pub page_number: u32,
    pub status: PageCompareStatus,
    pub text_diffs: Vec<TextDiffItem>,
    pub formatting_diffs: Vec<FormattingDiffItem>,
    pub visual_diff_boxes: Vec<[f32; 4]>,
    pub visual_diff_ratio: f32,
}

/// Tam belge karşılaştırma raporu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompareReport {
    pub old_name: String,
    pub new_name: String,
    pub old_page_count: u32,
    pub new_page_count: u32,
    pub total_text_changes: usize,
    pub total_formatting_changes: usize,
    pub total_visual_regions: usize,
    pub pages: Vec<PageCompareResult>,
}

/// Görsel yan yana inceleme ve fark bindirme (overlay) PNG seti.
#[derive(Debug, Clone, PartialEq)]
pub struct ComparePageRenderPair {
    pub page_number: u32,
    pub old_png: Vec<u8>,
    pub new_png: Vec<u8>,
    pub diff_overlay_png: Vec<u8>,
    pub diff_ratio: f32,
}

#[derive(Debug, Clone)]
struct WordToken {
    text: String,
    bbox: [f32; 4],
    font_name: String,
    font_size: f32,
    is_bold: bool,
    is_italic: bool,
}

/// İki PDF belgesi arasında Türkçe/İngilizce Unicode metin, biçimlendirme ve piksel
/// düzeyinde görsel fark analizi yapar.
pub fn compare_documents(
    render_engine: &PdfRenderEngine,
    old_doc: &Document,
    old_name: &str,
    new_doc: &Document,
    new_name: &str,
    options: &CompareOptions,
) -> Result<CompareReport, AnnotError> {
    let old_pages_map = old_doc.get_pages();
    let new_pages_map = new_doc.get_pages();
    let old_count = old_pages_map.len() as u32;
    let new_count = new_pages_map.len() as u32;
    let max_pages = old_count.max(new_count);

    let (old_pdf_bytes, new_pdf_bytes) = if options.include_visual_diff {
        (
            Some(build_ocg_filtered_pdf_bytes(old_doc)?),
            Some(build_ocg_filtered_pdf_bytes(new_doc)?),
        )
    } else {
        (None, None)
    };

    let mut pages = Vec::with_capacity(max_pages as usize);
    let mut total_text_changes = 0usize;
    let mut total_formatting_changes = 0usize;
    let mut total_visual_regions = 0usize;

    for p in 1..=max_pages {
        let has_old = old_pages_map.contains_key(&p);
        let has_new = new_pages_map.contains_key(&p);

        if !has_old && has_new {
            let new_tokens = tokenize_page(new_doc, p);
            let text_preview = new_tokens
                .iter()
                .map(|t| t.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let mut text_diffs = Vec::new();
            if !text_preview.trim().is_empty() {
                text_diffs.push(TextDiffItem {
                    id: format!("p{p}-added"),
                    page_old: None,
                    page_new: Some(p),
                    kind: TextDiffKind::Added,
                    old_text: String::new(),
                    new_text: text_preview,
                    old_rects: Vec::new(),
                    new_rects: merge_adjacent_rects(&new_tokens.iter().map(|t| t.bbox).collect::<Vec<_>>()),
                });
            }
            total_text_changes += text_diffs.len().max(1);
            pages.push(PageCompareResult {
                page_number: p,
                status: PageCompareStatus::Added,
                text_diffs,
                formatting_diffs: Vec::new(),
                visual_diff_boxes: Vec::new(),
                visual_diff_ratio: 1.0,
            });
            continue;
        }

        if has_old && !has_new {
            let old_tokens = tokenize_page(old_doc, p);
            let text_preview = old_tokens
                .iter()
                .map(|t| t.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let mut text_diffs = Vec::new();
            if !text_preview.trim().is_empty() {
                text_diffs.push(TextDiffItem {
                    id: format!("p{p}-removed"),
                    page_old: Some(p),
                    page_new: None,
                    kind: TextDiffKind::Removed,
                    old_text: text_preview,
                    new_text: String::new(),
                    old_rects: merge_adjacent_rects(&old_tokens.iter().map(|t| t.bbox).collect::<Vec<_>>()),
                    new_rects: Vec::new(),
                });
            }
            total_text_changes += text_diffs.len().max(1);
            pages.push(PageCompareResult {
                page_number: p,
                status: PageCompareStatus::Removed,
                text_diffs,
                formatting_diffs: Vec::new(),
                visual_diff_boxes: Vec::new(),
                visual_diff_ratio: 1.0,
            });
            continue;
        }

        let old_tokens = tokenize_page(old_doc, p);
        let new_tokens = tokenize_page(new_doc, p);
        let (text_diffs, matched_pairs) = diff_word_tokens(p, &old_tokens, &new_tokens, options);

        let formatting_diffs = if options.include_formatting {
            detect_formatting_diffs(p, &old_tokens, &new_tokens, &matched_pairs)
        } else {
            Vec::new()
        };

        let (visual_diff_boxes, visual_diff_ratio) = if let (Some(ob), Some(nb)) =
            (old_pdf_bytes.as_deref(), new_pdf_bytes.as_deref())
        {
            compute_visual_diff_boxes(
                render_engine,
                old_doc,
                ob,
                nb,
                p,
                options.visual_dpi.clamp(48.0, 200.0),
                options.pixel_threshold,
            )?
        } else {
            (Vec::new(), 0.0)
        };

        total_text_changes += text_diffs.len();
        total_formatting_changes += formatting_diffs.len();
        total_visual_regions += visual_diff_boxes.len();

        let status = if !text_diffs.is_empty() || !formatting_diffs.is_empty() {
            PageCompareStatus::TextChanged
        } else if !visual_diff_boxes.is_empty() {
            PageCompareStatus::VisualChanged
        } else {
            PageCompareStatus::Identical
        };

        pages.push(PageCompareResult {
            page_number: p,
            status,
            text_diffs,
            formatting_diffs,
            visual_diff_boxes,
            visual_diff_ratio,
        });
    }

    Ok(CompareReport {
        old_name: normalize_nfc(old_name),
        new_name: normalize_nfc(new_name),
        old_page_count: old_count,
        new_page_count: new_count,
        total_text_changes,
        total_formatting_changes,
        total_visual_regions,
        pages,
    })
}

/// İki belgenin belirli bir sayfası için Eski, Yeni ve görsel fark bindirmeli (Overlay) PNG üretir.
pub fn render_compare_page_pair(
    render_engine: &PdfRenderEngine,
    old_doc: &Document,
    new_doc: &Document,
    page_number: u32,
    dpi: f32,
    threshold: u8,
) -> Result<ComparePageRenderPair, AnnotError> {
    let clamped_dpi = dpi.clamp(48.0, 200.0);
    let old_has = old_doc.get_pages().contains_key(&page_number);
    let new_has = new_doc.get_pages().contains_key(&page_number);
    if !old_has && !new_has {
        return Err(AnnotError::InvalidPage(page_number));
    }

    let req = TileRequest {
        page_number,
        dpi: clamped_dpi,
        clip_px: None,
    };

    let old_img = if old_has {
        let bytes = build_ocg_filtered_pdf_bytes(old_doc)?;
        Some(render_engine.render_page(&bytes, &req)?)
    } else {
        None
    };
    let new_img = if new_has {
        let bytes = build_ocg_filtered_pdf_bytes(new_doc)?;
        Some(render_engine.render_page(&bytes, &req)?)
    } else {
        None
    };

    let w = old_img
        .as_ref()
        .map(|i| i.width)
        .unwrap_or_else(|| new_img.as_ref().map(|i| i.width).unwrap_or(595));
    let h = old_img
        .as_ref()
        .map(|i| i.height)
        .unwrap_or_else(|| new_img.as_ref().map(|i| i.height).unwrap_or(842));

    let blank = vec![255u8; (w * h * 4) as usize];
    let old_rgba = old_img
        .as_ref()
        .map(|i| i.rgba.clone())
        .unwrap_or_else(|| blank.clone());
    let new_rgba = new_img
        .as_ref()
        .map(|i| i.rgba.clone())
        .unwrap_or_else(|| blank.clone());

    let mut overlay_rgba = vec![255u8; (w * h * 4) as usize];
    let mut changed_px = 0usize;
    let total_px = (w * h) as usize;
    let thresh = threshold as i32;

    for y in 0..h {
        for x in 0..w {
            let idx = ((y * w + x) * 4) as usize;
            let old_p = if let Some(oi) = &old_img {
                if x < oi.width && y < oi.height {
                    let oidx = ((y * oi.width + x) * 4) as usize;
                    [oi.rgba[oidx], oi.rgba[oidx + 1], oi.rgba[oidx + 2]]
                } else {
                    [255, 255, 255]
                }
            } else {
                [255, 255, 255]
            };
            let new_p = if let Some(ni) = &new_img {
                if x < ni.width && y < ni.height {
                    let nidx = ((y * ni.width + x) * 4) as usize;
                    [ni.rgba[nidx], ni.rgba[nidx + 1], ni.rgba[nidx + 2]]
                } else {
                    [255, 255, 255]
                }
            } else {
                [255, 255, 255]
            };

            let dr = (old_p[0] as i32 - new_p[0] as i32).abs();
            let dg = (old_p[1] as i32 - new_p[1] as i32).abs();
            let db = (old_p[2] as i32 - new_p[2] as i32).abs();

            if dr > thresh || dg > thresh || db > thresh {
                changed_px += 1;
                // Kırmızı/macenta vurgulu görsel fark
                overlay_rgba[idx] = 225;
                overlay_rgba[idx + 1] = 29;
                overlay_rgba[idx + 2] = 72;
                overlay_rgba[idx + 3] = 255;
            } else {
                // Soldurulmuş bağlam pikseli
                overlay_rgba[idx] = ((new_p[0] as u16 + 255 * 2) / 3) as u8;
                overlay_rgba[idx + 1] = ((new_p[1] as u16 + 255 * 2) / 3) as u8;
                overlay_rgba[idx + 2] = ((new_p[2] as u16 + 255 * 2) / 3) as u8;
                overlay_rgba[idx + 3] = 255;
            }
        }
    }

    let old_png = match &old_img {
        Some(oi) => oi.to_png_bytes()?,
        None => encode_rgba_png(&old_rgba, w, h)?,
    };
    let new_png = match &new_img {
        Some(ni) => ni.to_png_bytes()?,
        None => encode_rgba_png(&new_rgba, w, h)?,
    };
    let diff_overlay_png = encode_rgba_png(&overlay_rgba, w, h)?;
    let diff_ratio = if total_px > 0 {
        changed_px as f32 / total_px as f32
    } else {
        0.0
    };

    Ok(ComparePageRenderPair {
        page_number,
        old_png,
        new_png,
        diff_overlay_png,
        diff_ratio,
    })
}

/// Karşılaştırma raporunu alt-kümelenmiş Türkçe Unicode yazıtipiyle atomik PDF dosyası olarak kaydeder.
pub fn export_compare_report_pdf(
    report: &CompareReport,
    font_registry: &FontRegistry,
    output_path: &Path,
) -> Result<PathBuf, AnnotError> {
    let mut lines_spec: Vec<(String, bool, [f32; 3], f32)> = Vec::new();
    lines_spec.push((
        "OdakPDF Belge Karşılaştırma Raporu".to_string(),
        true,
        [0.08, 0.22, 0.52],
        15.0,
    ));
    lines_spec.push((
        format!(
            "Tarih: {}  |  Eski: {} ({} s.)  →  Yeni: {} ({} s.)",
            format_datetime_tr(Local::now().naive_local()),
            report.old_name,
            report.old_page_count,
            report.new_name,
            report.new_page_count
        ),
        false,
        [0.25, 0.30, 0.38],
        9.5,
    ));
    lines_spec.push((
        format!(
            "Özet: {} metin değişikliği, {} biçimlendirme farkı, {} görsel fark bölgesi.",
            report.total_text_changes, report.total_formatting_changes, report.total_visual_regions
        ),
        true,
        [0.10, 0.14, 0.20],
        10.5,
    ));

    for page in &report.pages {
        let status_lbl = match page.status {
            PageCompareStatus::Identical => "Özdeş",
            PageCompareStatus::TextChanged => "Metin/Biçim Değişimi",
            PageCompareStatus::VisualChanged => "Görsel Değişim",
            PageCompareStatus::Added => "Yeni Eklenen Sayfa",
            PageCompareStatus::Removed => "Kaldırılan Sayfa",
        };
        lines_spec.push((
            format!(
                "Sayfa {} — {} (Görsel fark: %{:.2})",
                page.page_number,
                status_lbl,
                page.visual_diff_ratio * 100.0
            ),
            true,
            [0.12, 0.26, 0.54],
            11.0,
        ));
        for td in &page.text_diffs {
            let desc = match td.kind {
                TextDiffKind::Added => format!("[+] Eklendi: {}", td.new_text),
                TextDiffKind::Removed => format!("[-] Silindi: {}", td.old_text),
                TextDiffKind::Modified => {
                    format!("[~] Değiştirildi: \"{}\" → \"{}\"", td.old_text, td.new_text)
                }
            };
            lines_spec.push((desc, false, [0.14, 0.18, 0.25], 9.5));
        }
        for fd in &page.formatting_diffs {
            lines_spec.push((
                format!("[Biçim] \"{}\": {}", fd.text, fd.description_tr),
                false,
                [0.45, 0.28, 0.05],
                9.0,
            ));
        }
        if !page.visual_diff_boxes.is_empty() {
            lines_spec.push((
                format!(
                    "[Görsel] {} ayrı piksel fark bölgesi tespit edildi.",
                    page.visual_diff_boxes.len()
                ),
                false,
                [0.70, 0.14, 0.22],
                9.0,
            ));
        }
    }

    let mut out_doc = write_turkish_lines_to_a4_pdf(
        font_registry,
        "OdakPDF Belge Karşılaştırma Raporu",
        &lines_spec,
    )?;
    let save_rep = save_document_atomic(&mut out_doc, output_path)?;
    Ok(save_rep.path)
}

/// Karşılaştırma raporunu yazdırmaya hazır bağımsız UTF-8 HTML dosyası olarak dışa aktarır.
pub fn export_compare_report_html(
    report: &CompareReport,
    output_path: &Path,
) -> Result<PathBuf, AnnotError> {
    let mut html = String::with_capacity(4096);
    html.push_str(
        "<!DOCTYPE html>\n<html lang=\"tr\">\n<head>\n<meta charset=\"UTF-8\"/>\n\
         <title>OdakPDF Belge Karşılaştırma Raporu</title>\n\
         <style>body{font-family:'Segoe UI',Arial,sans-serif;max-width:960px;margin:24px auto;color:#1e293b;line-height:1.5}\
         .hdr{border-bottom:2px solid #1d4ed8;padding-bottom:12px;margin-bottom:20px}\
         .stat{display:inline-block;padding:6px 12px;border-radius:6px;background:#f1f5f9;margin-right:8px;font-weight:600}\
         .page{border:1px solid #cbd5e1;border-radius:8px;padding:14px;margin-bottom:14px}\
         .add{color:#166534;background:#dcfce7;padding:2px 6px;border-radius:4px}\
         .rem{color:#991b1b;background:#fee2e2;padding:2px 6px;border-radius:4px}\
         .mod{color:#92400e;background:#fef3c7;padding:2px 6px;border-radius:4px}</style>\n</head>\n<body>\n",
    );
    html.push_str("<div class=\"hdr\"><h1>OdakPDF Belge Karşılaştırma Raporu</h1>");
    html.push_str(&format!(
        "<p><strong>Eski Belge:</strong> {} ({} sayfa) &rarr; <strong>Yeni Belge:</strong> {} ({} sayfa)<br/>Oluşturma: {}</p>",
        esc_html(&report.old_name),
        report.old_page_count,
        esc_html(&report.new_name),
        report.new_page_count,
        esc_html(&format_datetime_tr(Local::now().naive_local()))
    ));
    html.push_str(&format!(
        "<div><span class=\"stat\">Metin Değişikliği: {}</span>\
         <span class=\"stat\">Biçim Farkı: {}</span>\
         <span class=\"stat\">Görsel Fark Bölgesi: {}</span></div></div>\n",
        report.total_text_changes, report.total_formatting_changes, report.total_visual_regions
    ));

    for page in &report.pages {
        let status_lbl = match page.status {
            PageCompareStatus::Identical => "Özdeş",
            PageCompareStatus::TextChanged => "Metin / Biçim Değişti",
            PageCompareStatus::VisualChanged => "Görsel Farklılık",
            PageCompareStatus::Added => "Yeni Eklenen Sayfa",
            PageCompareStatus::Removed => "Kaldırılan Sayfa",
        };
        html.push_str(&format!(
            "<div class=\"page\"><h3>Sayfa {} — {}</h3>",
            page.page_number, status_lbl
        ));
        if page.text_diffs.is_empty()
            && page.formatting_diffs.is_empty()
            && page.visual_diff_boxes.is_empty()
        {
            html.push_str("<p>Bu sayfada fark bulunmadı.</p>");
        } else {
            html.push_str("<ul>");
            for td in &page.text_diffs {
                match td.kind {
                    TextDiffKind::Added => html.push_str(&format!(
                        "<li><span class=\"add\">Eklendi</span> {}</li>",
                        esc_html(&td.new_text)
                    )),
                    TextDiffKind::Removed => html.push_str(&format!(
                        "<li><span class=\"rem\">Silindi</span> {}</li>",
                        esc_html(&td.old_text)
                    )),
                    TextDiffKind::Modified => html.push_str(&format!(
                        "<li><span class=\"mod\">Değiştirildi</span> \"{}\" &rarr; \"{}\"</li>",
                        esc_html(&td.old_text),
                        esc_html(&td.new_text)
                    )),
                }
            }
            for fd in &page.formatting_diffs {
                html.push_str(&format!(
                    "<li><strong>Biçim:</strong> &ldquo;{}&rdquo; — {}</li>",
                    esc_html(&fd.text),
                    esc_html(&fd.description_tr)
                ));
            }
            if !page.visual_diff_boxes.is_empty() {
                html.push_str(&format!(
                    "<li><strong>Görsel Fark:</strong> {} bölge (% {:.2} piksel değişimi)</li>",
                    page.visual_diff_boxes.len(),
                    page.visual_diff_ratio * 100.0
                ));
            }
            html.push_str("</ul>");
        }
        html.push_str("</div>\n");
    }
    html.push_str("</body>\n</html>\n");

    if let Some(parent) = output_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(output_path, html.as_bytes())?;
    Ok(output_path.to_path_buf())
}

pub(crate) fn write_turkish_lines_to_a4_pdf(
    font_registry: &FontRegistry,
    doc_title: &str,
    entries: &[(String, bool, [f32; 3], f32)],
) -> Result<Document, AnnotError> {
    let all_text: String = entries
        .iter()
        .map(|(t, _, _, _)| t.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let reg_font = font_registry.resolve_for_text("Liberation Sans", false, false, &all_text)?;
    let bold_font = font_registry.resolve_for_text("Liberation Sans", true, false, &all_text)?;

    let page_w = 595.28_f32;
    let page_h = 841.89_f32;
    let margin_x = 42.0_f32;
    let max_w = page_w - margin_x * 2.0;

    // Satırları gerçek HarfBuzz genişliklerine göre sar ve sayfalara böl
    let mut reg_shaped_all = Vec::new();
    let mut bold_shaped_all = Vec::new();

    #[derive(Clone)]
    struct RenderedRow {
        is_bold: bool,
        color: [f32; 3],
        font_size: f32,
        shaped: odak_fonts::ShapedLine,
        extra_gap_before: f32,
    }
    let mut rows: Vec<RenderedRow> = Vec::new();

    for (idx, (text, is_bold, color, size)) in entries.iter().enumerate() {
        let font = if *is_bold { &bold_font } else { &reg_font };
        let wrapped = wrap_paragraph_tr(&font.ttf_bytes, font.face_index, text, *size, max_w)?;
        for (lidx, sl) in wrapped.into_iter().enumerate() {
            if *is_bold {
                bold_shaped_all.push(sl.clone());
            } else {
                reg_shaped_all.push(sl.clone());
            }
            rows.push(RenderedRow {
                is_bold: *is_bold,
                color: *color,
                font_size: *size,
                shaped: sl,
                extra_gap_before: if lidx == 0 && idx > 0 && *is_bold {
                    6.0
                } else {
                    0.0
                },
            });
        }
    }

    let mut pages_rows: Vec<Vec<RenderedRow>> = vec![Vec::new()];
    let mut y = page_h - 46.0;
    for row in rows {
        let step = row.font_size * 1.38 + row.extra_gap_before;
        if y - step < 44.0 && !pages_rows.last().unwrap().is_empty() {
            pages_rows.push(Vec::new());
            y = page_h - 46.0;
        }
        y -= step;
        pages_rows.last_mut().unwrap().push(row);
    }

    let mut session = odak_core::PdfSession::create_blank_with_pages(
        pages_rows.len(),
        page_w,
        page_h,
    );
    let mut meta = session.metadata();
    meta.title = normalize_nfc(doc_title);
    session.set_metadata(meta)?;

    let reg_glyphs = collect_used_glyphs(&reg_shaped_all);
    let bold_glyphs = collect_used_glyphs(&bold_shaped_all);

    let page_ids: Vec<ObjectId> = session.doc.get_pages().into_values().collect();
    session.apply_mutation_with::<_, _, AnnotError>("Rapor PDF sayfalarını yaz", |tx| {
        let reg_handle =
            embed_subset_font_in_tx(tx, &reg_font, &reg_glyphs, "FR1".to_string())?;
        let bold_handle =
            embed_subset_font_in_tx(tx, &bold_font, &bold_glyphs, "FB1".to_string())?;

        for (p_idx, p_rows) in pages_rows.iter().enumerate() {
            let pid = page_ids[p_idx];
            let mut font_dict = Dictionary::new();
            font_dict.set("FR1", Object::Reference(reg_handle.font_obj_id));
            font_dict.set("FB1", Object::Reference(bold_handle.font_obj_id));
            let mut res_dict = Dictionary::new();
            res_dict.set("Font", Object::Dictionary(font_dict));
            let res_id = tx.add_object(res_dict);

            let mut ops = Vec::new();
            let mut cur_y = page_h - 46.0;
            for r in p_rows {
                cur_y -= r.extra_gap_before;
                ops.push(Operation::new(
                    "rg",
                    vec![
                        Object::Real(r.color[0] as f64),
                        Object::Real(r.color[1] as f64),
                        Object::Real(r.color[2] as f64),
                    ],
                ));
                ops.push(Operation::new("BT", vec![]));
                let fname = if r.is_bold { b"FB1" } else { b"FR1" };
                ops.push(Operation::new(
                    "Tf",
                    vec![Object::Name(fname.to_vec()), Object::Real(r.font_size as f64)],
                ));
                ops.push(Operation::new(
                    "Tm",
                    vec![
                        Object::Real(1.0),
                        Object::Real(0.0),
                        Object::Real(0.0),
                        Object::Real(1.0),
                        Object::Real(margin_x as f64),
                        Object::Real(cur_y as f64),
                    ],
                ));
                let handle = if r.is_bold { &bold_handle } else { &reg_handle };
                ops.push(Operation::new(
                    "TJ",
                    vec![encode_shaped_line_to_tj(&r.shaped, handle)],
                ));
                ops.push(Operation::new("ET", vec![]));
                cur_y -= r.font_size * 1.38;
            }

            let raw = Content { operations: ops }
                .encode()
                .map_err(|e| AnnotError::Message(format!("Rapor akışı kodlanamadı: {e}")))?;
            let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
            enc.write_all(&raw)?;
            let comp = enc.finish()?;
            let mut st_dict = Dictionary::new();
            st_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
            let st_id = tx.add_object(Stream::new(st_dict, comp));

            if let Ok(Object::Dictionary(pd)) = tx.get_object_mut(pid) {
                pd.set("Resources", Object::Reference(res_id));
                pd.set("Contents", Object::Reference(st_id));
            }
        }
        Ok(())
    })?;

    Ok(session.doc)
}

fn tokenize_page(doc: &Document, page_number: u32) -> Vec<WordToken> {
    let Ok(pt) = extract_page_text(doc, page_number) else {
        return Vec::new();
    };
    let mut out: Vec<WordToken> = Vec::new();
    let mut prev_ended_with_ws = true;
    for span in &pt.spans {
        split_span_into_tokens(span, prev_ended_with_ws, &mut out);
        prev_ended_with_ws = span
            .text
            .chars()
            .last()
            .map(|c| c.is_whitespace())
            .unwrap_or(true);
    }
    out
}

fn split_span_into_tokens(
    span: &TextSpan,
    prev_ended_with_ws: bool,
    out: &mut Vec<WordToken>,
) {
    let nfc = normalize_nfc(&span.text);
    let chars: Vec<(usize, char)> = nfc.char_indices().collect();
    let total_chars = chars.len();
    if total_chars == 0 {
        return;
    }

    let x0 = span.bbox[0].min(span.bbox[2]);
    let y0 = span.bbox[1].min(span.bbox[3]);
    let x1 = span.bbox[0].max(span.bbox[2]);
    let y1 = span.bbox[1].max(span.bbox[3]);
    let span_w = (x1 - x0).max(1.0);

    let mut i = 0usize;
    let starts_with_ws = chars[0].1.is_whitespace();

    while i < total_chars {
        while i < total_chars && chars[i].1.is_whitespace() {
            i += 1;
        }
        if i >= total_chars {
            break;
        }
        let start_idx = i;
        while i < total_chars && !chars[i].1.is_whitespace() {
            i += 1;
        }
        let end_idx = i;
        let byte_start = chars[start_idx].0;
        let byte_end = if end_idx < total_chars {
            chars[end_idx].0
        } else {
            nfc.len()
        };
        let word = nfc[byte_start..byte_end].to_string();
        let wx0 = x0 + span_w * (start_idx as f32 / total_chars as f32);
        let wx1 = x0 + span_w * (end_idx as f32 / total_chars as f32);
        let wb = [wx0, y0, wx1.max(wx0 + 1.0), y1];

        // Karakter aralığı (kerning) nedeniyle parçalanmış aynı biçimli sözcük parçalarını birleştir
        if start_idx == 0 && !starts_with_ws && !prev_ended_with_ws {
            if let Some(last) = out.last_mut() {
                let prev_cy = (last.bbox[1] + last.bbox[3]) * 0.5;
                let curr_cy = (wb[1] + wb[3]) * 0.5;
                let tol = last.font_size.max(span.font_size) * 0.45;
                let space_thresh = last.font_size.min(span.font_size) * 0.16;
                let gap = wb[0] - last.bbox[2];
                let same_style = clean_font_base(&last.font_name)
                    == clean_font_base(&span.font_name)
                    && (last.font_size - span.font_size).abs() <= 0.5
                    && last.is_bold == span.is_bold
                    && last.is_italic == span.is_italic;

                if (prev_cy - curr_cy).abs() <= tol && gap <= space_thresh && same_style {
                    last.text.push_str(&word);
                    last.bbox[0] = last.bbox[0].min(wb[0]);
                    last.bbox[1] = last.bbox[1].min(wb[1]);
                    last.bbox[2] = last.bbox[2].max(wb[2]);
                    last.bbox[3] = last.bbox[3].max(wb[3]);
                    continue;
                }
            }
        }

        out.push(WordToken {
            text: word,
            bbox: wb,
            font_name: span.font_name.clone(),
            font_size: span.font_size,
            is_bold: span.is_bold,
            is_italic: span.is_italic,
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditOp {
    Equal(usize, usize),
    Remove(usize),
    Add(usize),
}

fn token_key(text: &str, options: &CompareOptions) -> String {
    if options.case_sensitive {
        text.to_string()
    } else if options.turkish_locale {
        fold_for_search_tr(text)
    } else {
        text.to_lowercase()
    }
}

fn diff_word_tokens(
    page_number: u32,
    old_tokens: &[WordToken],
    new_tokens: &[WordToken],
    options: &CompareOptions,
) -> (Vec<TextDiffItem>, Vec<(usize, usize)>) {
    let ops = compute_token_lcs_ops(old_tokens, new_tokens, options);
    let mut matched_pairs = Vec::new();
    for op in &ops {
        if let EditOp::Equal(oi, ni) = *op {
            matched_pairs.push((oi, ni));
        }
    }

    // Bitişik silme + ekleme bloklarını `Modified` veya saf `Added`/`Removed` olarak grupla
    let mut items = Vec::new();
    let mut idx = 0usize;
    let mut diff_seq = 0usize;
    while idx < ops.len() {
        if matches!(ops[idx], EditOp::Equal(_, _)) {
            idx += 1;
            continue;
        }
        let mut rem_indices = Vec::new();
        let mut add_indices = Vec::new();
        while idx < ops.len() && !matches!(ops[idx], EditOp::Equal(_, _)) {
            match ops[idx] {
                EditOp::Remove(oi) => rem_indices.push(oi),
                EditOp::Add(ni) => add_indices.push(ni),
                EditOp::Equal(_, _) => break,
            }
            idx += 1;
        }

        diff_seq += 1;
        let old_text = rem_indices
            .iter()
            .map(|&i| old_tokens[i].text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let new_text = add_indices
            .iter()
            .map(|&i| new_tokens[i].text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let old_rects = merge_adjacent_rects(
            &rem_indices
                .iter()
                .map(|&i| old_tokens[i].bbox)
                .collect::<Vec<_>>(),
        );
        let new_rects = merge_adjacent_rects(
            &add_indices
                .iter()
                .map(|&i| new_tokens[i].bbox)
                .collect::<Vec<_>>(),
        );

        let kind = match (!rem_indices.is_empty(), !add_indices.is_empty()) {
            (true, true) => TextDiffKind::Modified,
            (true, false) => TextDiffKind::Removed,
            (false, true) => TextDiffKind::Added,
            _ => continue,
        };

        items.push(TextDiffItem {
            id: format!("p{page_number}-d{diff_seq}"),
            page_old: if rem_indices.is_empty() {
                None
            } else {
                Some(page_number)
            },
            page_new: if add_indices.is_empty() {
                None
            } else {
                Some(page_number)
            },
            kind,
            old_text,
            new_text,
            old_rects,
            new_rects,
        });
    }
    (items, matched_pairs)
}

fn compute_token_lcs_ops(
    old_t: &[WordToken],
    new_t: &[WordToken],
    options: &CompareOptions,
) -> Vec<EditOp> {
    let old_keys: Vec<String> = old_t.iter().map(|t| token_key(&t.text, options)).collect();
    let new_keys: Vec<String> = new_t.iter().map(|t| token_key(&t.text, options)).collect();
    let n = old_keys.len();
    let m = new_keys.len();

    let mut prefix = 0usize;
    while prefix < n && prefix < m && old_keys[prefix] == new_keys[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix + prefix < n
        && suffix + prefix < m
        && old_keys[n - 1 - suffix] == new_keys[m - 1 - suffix]
    {
        suffix += 1;
    }

    let mut out = Vec::with_capacity(n + m);
    for i in 0..prefix {
        out.push(EditOp::Equal(i, i));
    }

    let mid_old = n - prefix - suffix;
    let mid_new = m - prefix - suffix;

    if mid_old == 0 && mid_new == 0 {
        // Tamamen aynı
    } else if mid_old * mid_new <= 1_000_000 {
        let cols = mid_new + 1;
        let mut dp = vec![0u32; (mid_old + 1) * cols];
        for i in (0..mid_old).rev() {
            for j in (0..mid_new).rev() {
                if old_keys[prefix + i] == new_keys[prefix + j] {
                    dp[i * cols + j] = dp[(i + 1) * cols + (j + 1)] + 1;
                } else {
                    dp[i * cols + j] = dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)]);
                }
            }
        }
        let mut i = 0usize;
        let mut j = 0usize;
        while i < mid_old && j < mid_new {
            if old_keys[prefix + i] == new_keys[prefix + j] {
                out.push(EditOp::Equal(prefix + i, prefix + j));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
                out.push(EditOp::Remove(prefix + i));
                i += 1;
            } else {
                out.push(EditOp::Add(prefix + j));
                j += 1;
            }
        }
        while i < mid_old {
            out.push(EditOp::Remove(prefix + i));
            i += 1;
        }
        while j < mid_new {
            out.push(EditOp::Add(prefix + j));
            j += 1;
        }
    } else {
        // Çok uzun sayfa orta bölümü için güvenli doğrusal yedek
        for i in 0..mid_old {
            out.push(EditOp::Remove(prefix + i));
        }
        for j in 0..mid_new {
            out.push(EditOp::Add(prefix + j));
        }
    }

    for k in 0..suffix {
        out.push(EditOp::Equal(n - suffix + k, m - suffix + k));
    }
    out
}

fn detect_formatting_diffs(
    page_number: u32,
    old_tokens: &[WordToken],
    new_tokens: &[WordToken],
    matched_pairs: &[(usize, usize)],
) -> Vec<FormattingDiffItem> {
    let mut out: Vec<FormattingDiffItem> = Vec::new();
    let mut last_indices: Option<(usize, usize)> = None;

    for &(oi, ni) in matched_pairs {
        let a = &old_tokens[oi];
        let b = &new_tokens[ni];
        let mut reasons = Vec::new();
        if clean_font_base(&a.font_name) != clean_font_base(&b.font_name) {
            reasons.push(format!(
                "Yazıtipi değişti ({} → {})",
                clean_font_base(&a.font_name),
                clean_font_base(&b.font_name)
            ));
        }
        if (a.font_size - b.font_size).abs() > 0.6 {
            reasons.push(format!(
                "Punto değişti ({:.1} → {:.1} pt)",
                a.font_size, b.font_size
            ));
        }
        if a.is_bold != b.is_bold {
            reasons.push(if b.is_bold {
                "Kalın yapıldı".to_string()
            } else {
                "Kalın stili kaldırıldı".to_string()
            });
        }
        if a.is_italic != b.is_italic {
            reasons.push(if b.is_italic {
                "İtalik yapıldı".to_string()
            } else {
                "İtalik stili kaldırıldı".to_string()
            });
        }
        if !reasons.is_empty() {
            let desc = reasons.join(", ");
            if let (Some((prev_oi, prev_ni)), Some(last)) = (last_indices, out.last_mut()) {
                if prev_oi + 1 == oi && prev_ni + 1 == ni && last.description_tr == desc {
                    last.text.push(' ');
                    last.text.push_str(&b.text);
                    last.rect[0] = last.rect[0].min(b.bbox[0]);
                    last.rect[1] = last.rect[1].min(b.bbox[1]);
                    last.rect[2] = last.rect[2].max(b.bbox[2]);
                    last.rect[3] = last.rect[3].max(b.bbox[3]);
                    last_indices = Some((oi, ni));
                    continue;
                }
            }
            out.push(FormattingDiffItem {
                page_number,
                text: b.text.clone(),
                description_tr: desc,
                rect: b.bbox,
            });
            last_indices = Some((oi, ni));
        } else {
            last_indices = None;
        }
    }
    out
}

fn clean_font_base(name: &str) -> &str {
    if let Some((_, right)) = name.split_once('+') {
        right
    } else {
        name
    }
}

fn compute_visual_diff_boxes(
    render_engine: &PdfRenderEngine,
    old_doc: &Document,
    old_bytes: &[u8],
    new_bytes: &[u8],
    page_number: u32,
    dpi: f32,
    threshold: u8,
) -> Result<(Vec<[f32; 4]>, f32), AnnotError> {
    let req = TileRequest {
        page_number,
        dpi,
        clip_px: None,
    };
    let old_img = render_engine.render_page(old_bytes, &req)?;
    let new_img = render_engine.render_page(new_bytes, &req)?;

    let w = old_img.width.min(new_img.width);
    let h = old_img.height.min(new_img.height);
    if w == 0 || h == 0 {
        return Ok((Vec::new(), 0.0));
    }

    let cell = 12usize;
    let gx = (w as usize).div_ceil(cell);
    let gy = (h as usize).div_ceil(cell);
    let mut dirty_grid = vec![false; gx * gy];
    let mut changed_px = 0usize;
    let thresh = threshold as i32;

    for y in 0..h {
        for x in 0..w {
            let oi = ((y * old_img.width + x) * 4) as usize;
            let ni = ((y * new_img.width + x) * 4) as usize;
            let dr = (old_img.rgba[oi] as i32 - new_img.rgba[ni] as i32).abs();
            let dg = (old_img.rgba[oi + 1] as i32 - new_img.rgba[ni + 1] as i32).abs();
            let db = (old_img.rgba[oi + 2] as i32 - new_img.rgba[ni + 2] as i32).abs();
            if dr > thresh || dg > thresh || db > thresh {
                changed_px += 1;
                let cx = (x as usize) / cell;
                let cy = (y as usize) / cell;
                dirty_grid[cy * gx + cx] = true;
            }
        }
    }

    let ratio = changed_px as f32 / (w * h) as f32;
    if changed_px == 0 {
        return Ok((Vec::new(), 0.0));
    }

    // BFS ile komşu kirli 12x12 hücreleri dikdörtgen bölgelere kümele
    let mut visited = vec![false; gx * gy];
    let mut px_clusters: Vec<[usize; 4]> = Vec::new();
    let mut queue = VecDeque::new();

    for sy in 0..gy {
        for sx in 0..gx {
            let sidx = sy * gx + sx;
            if !dirty_grid[sidx] || visited[sidx] {
                continue;
            }
            visited[sidx] = true;
            queue.push_back((sx, sy));
            let (mut min_x, mut min_y, mut max_x, mut max_y) = (sx, sy, sx, sy);

            while let Some((cx, cy)) = queue.pop_front() {
                min_x = min_x.min(cx);
                min_y = min_y.min(cy);
                max_x = max_x.max(cx);
                max_y = max_y.max(cy);

                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = cx as i32 + dx;
                        let ny = cy as i32 + dy;
                        if nx >= 0 && nx < gx as i32 && ny >= 0 && ny < gy as i32 {
                            let nidx = (ny as usize) * gx + (nx as usize);
                            if dirty_grid[nidx] && !visited[nidx] {
                                visited[nidx] = true;
                                queue.push_back((nx as usize, ny as usize));
                            }
                        }
                    }
                }
            }

            px_clusters.push([
                min_x * cell,
                min_y * cell,
                ((max_x + 1) * cell).min(w as usize),
                ((max_y + 1) * cell).min(h as usize),
            ]);
        }
    }

    let crop_box = resolve_page_crop_box(old_doc, page_number);
    let page_w = (crop_box[2] - crop_box[0]).abs().max(1.0);
    let page_h = (crop_box[3] - crop_box[1]).abs().max(1.0);

    // Görüntü koordinatı (yukarıdan aşağı) -> PDF sayfa noktası (aşağıdan yukarı) dönüşümü
    let mut pdf_boxes = Vec::with_capacity(px_clusters.len());
    for [px0, py0, px1, py1] in px_clusters {
        let rx0 = crop_box[0] + (px0 as f32 / w as f32) * page_w;
        let rx1 = crop_box[0] + (px1 as f32 / w as f32) * page_w;
        let ry1 = crop_box[3] - (py0 as f32 / h as f32) * page_h;
        let ry0 = crop_box[3] - (py1 as f32 / h as f32) * page_h;
        pdf_boxes.push([rx0, ry0.min(ry1), rx1, ry0.max(ry1)]);
    }

    Ok((pdf_boxes, ratio))
}

fn resolve_page_crop_box(doc: &Document, page_number: u32) -> [f32; 4] {
    let Some(&pid) = doc.get_pages().get(&page_number) else {
        return [0.0, 0.0, 595.28, 841.89];
    };
    let mut cur = Some(pid);
    let mut guard = 0usize;
    while let Some(id) = cur {
        if guard > 32 {
            break;
        }
        guard += 1;
        let Ok(d) = doc.get_dictionary(id) else {
            break;
        };
        for key in [b"CropBox".as_slice(), b"MediaBox".as_slice()] {
            if let Ok(Object::Array(arr)) = d.get(key) {
                if arr.len() >= 4 {
                    let vals: Vec<f32> = arr
                        .iter()
                        .take(4)
                        .filter_map(|o| match o {
                            Object::Real(r) => Some(*r as f32),
                            Object::Integer(i) => Some(*i as f32),
                            _ => None,
                        })
                        .collect();
                    if vals.len() == 4 {
                        return [vals[0], vals[1], vals[2], vals[3]];
                    }
                }
            }
        }
        cur = d.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }
    [0.0, 0.0, 595.28, 841.89]
}

fn merge_adjacent_rects(rects: &[[f32; 4]]) -> Vec<[f32; 4]> {
    if rects.is_empty() {
        return Vec::new();
    }
    let mut sorted = rects.to_vec();
    sorted.sort_by(|a, b| b[3].total_cmp(&a[3]).then_with(|| a[0].total_cmp(&b[0])));
    let mut merged: Vec<[f32; 4]> = Vec::new();
    for r in sorted {
        let cy = (r[1] + r[3]) * 0.5;
        let h = (r[3] - r[1]).max(1.0);
        if let Some(last) = merged.last_mut() {
            let lcy = (last[1] + last[3]) * 0.5;
            let lh = (last[3] - last[1]).max(1.0);
            if (cy - lcy).abs() <= h.max(lh) * 0.55 && r[0] <= last[2] + 18.0 {
                last[0] = last[0].min(r[0]);
                last[1] = last[1].min(r[1]);
                last[2] = last[2].max(r[2]);
                last[3] = last[3].max(r[3]);
                continue;
            }
        }
        merged.push(r);
    }
    merged
}

fn encode_rgba_png(rgba: &[u8], w: u32, h: u32) -> Result<Vec<u8>, AnnotError> {
    let mut out = Vec::new();
    let enc = PngEncoder::new(&mut out);
    enc.write_image(rgba, w, h, ColorType::Rgba8.into())
        .map_err(|e| AnnotError::CompareError(format!("PNG kodlama hatası: {e}")))?;
    Ok(out)
}

fn esc_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

// Re-export BTreeSet usage cleanly for callers if needed without dead warnings
pub(crate) fn _unique_authors<'a>(recs: impl Iterator<Item = &'a str>) -> Vec<String> {
    recs.map(|s| s.to_string())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}
