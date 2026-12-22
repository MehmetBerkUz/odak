use std::path::{Path, PathBuf};

use chrono::Local;
use lopdf::Document;
use odak_core::save_document_atomic;
use odak_fonts::FontRegistry;
use odak_tr_locale::{format_datetime_tr, utf8_csv_with_bom};
use serde::{Deserialize, Serialize};

use crate::compare::write_turkish_lines_to_a4_pdf;
use crate::crud::list_annotations;
use crate::error::AnnotError;
use crate::model::{filter_and_sort_annotations, AnnotationFilter, AnnotationSortBy};

/// Yorum özeti raporu dışa aktarım biçimi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommentSummaryFormat {
    Pdf,
    Html,
    Csv,
}

/// Yorum özeti raporu çıktı özeti.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummaryExportReport {
    pub format: CommentSummaryFormat,
    pub annotation_count: usize,
    pub output_path: PathBuf,
}

/// Belge açıklamalarını ve inceleme yanıtlarını filtrelenmiş/sıralanmış şekilde
/// PDF, HTML veya UTF-8-BOM CSV (noktalı virgül ayraçlı) özet raporu olarak dışa aktarır.
pub fn export_comment_summary(
    doc: &Document,
    doc_title: &str,
    filter: Option<&AnnotationFilter>,
    sort_by: AnnotationSortBy,
    format: CommentSummaryFormat,
    font_registry: &FontRegistry,
    output_path: &Path,
) -> Result<SummaryExportReport, AnnotError> {
    let all = list_annotations(doc, None);
    let filtered = filter_and_sort_annotations(&all, filter, sort_by);

    match format {
        CommentSummaryFormat::Pdf => {
            let mut entries: Vec<(String, bool, [f32; 3], f32)> = Vec::new();
            entries.push((
                "OdakPDF Yorum ve Açıklama Özeti Raporu".to_string(),
                true,
                [0.08, 0.22, 0.52],
                15.0,
            ));
            entries.push((
                format!(
                    "Belge: {}  |  Tarih: {}  |  Toplam Kayıt: {}",
                    doc_title,
                    format_datetime_tr(Local::now().naive_local()),
                    filtered.len()
                ),
                false,
                [0.28, 0.34, 0.42],
                9.5,
            ));

            if filtered.is_empty() {
                entries.push((
                    "Seçili ölçütlere uyan açıklama veya yorum bulunamadı.".to_string(),
                    false,
                    [0.40, 0.45, 0.52],
                    10.5,
                ));
            } else {
                for (i, rec) in filtered.iter().enumerate() {
                    let reply_tag = if rec.in_reply_to_nm.is_some() {
                        " [Yanıt]"
                    } else {
                        ""
                    };
                    let header = format!(
                        "{}. Sayfa {} · {}{} · Durum: {} · Yazar: {}",
                        i + 1,
                        rec.page_number,
                        rec.kind.label_tr(),
                        reply_tag,
                        rec.state.label_tr(),
                        if rec.author.is_empty() {
                            "Belirtilmemiş"
                        } else {
                            &rec.author
                        }
                    );
                    entries.push((header, true, [0.12, 0.26, 0.54], 10.5));
                    let body = if !rec.contents.trim().is_empty() {
                        rec.contents.clone()
                    } else if let Some(disp) = &rec.measure_display {
                        disp.clone()
                    } else if let Some(fname) = &rec.attachment_filename {
                        format!("Ekli dosya: {fname}")
                    } else {
                        "(İçerik metni yok)".to_string()
                    };
                    entries.push((body, false, [0.12, 0.16, 0.22], 9.5));
                }
            }

            let mut out_doc = write_turkish_lines_to_a4_pdf(
                font_registry,
                "OdakPDF Yorum Özeti Raporu",
                &entries,
            )?;
            let rep = save_document_atomic(&mut out_doc, output_path)?;
            Ok(SummaryExportReport {
                format,
                annotation_count: filtered.len(),
                output_path: rep.path,
            })
        }
        CommentSummaryFormat::Html => {
            let mut html = String::with_capacity(4096);
            html.push_str(
                "<!DOCTYPE html>\n<html lang=\"tr\">\n<head>\n<meta charset=\"UTF-8\"/>\n\
                 <title>OdakPDF Yorum Özeti Raporu</title>\n\
                 <style>body{font-family:'Segoe UI',Arial,sans-serif;max-width:960px;margin:24px auto;color:#1e293b;line-height:1.5}\
                 h1{color:#1e3a8a;border-bottom:2px solid #cbd5e1;padding-bottom:8px}\
                 table{width:100%;border-collapse:collapse;margin-top:16px;font-size:13px}\
                 th,td{border:1px solid #cbd5e1;padding:8px 10px;text-align:left;vertical-align:top}\
                 th{background:#f1f5f9;font-weight:600}\
                 .swatch{display:inline-block;width:12px;height:12px;border-radius:3px;border:1px solid #64748b;vertical-align:middle;margin-right:6px}</style>\n</head>\n<body>\n",
            );
            html.push_str(&format!(
                "<h1>OdakPDF Yorum Özeti Raporu</h1>\
                 <p><strong>Belge:</strong> {} &nbsp;|&nbsp; <strong>Oluşturma:</strong> {} &nbsp;|&nbsp; <strong>Toplam Kayıt:</strong> {}</p>\n",
                esc_html(doc_title),
                esc_html(&format_datetime_tr(Local::now().naive_local())),
                filtered.len()
            ));
            html.push_str(
                "<table><thead><tr><th>Sayfa</th><th>Tür</th><th>Yazar</th><th>Durum</th><th>İçerik / Ölçüm</th><th>Tarih</th></tr></thead><tbody>\n",
            );
            for rec in &filtered {
                let swatch = format!(
                    "rgb({},{},{})",
                    (rec.color_rgb[0] * 255.0).round() as u8,
                    (rec.color_rgb[1] * 255.0).round() as u8,
                    (rec.color_rgb[2] * 255.0).round() as u8
                );
                let kind_lbl = if rec.in_reply_to_nm.is_some() {
                    format!("{} (Yanıt)", rec.kind.label_tr())
                } else {
                    rec.kind.label_tr().to_string()
                };
                let content_str = if !rec.contents.is_empty() {
                    rec.contents.as_str()
                } else {
                    rec.measure_display.as_deref().unwrap_or("")
                };
                html.push_str(&format!(
                    "<tr><td>{}</td><td><span class=\"swatch\" style=\"background:{}\"></span>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
                    rec.page_number,
                    swatch,
                    esc_html(&kind_lbl),
                    esc_html(&rec.author),
                    esc_html(rec.state.label_tr()),
                    esc_html(content_str),
                    esc_html(&rec.modified_date)
                ));
            }
            html.push_str("</tbody></table></body>\n</html>\n");
            if let Some(parent) = output_path.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(output_path, html.as_bytes())?;
            Ok(SummaryExportReport {
                format,
                annotation_count: filtered.len(),
                output_path: output_path.to_path_buf(),
            })
        }
        CommentSummaryFormat::Csv => {
            let headers = vec![
                "Sayfa".to_string(),
                "Tür".to_string(),
                "Yazar".to_string(),
                "Konu".to_string(),
                "Durum".to_string(),
                "İçerik".to_string(),
                "Yanıt Bağlantısı".to_string(),
                "Tarih".to_string(),
            ];
            let rows: Vec<Vec<String>> = filtered
                .iter()
                .map(|r| {
                    vec![
                        r.page_number.to_string(),
                        r.kind.label_tr().to_string(),
                        r.author.clone(),
                        r.subject.clone(),
                        r.state.label_tr().to_string(),
                        r.contents.clone(),
                        r.in_reply_to_nm.clone().unwrap_or_default(),
                        r.modified_date.clone(),
                    ]
                })
                .collect();
            let csv_bytes = utf8_csv_with_bom(&headers, &rows, ';');
            if let Some(parent) = output_path.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(output_path, csv_bytes)?;
            Ok(SummaryExportReport {
                format,
                annotation_count: filtered.len(),
                output_path: output_path.to_path_buf(),
            })
        }
    }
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
