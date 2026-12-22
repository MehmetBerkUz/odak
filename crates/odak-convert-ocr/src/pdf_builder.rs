use std::collections::{BTreeMap, HashMap};
use std::io::Write;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Object, ObjectId, Stream};
use odak_core::{pdf_text_object, DocumentTransaction, PdfSession};
use odak_fonts::{
    embed_subset_font_in_tx, encode_shaped_line_to_tj, shape_text_tr, EmbeddedFontHandle,
    FontRegistry, ResolvedFont, ShapedLine,
};
use odak_tr_locale::normalize_nfc;

use crate::error::ConvertOcrError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone)]
pub struct RichRun {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub font_size: f32,
    pub color_rgb: [f32; 3],
    pub font_family: String,
}

impl Default for RichRun {
    fn default() -> Self {
        Self {
            text: String::new(),
            bold: false,
            italic: false,
            font_size: 11.0,
            color_rgb: [0.07, 0.09, 0.14],
            font_family: "Liberation Sans".to_string(),
        }
    }
}

impl RichRun {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone)]
pub struct RichTableCell {
    pub runs: Vec<RichRun>,
    pub col_span: usize,
    pub is_header: bool,
    pub bg_rgb: Option<[f32; 3]>,
}

impl RichTableCell {
    pub fn from_text(text: impl Into<String>, is_header: bool) -> Self {
        let mut run = RichRun::plain(text);
        run.font_size = 9.5;
        run.bold = is_header;
        Self {
            runs: vec![run],
            col_span: 1,
            is_header,
            bg_rgb: if is_header {
                Some([0.92, 0.95, 0.99])
            } else {
                None
            },
        }
    }
}

#[derive(Debug, Clone)]
pub enum RichBlock {
    Heading {
        level: u8,
        runs: Vec<RichRun>,
    },
    Paragraph {
        runs: Vec<RichRun>,
        align: TextAlign,
        space_after_pt: f32,
        is_list_item: bool,
    },
    Table {
        rows: Vec<Vec<RichTableCell>>,
    },
    Image {
        png_bytes: Vec<u8>,
        width_px: u32,
        height_px: u32,
        max_width_pt: Option<f32>,
        align: TextAlign,
    },
    HorizontalRule,
    PageBreak,
}

#[derive(Debug, Clone)]
pub struct RichDocument {
    pub title: String,
    pub page_width_pt: f32,
    pub page_height_pt: f32,
    pub margin_x_pt: f32,
    pub margin_y_pt: f32,
    pub blocks: Vec<RichBlock>,
}

impl Default for RichDocument {
    fn default() -> Self {
        Self {
            title: "OdakPDF Dönüştürülmüş Belge".to_string(),
            page_width_pt: 595.28,
            page_height_pt: 841.89,
            margin_x_pt: 48.0,
            margin_y_pt: 52.0,
            blocks: Vec::new(),
        }
    }
}

/// Sunum (PPTX) slaytı içindeki konumlandırılmış öğe.
#[derive(Debug, Clone)]
pub enum SlideElement {
    TextBox {
        x_pt: f32,
        y_top_pt: f32,
        w_pt: f32,
        h_pt: f32,
        paragraphs: Vec<(Vec<RichRun>, TextAlign)>,
    },
    Table {
        x_pt: f32,
        y_top_pt: f32,
        w_pt: f32,
        rows: Vec<Vec<RichTableCell>>,
    },
    Image {
        x_pt: f32,
        y_top_pt: f32,
        w_pt: f32,
        h_pt: f32,
        png_bytes: Vec<u8>,
    },
}

#[derive(Debug, Clone)]
pub struct RichSlide {
    pub width_pt: f32,
    pub height_pt: f32,
    pub bg_rgb: Option<[f32; 3]>,
    pub elements: Vec<SlideElement>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct FontKey {
    family: String,
    bold: bool,
    italic: bool,
}

impl FontKey {
    fn from_run(run: &RichRun) -> Self {
        Self {
            family: if run.font_family.trim().is_empty() {
                "Liberation Sans".to_string()
            } else {
                run.font_family.trim().to_string()
            },
            bold: run.bold,
            italic: run.italic,
        }
    }
}

#[derive(Debug, Clone)]
struct PositionedSpan {
    x_pt: f32,
    y_pt: f32,
    font_size: f32,
    color_rgb: [f32; 3],
    font_key: FontKey,
    shaped: ShapedLine,
}

#[derive(Debug, Clone)]
enum PageDrawItem {
    FillRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rgb: [f32; 3],
    },
    StrokeRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rgb: [f32; 3],
        line_w: f32,
    },
    Text(PositionedSpan),
    Image {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        png_bytes: Vec<u8>,
    },
}

struct PlannedPage {
    width_pt: f32,
    height_pt: f32,
    items: Vec<PageDrawItem>,
}

struct FontPlanner<'a> {
    registry: &'a FontRegistry,
    resolved: BTreeMap<FontKey, ResolvedFont>,
    used_glyphs: BTreeMap<FontKey, BTreeMap<u16, String>>,
}

impl<'a> FontPlanner<'a> {
    fn new(registry: &'a FontRegistry) -> Self {
        Self {
            registry,
            resolved: BTreeMap::new(),
            used_glyphs: BTreeMap::new(),
        }
    }

    fn collect_text_samples_from_runs(&mut self, runs: &[RichRun], buckets: &mut BTreeMap<FontKey, String>) {
        for r in runs {
            let k = FontKey::from_run(r);
            buckets.entry(k).or_default().push_str(&normalize_nfc(&r.text));
        }
    }

    fn prepare_fonts(&mut self, buckets: BTreeMap<FontKey, String>) -> Result<(), ConvertOcrError> {
        let mut final_buckets = buckets;
        if final_buckets.is_empty() {
            final_buckets.insert(
                FontKey {
                    family: "Liberation Sans".to_string(),
                    bold: false,
                    italic: false,
                },
                "OdakPDF ".to_string(),
            );
        }
        for (key, sample) in final_buckets {
            let probe = if sample.trim().is_empty() {
                "AaBbCcÇçĞğIıİiÖöŞşÜü ".to_string()
            } else {
                format!("{sample} •-")
            };
            let res = self
                .registry
                .resolve_for_text(&key.family, key.bold, key.italic, &probe)?;
            self.resolved.insert(key.clone(), res);
            self.used_glyphs.insert(key, BTreeMap::new());
        }
        Ok(())
    }

    fn shape_and_record(
        &mut self,
        key: &FontKey,
        text: &str,
        font_size: f32,
    ) -> Result<ShapedLine, ConvertOcrError> {
        let res = self.resolved.get(key).ok_or_else(|| {
            ConvertOcrError::Font(odak_fonts::FontError::NotFound(key.family.clone()))
        })?;
        let shaped = shape_text_tr(&res.ttf_bytes, res.face_index, text, font_size)?;
        let map = self.used_glyphs.entry(key.clone()).or_default();
        for g in &shaped.glyphs {
            if !g.text_slice.is_empty() {
                map.entry(g.glyph_id).or_insert_with(|| g.text_slice.clone());
            } else {
                map.entry(g.glyph_id).or_default();
            }
        }
        Ok(shaped)
    }

    fn wrap_runs(
        &mut self,
        runs: &[RichRun],
        max_w: f32,
    ) -> Result<Vec<WrappedRichLine>, ConvertOcrError> {
        let safe_w = max_w.max(36.0);
        // Parçacıklar: explicit newline veya sözcük
        enum Piece {
            Newline,
            Word {
                text: String,
                leading_space: bool,
                key: FontKey,
                size: f32,
                color: [f32; 3],
            },
        }

        let mut pieces = Vec::new();
        let mut pending_space = false;
        for run in runs {
            let nfc = normalize_nfc(&run.text);
            let key = FontKey::from_run(run);
            let parts: Vec<&str> = nfc.split('\n').collect();
            for (li, line_part) in parts.iter().enumerate() {
                if li > 0 {
                    pieces.push(Piece::Newline);
                    pending_space = false;
                }
                let s = line_part.trim_end_matches('\r');
                if s.is_empty() {
                    continue;
                }
                let starts_ws = s.starts_with(char::is_whitespace);
                let ends_ws = s.ends_with(char::is_whitespace);
                let words: Vec<&str> = s.split_whitespace().collect();
                for (wi, w) in words.iter().enumerate() {
                    let has_lead = if wi == 0 {
                        pending_space || starts_ws
                    } else {
                        true
                    };
                    pieces.push(Piece::Word {
                        text: (*w).to_string(),
                        leading_space: has_lead,
                        key: key.clone(),
                        size: run.font_size.max(6.0),
                        color: run.color_rgb,
                    });
                }
                pending_space = ends_ws;
            }
        }

        let mut lines: Vec<WrappedRichLine> = Vec::new();
        let mut cur_spans: Vec<(String, FontKey, f32, [f32; 3])> = Vec::new();
        let mut cur_w = 0.0f32;
        let mut cur_max_fs = 10.0f32;

        let flush_line = |spans: &mut Vec<(String, FontKey, f32, [f32; 3])>,
                          lines_out: &mut Vec<WrappedRichLine>,
                          planner: &mut FontPlanner<'_>,
                          fallback_fs: f32|
         -> Result<(), ConvertOcrError> {
            if spans.is_empty() {
                lines_out.push((fallback_fs * 1.25, Vec::new()));
                return Ok(());
            }
            let mut shaped_row = Vec::with_capacity(spans.len());
            let mut max_fs = fallback_fs;
            let mut total_w = 0.0f32;
            for (txt, k, fs, col) in spans.drain(..) {
                max_fs = max_fs.max(fs);
                let sh = planner.shape_and_record(&k, &txt, fs)?;
                total_w += sh.width_pt;
                shaped_row.push((sh, k, fs, col));
            }
            let _ = total_w;
            lines_out.push((max_fs * 1.38, shaped_row));
            Ok(())
        };

        for piece in pieces {
            match piece {
                Piece::Newline => {
                    flush_line(&mut cur_spans, &mut lines, self, cur_max_fs)?;
                    cur_w = 0.0;
                }
                Piece::Word {
                    text,
                    leading_space,
                    key,
                    size,
                    color,
                } => {
                    cur_max_fs = cur_max_fs.max(size);
                    let space_w = if !cur_spans.is_empty() && leading_space {
                        self.shape_and_record(&key, " ", size)?.width_pt
                    } else {
                        0.0
                    };
                    let word_sh = self.shape_and_record(&key, &text, size)?;
                    if !cur_spans.is_empty() && cur_w + space_w + word_sh.width_pt > safe_w {
                        flush_line(&mut cur_spans, &mut lines, self, cur_max_fs)?;
                        cur_w = 0.0;
                    }

                    // Tek sözcük satıra sığmıyorsa karakter sınırından böl
                    if word_sh.width_pt > safe_w {
                        if !cur_spans.is_empty() {
                            flush_line(&mut cur_spans, &mut lines, self, cur_max_fs)?;
                            cur_w = 0.0;
                        }
                        let mut chunk = String::new();
                        for ch in text.chars() {
                            let mut cand = chunk.clone();
                            cand.push(ch);
                            let sh = self.shape_and_record(&key, &cand, size)?;
                            if sh.width_pt > safe_w && !chunk.is_empty() {
                                cur_spans.push((std::mem::take(&mut chunk), key.clone(), size, color));
                                flush_line(&mut cur_spans, &mut lines, self, cur_max_fs)?;
                                cur_w = 0.0;
                            }
                            chunk.push(ch);
                        }
                        if !chunk.is_empty() {
                            let sh = self.shape_and_record(&key, &chunk, size)?;
                            cur_w = sh.width_pt;
                            cur_spans.push((chunk, key, size, color));
                        }
                        continue;
                    }

                    let prefix = if !cur_spans.is_empty() && leading_space {
                        " "
                    } else {
                        ""
                    };
                    let added_w = space_w + word_sh.width_pt;
                    if let Some(last) = cur_spans.last_mut() {
                        if last.1 == key
                            && (last.2 - size).abs() < 0.1
                            && last.3 == color
                        {
                            last.0.push_str(prefix);
                            last.0.push_str(&text);
                        } else {
                            cur_spans.push((format!("{prefix}{text}"), key, size, color));
                        }
                    } else {
                        cur_spans.push((text, key, size, color));
                    }
                    cur_w += added_w;
                }
            }
        }

        if !cur_spans.is_empty() || lines.is_empty() {
            flush_line(&mut cur_spans, &mut lines, self, cur_max_fs)?;
        }

        Ok(lines)
    }
}

/// Zengin belge ağacını (`RichDocument`) gerçek alt-kümelenmiş Türkçe Unicode PDF oturumuna dönüştürür.
pub fn render_rich_document_to_session(
    doc_spec: &RichDocument,
    registry: &FontRegistry,
) -> Result<PdfSession, ConvertOcrError> {
    let mut planner = FontPlanner::new(registry);
    let mut text_buckets: BTreeMap<FontKey, String> = BTreeMap::new();
    for b in &doc_spec.blocks {
        match b {
            RichBlock::Heading { runs, .. } | RichBlock::Paragraph { runs, .. } => {
                planner.collect_text_samples_from_runs(runs, &mut text_buckets);
            }
            RichBlock::Table { rows } => {
                for row in rows {
                    for cell in row {
                        planner.collect_text_samples_from_runs(&cell.runs, &mut text_buckets);
                    }
                }
            }
            _ => {}
        }
    }
    planner.prepare_fonts(text_buckets)?;

    let page_w = doc_spec.page_width_pt.max(200.0);
    let page_h = doc_spec.page_height_pt.max(200.0);
    let mx = doc_spec.margin_x_pt.max(20.0).min(page_w * 0.35);
    let my = doc_spec.margin_y_pt.max(20.0).min(page_h * 0.35);
    let usable_w = (page_w - mx * 2.0).max(60.0);
    let bottom_limit = my;

    let mut pages: Vec<PlannedPage> = vec![PlannedPage {
        width_pt: page_w,
        height_pt: page_h,
        items: Vec::new(),
    }];
    let mut cursor_y = page_h - my;

    let new_page = |pages: &mut Vec<PlannedPage>, cursor_y: &mut f32| {
        pages.push(PlannedPage {
            width_pt: page_w,
            height_pt: page_h,
            items: Vec::new(),
        });
        *cursor_y = page_h - my;
    };

    for block in &doc_spec.blocks {
        match block {
            RichBlock::PageBreak => {
                if !pages.last().is_some_and(|p| p.items.is_empty()) {
                    new_page(&mut pages, &mut cursor_y);
                }
            }
            RichBlock::HorizontalRule => {
                if cursor_y - 14.0 < bottom_limit {
                    new_page(&mut pages, &mut cursor_y);
                }
                pages.last_mut().unwrap().items.push(PageDrawItem::FillRect {
                    x: mx,
                    y: cursor_y - 6.0,
                    w: usable_w,
                    h: 0.75,
                    rgb: [0.75, 0.78, 0.84],
                });
                cursor_y -= 14.0;
            }
            RichBlock::Heading { level, runs } => {
                let target_size = match level {
                    1 => 18.0f32,
                    2 => 14.0f32,
                    _ => 12.0f32,
                };
                let styled: Vec<RichRun> = runs
                    .iter()
                    .map(|r| {
                        let mut c = r.clone();
                        c.bold = true;
                        if (c.font_size - 11.0).abs() < 0.2 {
                            c.font_size = target_size;
                        }
                        c
                    })
                    .collect();
                cursor_y -= 4.0;
                let lines = planner.wrap_runs(&styled, usable_w)?;
                emit_lines_paginated(
                    &lines,
                    mx,
                    usable_w,
                    TextAlign::Left,
                    my,
                    page_h,
                    page_w,
                    &mut pages,
                    &mut cursor_y,
                );
                cursor_y -= 6.0;
            }
            RichBlock::Paragraph {
                runs,
                align,
                space_after_pt,
                is_list_item,
            } => {
                let mut adjusted = runs.clone();
                if *is_list_item {
                    let first_key = adjusted
                        .first()
                        .cloned()
                        .unwrap_or_else(|| RichRun::plain(""));
                    adjusted.insert(
                        0,
                        RichRun {
                            text: "• ".to_string(),
                            bold: true,
                            italic: false,
                            font_size: first_key.font_size,
                            color_rgb: first_key.color_rgb,
                            font_family: first_key.font_family,
                        },
                    );
                }
                let indent = if *is_list_item { 12.0 } else { 0.0 };
                let lines = planner.wrap_runs(&adjusted, (usable_w - indent).max(40.0))?;
                emit_lines_paginated(
                    &lines,
                    mx + indent,
                    (usable_w - indent).max(40.0),
                    *align,
                    my,
                    page_h,
                    page_w,
                    &mut pages,
                    &mut cursor_y,
                );
                cursor_y -= space_after_pt.max(0.0);
            }
            RichBlock::Image {
                png_bytes,
                width_px,
                height_px,
                max_width_pt,
                align,
            } => {
                if *width_px == 0 || *height_px == 0 {
                    continue;
                }
                let nat_w = (*width_px as f32) * 0.75;
                let nat_h = (*height_px as f32) * 0.75;
                let max_w = max_width_pt.unwrap_or(usable_w).min(usable_w);
                let max_h = (page_h - my * 2.0).max(80.0);
                let scale = (max_w / nat_w.max(1.0)).min(max_h / nat_h.max(1.0)).min(1.0);
                let draw_w = (nat_w * scale).max(16.0);
                let draw_h = (nat_h * scale).max(16.0);

                if cursor_y - draw_h < bottom_limit {
                    new_page(&mut pages, &mut cursor_y);
                }
                let x = match align {
                    TextAlign::Left => mx,
                    TextAlign::Center => mx + (usable_w - draw_w) * 0.5,
                    TextAlign::Right => mx + (usable_w - draw_w),
                };
                pages.last_mut().unwrap().items.push(PageDrawItem::Image {
                    x,
                    y: cursor_y - draw_h,
                    w: draw_w,
                    h: draw_h,
                    png_bytes: png_bytes.clone(),
                });
                cursor_y -= draw_h + 10.0;
            }
            RichBlock::Table { rows } => {
                emit_table_paginated(
                    rows,
                    &mut planner,
                    mx,
                    usable_w,
                    my,
                    page_w,
                    page_h,
                    &mut pages,
                    &mut cursor_y,
                )?;
            }
        }
    }

    build_pdf_session_from_planned(&pages, &planner, &doc_spec.title, registry)
}

/// Konumlandırılmış sunum slaytlarını (`PPTX` gibi) PDF oturumuna dönüştürür.
pub fn render_slides_to_session(
    slides: &[RichSlide],
    title: &str,
    registry: &FontRegistry,
) -> Result<PdfSession, ConvertOcrError> {
    if slides.is_empty() {
        return Ok(PdfSession::create_blank(720.0, 540.0));
    }

    let mut planner = FontPlanner::new(registry);
    let mut text_buckets: BTreeMap<FontKey, String> = BTreeMap::new();
    for s in slides {
        for el in &s.elements {
            match el {
                SlideElement::TextBox { paragraphs, .. } => {
                    for (runs, _) in paragraphs {
                        planner.collect_text_samples_from_runs(runs, &mut text_buckets);
                    }
                }
                SlideElement::Table { rows, .. } => {
                    for row in rows {
                        for cell in row {
                            planner.collect_text_samples_from_runs(&cell.runs, &mut text_buckets);
                        }
                    }
                }
                SlideElement::Image { .. } => {}
            }
        }
    }
    planner.prepare_fonts(text_buckets)?;

    let mut pages = Vec::with_capacity(slides.len());
    for slide in slides {
        let sw = slide.width_pt.max(144.0);
        let sh = slide.height_pt.max(144.0);
        let mut items = Vec::new();
        if let Some(bg) = slide.bg_rgb {
            items.push(PageDrawItem::FillRect {
                x: 0.0,
                y: 0.0,
                w: sw,
                h: sh,
                rgb: bg,
            });
        }

        for el in &slide.elements {
            match el {
                SlideElement::Image {
                    x_pt,
                    y_top_pt,
                    w_pt,
                    h_pt,
                    png_bytes,
                } => {
                    let y = (sh - y_top_pt - h_pt).max(0.0);
                    items.push(PageDrawItem::Image {
                        x: *x_pt,
                        y,
                        w: *w_pt,
                        h: *h_pt,
                        png_bytes: png_bytes.clone(),
                    });
                }
                SlideElement::TextBox {
                    x_pt,
                    y_top_pt,
                    w_pt,
                    h_pt: _,
                    paragraphs,
                } => {
                    let mut cur_y = sh - *y_top_pt;
                    for (runs, align) in paragraphs {
                        let lines = planner.wrap_runs(runs, w_pt.max(40.0))?;
                        for (lh, spans) in lines {
                            let avg_fs = spans.first().map(|s| s.2).unwrap_or(12.0);
                            cur_y -= lh;
                            let base_y = cur_y + (lh - avg_fs) * 0.35;
                            let total_w: f32 = spans.iter().map(|s| s.0.width_pt).sum();
                            let mut x = match align {
                                TextAlign::Left => *x_pt,
                                TextAlign::Center => *x_pt + (w_pt - total_w).max(0.0) * 0.5,
                                TextAlign::Right => *x_pt + (w_pt - total_w).max(0.0),
                            };
                            for (shaped, key, fs, col) in spans {
                                items.push(PageDrawItem::Text(PositionedSpan {
                                    x_pt: x,
                                    y_pt: base_y,
                                    font_size: fs,
                                    color_rgb: col,
                                    font_key: key,
                                    shaped: shaped.clone(),
                                }));
                                x += shaped.width_pt;
                            }
                        }
                        cur_y -= 4.0;
                    }
                }
                SlideElement::Table {
                    x_pt,
                    y_top_pt,
                    w_pt,
                    rows,
                } => {
                    let mut tmp_pages = vec![PlannedPage {
                        width_pt: sw,
                        height_pt: sh,
                        items: Vec::new(),
                    }];
                    let mut cy = sh - *y_top_pt;
                    emit_table_paginated(
                        rows,
                        &mut planner,
                        *x_pt,
                        w_pt.max(80.0),
                        12.0,
                        sw,
                        sh,
                        &mut tmp_pages,
                        &mut cy,
                    )?;
                    if let Some(first) = tmp_pages.into_iter().next() {
                        items.extend(first.items);
                    }
                }
            }
        }

        pages.push(PlannedPage {
            width_pt: sw,
            height_pt: sh,
            items,
        });
    }

    build_pdf_session_from_planned(&pages, &planner, title, registry)
}

type WrappedRichLine = (f32, Vec<(ShapedLine, FontKey, f32, [f32; 3])>);

#[allow(clippy::too_many_arguments)]
fn emit_lines_paginated(
    lines: &[WrappedRichLine],
    x_origin: f32,
    box_w: f32,
    align: TextAlign,
    margin_y: f32,
    page_h: f32,
    page_w: f32,
    pages: &mut Vec<PlannedPage>,
    cursor_y: &mut f32,
) {
    for (lh, spans) in lines {
        if *cursor_y - lh < margin_y {
            pages.push(PlannedPage {
                width_pt: page_w,
                height_pt: page_h,
                items: Vec::new(),
            });
            *cursor_y = page_h - margin_y;
        }
        let max_fs = spans.iter().map(|s| s.2).fold(10.0f32, f32::max);
        *cursor_y -= lh;
        let baseline_y = *cursor_y + (*lh - max_fs) * 0.35;
        let total_w: f32 = spans.iter().map(|s| s.0.width_pt).sum();
        let mut x = match align {
            TextAlign::Left => x_origin,
            TextAlign::Center => x_origin + (box_w - total_w).max(0.0) * 0.5,
            TextAlign::Right => x_origin + (box_w - total_w).max(0.0),
        };
        let page = pages.last_mut().unwrap();
        for (shaped, key, fs, col) in spans {
            page.items.push(PageDrawItem::Text(PositionedSpan {
                x_pt: x,
                y_pt: baseline_y,
                font_size: *fs,
                color_rgb: *col,
                font_key: key.clone(),
                shaped: shaped.clone(),
            }));
            x += shaped.width_pt;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_table_paginated(
    rows: &[Vec<RichTableCell>],
    planner: &mut FontPlanner<'_>,
    mx: f32,
    usable_w: f32,
    my: f32,
    page_w: f32,
    page_h: f32,
    pages: &mut Vec<PlannedPage>,
    cursor_y: &mut f32,
) -> Result<(), ConvertOcrError> {
    if rows.is_empty() {
        return Ok(());
    }
    let ncols = rows
        .iter()
        .map(|r| r.iter().map(|c| c.col_span.max(1)).sum::<usize>())
        .max()
        .unwrap_or(1)
        .max(1);
    let col_w = usable_w / ncols as f32;
    let pad_x = 4.0f32;
    let pad_y = 4.0f32;

    for row in rows {
        let mut cell_layouts = Vec::with_capacity(row.len());
        let mut row_h = 18.0f32;
        let mut col_idx = 0usize;

        for cell in row {
            let span = cell.col_span.max(1).min(ncols.saturating_sub(col_idx).max(1));
            let cw = col_w * span as f32;
            let wrapped = planner.wrap_runs(&cell.runs, (cw - pad_x * 2.0).max(20.0))?;
            let content_h: f32 = wrapped.iter().map(|(lh, _)| *lh).sum();
            row_h = row_h.max(content_h + pad_y * 2.0);
            cell_layouts.push((col_idx, cw, cell, wrapped));
            col_idx += span;
        }

        if *cursor_y - row_h < my {
            pages.push(PlannedPage {
                width_pt: page_w,
                height_pt: page_h,
                items: Vec::new(),
            });
            *cursor_y = page_h - my;
        }

        let row_top = *cursor_y;
        let row_bot = row_top - row_h;
        let page = pages.last_mut().unwrap();

        for (c_start, cw, cell, wrapped) in cell_layouts {
            let cx = mx + col_w * c_start as f32;
            let fill = cell
                .bg_rgb
                .or_else(|| cell.is_header.then_some([0.92, 0.95, 0.99]));
            if let Some(bg) = fill {
                page.items.push(PageDrawItem::FillRect {
                    x: cx,
                    y: row_bot,
                    w: cw,
                    h: row_h,
                    rgb: bg,
                });
            }
            page.items.push(PageDrawItem::StrokeRect {
                x: cx,
                y: row_bot,
                w: cw,
                h: row_h,
                rgb: [0.68, 0.72, 0.78],
                line_w: 0.5,
            });

            let mut cy = row_top - pad_y;
            for (lh, spans) in wrapped {
                let max_fs = spans.iter().map(|s| s.2).fold(9.5f32, f32::max);
                cy -= lh;
                let base_y = cy + (lh - max_fs) * 0.35;
                let mut tx = cx + pad_x;
                for (shaped, key, fs, col) in spans {
                    page.items.push(PageDrawItem::Text(PositionedSpan {
                        x_pt: tx,
                        y_pt: base_y,
                        font_size: fs,
                        color_rgb: col,
                        font_key: key,
                        shaped: shaped.clone(),
                    }));
                    tx += shaped.width_pt;
                }
            }
        }
        *cursor_y = row_bot;
    }

    *cursor_y -= 8.0;
    Ok(())
}

fn build_pdf_session_from_planned(
    pages: &[PlannedPage],
    planner: &FontPlanner<'_>,
    title: &str,
    _registry: &FontRegistry,
) -> Result<PdfSession, ConvertOcrError> {
    let mut work = PdfSession::create_blank(595.28, 841.89);

    work.apply_mutation_with::<_, _, ConvertOcrError>("Dönüştürülmüş PDF oluştur", |tx| {
        let root_pages_id = resolve_root_pages_id_tx(tx)?;

        // Kullanılan tüm benzersiz yazıtiplerini bir kez alt-kümele ve göm
        let mut embedded_fonts: HashMap<FontKey, EmbeddedFontHandle> = HashMap::new();
        for (idx, (key, resolved)) in planner.resolved.iter().enumerate() {
            let empty = BTreeMap::new();
            let used = planner.used_glyphs.get(key).unwrap_or(&empty);
            let res_name = format!("F_ODAK_{}", idx + 1);
            let handle = embed_subset_font_in_tx(tx, resolved, used, res_name)?;
            embedded_fonts.insert(key.clone(), handle);
        }

        let mut page_ids = Vec::with_capacity(pages.len());
        let mut img_cache: HashMap<Vec<u8>, ObjectId> = HashMap::new();

        for plan in pages {
            let mut ops: Vec<Operation> = Vec::new();
            let mut used_fonts_on_page: HashMap<String, ObjectId> = HashMap::new();
            let mut page_xobjs: HashMap<String, ObjectId> = HashMap::new();
            let mut img_counter = 1usize;

            // İlk geçiş: dikdörtgenler ve görseller, sonra metinler (böylece dolgu metni gizlemez)
            for item in &plan.items {
                match item {
                    PageDrawItem::FillRect { x, y, w, h, rgb } => {
                        ops.push(Operation::new("q", vec![]));
                        ops.push(Operation::new(
                            "rg",
                            vec![
                                Object::Real(rgb[0] as f64),
                                Object::Real(rgb[1] as f64),
                                Object::Real(rgb[2] as f64),
                            ],
                        ));
                        ops.push(Operation::new(
                            "re",
                            vec![
                                Object::Real(*x as f64),
                                Object::Real(*y as f64),
                                Object::Real(*w as f64),
                                Object::Real(*h as f64),
                            ],
                        ));
                        ops.push(Operation::new("f", vec![]));
                        ops.push(Operation::new("Q", vec![]));
                    }
                    PageDrawItem::StrokeRect {
                        x,
                        y,
                        w,
                        h,
                        rgb,
                        line_w,
                    } => {
                        ops.push(Operation::new("q", vec![]));
                        ops.push(Operation::new(
                            "RG",
                            vec![
                                Object::Real(rgb[0] as f64),
                                Object::Real(rgb[1] as f64),
                                Object::Real(rgb[2] as f64),
                            ],
                        ));
                        ops.push(Operation::new("w", vec![Object::Real(*line_w as f64)]));
                        ops.push(Operation::new(
                            "re",
                            vec![
                                Object::Real(*x as f64),
                                Object::Real(*y as f64),
                                Object::Real(*w as f64),
                                Object::Real(*h as f64),
                            ],
                        ));
                        ops.push(Operation::new("S", vec![]));
                        ops.push(Operation::new("Q", vec![]));
                    }
                    PageDrawItem::Image {
                        x,
                        y,
                        w,
                        h,
                        png_bytes,
                    } => {
                        let xid = if let Some(&existing) = img_cache.get(png_bytes) {
                            existing
                        } else {
                            let dyn_img = image::load_from_memory(png_bytes)?;
                            let id = embed_png_xobject_in_tx(tx, &dyn_img)?;
                            img_cache.insert(png_bytes.clone(), id);
                            id
                        };
                        let name = format!("Im{img_counter}");
                        img_counter += 1;
                        page_xobjs.insert(name.clone(), xid);
                        ops.push(Operation::new("q", vec![]));
                        ops.push(Operation::new(
                            "cm",
                            vec![
                                Object::Real(*w as f64),
                                0.into(),
                                0.into(),
                                Object::Real(*h as f64),
                                Object::Real(*x as f64),
                                Object::Real(*y as f64),
                            ],
                        ));
                        ops.push(Operation::new("Do", vec![Object::Name(name.into_bytes())]));
                        ops.push(Operation::new("Q", vec![]));
                    }
                    PageDrawItem::Text(_) => {}
                }
            }

            let has_text = plan
                .items
                .iter()
                .any(|i| matches!(i, PageDrawItem::Text(_)));
            if has_text {
                ops.push(Operation::new("BT", vec![]));
                for item in &plan.items {
                    if let PageDrawItem::Text(sp) = item {
                        if let Some(handle) = embedded_fonts.get(&sp.font_key) {
                            used_fonts_on_page
                                .insert(handle.resource_name.clone(), handle.font_obj_id);
                            ops.push(Operation::new(
                                "rg",
                                vec![
                                    Object::Real(sp.color_rgb[0] as f64),
                                    Object::Real(sp.color_rgb[1] as f64),
                                    Object::Real(sp.color_rgb[2] as f64),
                                ],
                            ));
                            ops.push(Operation::new(
                                "Tf",
                                vec![
                                    Object::Name(handle.resource_name.as_bytes().to_vec()),
                                    Object::Real(sp.font_size as f64),
                                ],
                            ));
                            ops.push(Operation::new(
                                "Tm",
                                vec![
                                    1.into(),
                                    0.into(),
                                    0.into(),
                                    1.into(),
                                    Object::Real(sp.x_pt as f64),
                                    Object::Real(sp.y_pt as f64),
                                ],
                            ));
                            ops.push(Operation::new(
                                "TJ",
                                vec![encode_shaped_line_to_tj(&sp.shaped, handle)],
                            ));
                        }
                    }
                }
                ops.push(Operation::new("ET", vec![]));
            }

            let raw = (Content { operations: ops })
                .encode()
                .map_err(|e| odak_core::CoreError::PdfParse(e.to_string()))?;
            let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
            enc.write_all(&raw)?;
            let compressed = enc.finish()?;
            let mut c_dict = Dictionary::new();
            c_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
            let content_id = tx.add_object(Stream::new(c_dict, compressed));

            let mut res_dict = Dictionary::new();
            if !used_fonts_on_page.is_empty() {
                let mut f_dict = Dictionary::new();
                for (name, fid) in used_fonts_on_page {
                    f_dict.set(name.into_bytes(), Object::Reference(fid));
                }
                res_dict.set("Font", Object::Dictionary(f_dict));
            }
            if !page_xobjs.is_empty() {
                let mut x_dict = Dictionary::new();
                for (name, xid) in page_xobjs {
                    x_dict.set(name.into_bytes(), Object::Reference(xid));
                }
                res_dict.set("XObject", Object::Dictionary(x_dict));
            }
            let res_id = tx.add_object(res_dict);

            let media_box = vec![
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(plan.width_pt as f64),
                Object::Real(plan.height_pt as f64),
            ];
            let mut page_dict = Dictionary::new();
            page_dict.set("Type", Object::Name(b"Page".to_vec()));
            page_dict.set("Parent", Object::Reference(root_pages_id));
            page_dict.set("MediaBox", Object::Array(media_box.clone()));
            page_dict.set("CropBox", Object::Array(media_box));
            page_dict.set("Resources", Object::Reference(res_id));
            page_dict.set("Contents", Object::Reference(content_id));
            page_ids.push(tx.add_object(page_dict));
        }

        let kids_refs: Vec<Object> = page_ids.iter().map(|&id| Object::Reference(id)).collect();
        let count = page_ids.len() as i64;
        let pages_dict = tx.get_object_mut(root_pages_id)?.as_dict_mut().unwrap();
        pages_dict.set("Kids", Object::Array(kids_refs));
        pages_dict.set("Count", Object::Integer(count));

        if let Some(Object::Reference(info_id)) = tx.doc().trailer.get(b"Info").ok().cloned() {
            if let Ok(Object::Dictionary(info_dict)) = tx.get_object_mut(info_id) {
                info_dict.set("Title", pdf_text_object(title));
                info_dict.set("Creator", pdf_text_object("OdakPDF"));
                info_dict.set("Producer", pdf_text_object("OdakPDF Dönüştürme Motoru"));
            }
        }
        Ok(())
    })?;

    let bytes = work.to_bytes()?;
    let mut fresh = PdfSession::from_bytes(&bytes)?;
    fresh.dirty = true;
    Ok(fresh)
}

fn resolve_root_pages_id_tx(tx: &DocumentTransaction<'_>) -> Result<ObjectId, ConvertOcrError> {
    let root_id = tx
        .doc()
        .trailer
        .get(b"Root")
        .ok()
        .and_then(|o| o.as_reference().ok())
        .ok_or_else(|| odak_core::CoreError::PdfParse("Catalog (/Root) bulunamadı.".into()))?;
    let cat = tx.doc().get_dictionary(root_id)?;
    let pages_id = cat
        .get(b"Pages")
        .ok()
        .and_then(|o| o.as_reference().ok())
        .ok_or_else(|| odak_core::CoreError::PdfParse("/Pages kökü bulunamadı.".into()))?;
    Ok(pages_id)
}

pub fn embed_png_xobject_in_tx(
    tx: &mut DocumentTransaction<'_>,
    dyn_img: &image::DynamicImage,
) -> Result<ObjectId, ConvertOcrError> {
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut rgb_raw = Vec::with_capacity((w * h * 3) as usize);
    let mut alpha_raw = Vec::with_capacity((w * h) as usize);
    let mut has_alpha = false;

    for px in rgba.pixels() {
        rgb_raw.push(px[0]);
        rgb_raw.push(px[1]);
        rgb_raw.push(px[2]);
        alpha_raw.push(px[3]);
        if px[3] < 255 {
            has_alpha = true;
        }
    }

    let mut enc_rgb = ZlibEncoder::new(Vec::new(), Compression::default());
    enc_rgb.write_all(&rgb_raw)?;
    let comp_rgb = enc_rgb.finish()?;

    let mut img_dict = Dictionary::new();
    img_dict.set("Type", Object::Name(b"XObject".to_vec()));
    img_dict.set("Subtype", Object::Name(b"Image".to_vec()));
    img_dict.set("Width", Object::Integer(w as i64));
    img_dict.set("Height", Object::Integer(h as i64));
    img_dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    img_dict.set("BitsPerComponent", Object::Integer(8));
    img_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));

    if has_alpha {
        let mut enc_a = ZlibEncoder::new(Vec::new(), Compression::default());
        enc_a.write_all(&alpha_raw)?;
        let comp_a = enc_a.finish()?;
        let mut smask_dict = Dictionary::new();
        smask_dict.set("Type", Object::Name(b"XObject".to_vec()));
        smask_dict.set("Subtype", Object::Name(b"Image".to_vec()));
        smask_dict.set("Width", Object::Integer(w as i64));
        smask_dict.set("Height", Object::Integer(h as i64));
        smask_dict.set("ColorSpace", Object::Name(b"DeviceGray".to_vec()));
        smask_dict.set("BitsPerComponent", Object::Integer(8));
        smask_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
        let smask_id = tx.add_object(Stream::new(smask_dict, comp_a));
        img_dict.set("SMask", Object::Reference(smask_id));
    }

    Ok(tx.add_object(Stream::new(img_dict, comp_rgb)))
}
