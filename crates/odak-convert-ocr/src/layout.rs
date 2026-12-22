use std::collections::HashSet;
use std::io::Cursor;

use image::codecs::png::PngEncoder;
use image::{ColorType, DynamicImage, GenericImageView, ImageEncoder, ImageFormat, RgbaImage};
use lopdf::{Document, Object, ObjectId};
use odak_pages::parse_page_range_expression;
use odak_render::{extract_page_text, TextSpan};
use odak_stream_editor::{parse_page_editable_model, EditableImage, EditablePath, PageEditableModel};
use odak_tr_locale::normalize_nfc;

use crate::error::ConvertOcrError;

/// "1-3, 5" biçimindeki sayfa aralığını 1-tabanlı sıralı sayfa numaralarına çözer.
/// `None` veya boş dize tüm sayfaları döndürür.
pub fn parse_page_range_spec(
    spec: Option<&str>,
    total_pages: u32,
) -> Result<Vec<u32>, ConvertOcrError> {
    if total_pages == 0 {
        return Err(ConvertOcrError::InvalidParams(
            "Belgede işlenecek sayfa yok.".into(),
        ));
    }
    match spec.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok((1..=total_pages).collect()),
        Some(expr) => Ok(parse_page_range_expression(expr, total_pages)?),
    }
}

#[derive(Debug, Clone)]
pub struct LayoutRun {
    pub text: String,
    pub font_size: f32,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Debug, Clone)]
pub struct LayoutSegment {
    pub bbox: [f32; 4],
    pub runs: Vec<LayoutRun>,
    pub text: String,
    pub font_size: f32,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Debug, Clone)]
pub struct LayoutLine {
    pub bbox: [f32; 4],
    pub baseline_y: f32,
    pub font_size: f32,
    pub segments: Vec<LayoutSegment>,
    pub full_text: String,
}

#[derive(Debug, Clone)]
pub struct DetectedTable {
    pub bbox: [f32; 4],
    pub rows: Vec<Vec<String>>,
    pub col_widths_pt: Vec<f32>,
    pub has_header: bool,
}

#[derive(Debug, Clone)]
pub struct ExtractedPageImage {
    pub bbox: [f32; 4],
    pub width_px: u32,
    pub height_px: u32,
    pub png_bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub enum LayoutBlock {
    Heading {
        level: u8,
        bbox: [f32; 4],
        runs: Vec<LayoutRun>,
        text: String,
    },
    Paragraph {
        bbox: [f32; 4],
        runs: Vec<LayoutRun>,
        text: String,
        font_size: f32,
    },
    ListItem {
        bbox: [f32; 4],
        runs: Vec<LayoutRun>,
        text: String,
        font_size: f32,
    },
    Table(DetectedTable),
    Image(ExtractedPageImage),
}

impl LayoutBlock {
    pub fn top_y(&self) -> f32 {
        match self {
            Self::Heading { bbox, .. }
            | Self::Paragraph { bbox, .. }
            | Self::ListItem { bbox, .. } => bbox[3],
            Self::Table(t) => t.bbox[3],
            Self::Image(i) => i.bbox[3],
        }
    }

    pub fn left_x(&self) -> f32 {
        match self {
            Self::Heading { bbox, .. }
            | Self::Paragraph { bbox, .. }
            | Self::ListItem { bbox, .. } => bbox[0],
            Self::Table(t) => t.bbox[0],
            Self::Image(i) => i.bbox[0],
        }
    }
}

#[derive(Debug, Clone)]
pub struct PageLayout {
    pub page_number: u32,
    pub width_pt: f32,
    pub height_pt: f32,
    pub lines: Vec<LayoutLine>,
    pub tables: Vec<DetectedTable>,
    pub images: Vec<ExtractedPageImage>,
    pub blocks: Vec<LayoutBlock>,
}

pub fn page_dimensions_pt(doc: &Document, page_id: ObjectId) -> (f32, f32) {
    let read_box = |key: &[u8]| -> Option<[f32; 4]> {
        let mut cur = Some(page_id);
        for _ in 0..32 {
            let id = cur?;
            let dict = doc.get_dictionary(id).ok()?;
            if let Ok(obj) = dict.get(key) {
                let arr = match obj {
                    Object::Reference(rid) => doc.get_object(*rid).ok().and_then(|o| o.as_array().ok()),
                    Object::Array(a) => Some(a),
                    _ => None,
                };
                if let Some(arr) = arr {
                    if arr.len() >= 4 {
                        let f = |o: &Object| match o {
                            Object::Real(v) => Some(*v as f32),
                            Object::Integer(v) => Some(*v as f32),
                            _ => None,
                        };
                        if let (Some(a), Some(b), Some(c), Some(d)) =
                            (f(&arr[0]), f(&arr[1]), f(&arr[2]), f(&arr[3]))
                        {
                            return Some([a.min(c), b.min(d), a.max(c), b.max(d)]);
                        }
                    }
                }
            }
            cur = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
        }
        None
    };

    let b = read_box(b"CropBox")
        .or_else(|| read_box(b"MediaBox"))
        .unwrap_or([0.0, 0.0, 595.28, 841.89]);
    ((b[2] - b[0]).max(72.0), (b[3] - b[1]).max(72.0))
}

/// Tek bir PDF sayfasının metin satırlarını, çizgili/çizgisiz tablolarını ve görsellerini çıkarır.
pub fn extract_page_layout(
    doc: &Document,
    page_number: u32,
    detect_tables: bool,
    include_images: bool,
) -> Result<PageLayout, ConvertOcrError> {
    let pages = doc.get_pages();
    let page_id = *pages
        .get(&page_number)
        .ok_or(odak_core::CoreError::InvalidPage(page_number))?;
    let (width_pt, height_pt) = page_dimensions_pt(doc, page_id);

    let text_content = extract_page_text(doc, page_number)?;
    let model: Option<PageEditableModel> = if detect_tables || include_images {
        parse_page_editable_model(doc, page_number).ok()
    } else {
        None
    };

    let lines = build_layout_lines(&text_content.spans);
    let mut consumed_lines: HashSet<usize> = HashSet::new();
    let mut tables = Vec::new();

    if detect_tables {
        if let Some(m) = &model {
            let ruled = detect_ruled_tables(&lines, &m.paths, width_pt, height_pt, &mut consumed_lines);
            tables.extend(ruled);
        }
        let borderless = detect_borderless_tables(&lines, &mut consumed_lines);
        tables.extend(borderless);
    }

    let images = if include_images {
        model
            .as_ref()
            .map(|m| extract_images_from_model(doc, &m.images))
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let mut blocks = build_text_blocks(&lines, &consumed_lines);
    for t in &tables {
        blocks.push(LayoutBlock::Table(t.clone()));
    }
    for im in &images {
        blocks.push(LayoutBlock::Image(im.clone()));
    }

    blocks.sort_by(|a, b| {
        b.top_y()
            .total_cmp(&a.top_y())
            .then_with(|| a.left_x().total_cmp(&b.left_x()))
    });

    Ok(PageLayout {
        page_number,
        width_pt,
        height_pt,
        lines,
        tables,
        images,
        blocks,
    })
}

fn build_layout_lines(spans: &[TextSpan]) -> Vec<LayoutLine> {
    let valid: Vec<TextSpan> = spans
        .iter()
        .filter(|s| !s.text.is_empty())
        .cloned()
        .collect();
    if valid.is_empty() {
        return Vec::new();
    }

    let mut indexed: Vec<TextSpan> = valid;
    indexed.sort_by(|a, b| {
        let ay = (a.bbox[1] + a.bbox[3]) * 0.5;
        let by = (b.bbox[1] + b.bbox[3]) * 0.5;
        by.total_cmp(&ay)
            .then_with(|| a.bbox[0].total_cmp(&b.bbox[0]))
    });

    let mut row_groups: Vec<(f32, f32, Vec<TextSpan>)> = Vec::new();
    for sp in indexed {
        let cy = (sp.bbox[1] + sp.bbox[3]) * 0.5;
        let fs = sp.font_size.max(4.0);
        let mut placed = false;
        for (row_y, row_fs, items) in row_groups.iter_mut() {
            let tol = row_fs.max(fs) * 0.42;
            if (*row_y - cy).abs() <= tol {
                let n = items.len() as f32;
                *row_y = (*row_y * n + cy) / (n + 1.0);
                *row_fs = row_fs.max(fs);
                items.push(sp.clone());
                placed = true;
                break;
            }
        }
        if !placed {
            row_groups.push((cy, fs, vec![sp]));
        }
    }

    row_groups.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut lines = Vec::new();
    for (row_y, row_fs, mut items) in row_groups {
        items.sort_by(|a, b| a.bbox[0].total_cmp(&b.bbox[0]));

        let mut segments: Vec<LayoutSegment> = Vec::new();
        for sp in items {
            let txt = normalize_nfc(&sp.text);
            if txt.is_empty() {
                continue;
            }
            let sp_fs = sp.font_size.max(4.0);
            let col_gap_thresh = (sp_fs * 1.6).max(16.0);

            if let Some(seg) = segments.last_mut() {
                let gap = sp.bbox[0] - seg.bbox[2];
                if gap <= col_gap_thresh {
                    let space_thresh = seg.font_size.max(sp_fs) * 0.16;
                    let need_space = gap > space_thresh
                        && !seg.text.ends_with(char::is_whitespace)
                        && !txt.starts_with(char::is_whitespace);

                    if need_space {
                        if let Some(last_run) = seg.runs.last_mut() {
                            last_run.text.push(' ');
                        }
                        seg.text.push(' ');
                    }

                    if let Some(last_run) = seg.runs.last_mut() {
                        if last_run.bold == sp.is_bold
                            && last_run.italic == sp.is_italic
                            && (last_run.font_size - sp_fs).abs() <= 0.6
                        {
                            last_run.text.push_str(&txt);
                        } else {
                            seg.runs.push(LayoutRun {
                                text: txt.clone(),
                                font_size: sp_fs,
                                bold: sp.is_bold,
                                italic: sp.is_italic,
                            });
                        }
                    }

                    seg.text.push_str(&txt);
                    seg.bbox = [
                        seg.bbox[0].min(sp.bbox[0]),
                        seg.bbox[1].min(sp.bbox[1]),
                        seg.bbox[2].max(sp.bbox[2]),
                        seg.bbox[3].max(sp.bbox[3]),
                    ];
                    seg.font_size = seg.font_size.max(sp_fs);
                    seg.bold |= sp.is_bold;
                    seg.italic &= sp.is_italic;
                    continue;
                }
            }

            segments.push(LayoutSegment {
                bbox: sp.bbox,
                runs: vec![LayoutRun {
                    text: txt.clone(),
                    font_size: sp_fs,
                    bold: sp.is_bold,
                    italic: sp.is_italic,
                }],
                text: txt,
                font_size: sp_fs,
                bold: sp.is_bold,
                italic: sp.is_italic,
            });
        }

        // Tamamen boşluk olan segmentleri ayıkla
        segments.retain(|s| !s.text.trim().is_empty());
        if segments.is_empty() {
            continue;
        }
        for seg in &mut segments {
            seg.text = normalize_nfc(seg.text.trim());
        }

        let bbox = [
            segments.iter().map(|s| s.bbox[0]).fold(f32::INFINITY, f32::min),
            segments.iter().map(|s| s.bbox[1]).fold(f32::INFINITY, f32::min),
            segments
                .iter()
                .map(|s| s.bbox[2])
                .fold(f32::NEG_INFINITY, f32::max),
            segments
                .iter()
                .map(|s| s.bbox[3])
                .fold(f32::NEG_INFINITY, f32::max),
        ];
        let full_text = segments
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");

        lines.push(LayoutLine {
            bbox,
            baseline_y: row_y,
            font_size: row_fs,
            segments,
            full_text,
        });
    }

    lines
}

fn cluster_coords(vals: &[f32], tol: f32) -> Vec<f32> {
    if vals.is_empty() {
        return Vec::new();
    }
    let mut sorted = vals.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let mut clusters: Vec<(f32, usize)> = Vec::new();
    for v in sorted {
        if let Some((mean, count)) = clusters.last_mut() {
            if (v - *mean).abs() <= tol {
                let n = *count as f32;
                *mean = (*mean * n + v) / (n + 1.0);
                *count += 1;
                continue;
            }
        }
        clusters.push((v, 1));
    }
    clusters.into_iter().map(|(m, _)| m).collect()
}

fn detect_ruled_tables(
    lines: &[LayoutLine],
    paths: &[EditablePath],
    page_w: f32,
    page_h: f32,
    consumed_lines: &mut HashSet<usize>,
) -> Vec<DetectedTable> {
    let mut x_candidates = Vec::new();
    let mut y_candidates = Vec::new();
    let mut h_lines: Vec<[f32; 4]> = Vec::new();
    let mut v_lines: Vec<[f32; 4]> = Vec::new();
    let mut rects: Vec<[f32; 4]> = Vec::new();

    for p in paths {
        let w = (p.bbox[2] - p.bbox[0]).abs();
        let h = (p.bbox[3] - p.bbox[1]).abs();
        if w > page_w * 0.96 && h > page_h * 0.96 {
            continue;
        }
        if h <= 4.5 && w >= 24.0 {
            h_lines.push(p.bbox);
            y_candidates.push((p.bbox[1] + p.bbox[3]) * 0.5);
            x_candidates.push(p.bbox[0]);
            x_candidates.push(p.bbox[2]);
        } else if w <= 4.5 && h >= 12.0 {
            v_lines.push(p.bbox);
            x_candidates.push((p.bbox[0] + p.bbox[2]) * 0.5);
            y_candidates.push(p.bbox[1]);
            y_candidates.push(p.bbox[3]);
        } else if w >= 18.0 && h >= 10.0 && w <= page_w * 0.94 && h <= page_h * 0.85 {
            rects.push(p.bbox);
            x_candidates.push(p.bbox[0]);
            x_candidates.push(p.bbox[2]);
            y_candidates.push(p.bbox[1]);
            y_candidates.push(p.bbox[3]);
        }
    }

    if (v_lines.len() < 3 && rects.len() < 4) || (h_lines.len() < 3 && rects.len() < 4) {
        return Vec::new();
    }

    let xs = cluster_coords(&x_candidates, 4.0);
    let mut ys = cluster_coords(&y_candidates, 4.0);
    ys.sort_by(|a, b| b.total_cmp(a)); // Yukarıdan aşağı

    if xs.len() < 3 || ys.len() < 3 {
        return Vec::new();
    }

    let gx0 = *xs.first().unwrap_or(&0.0);
    let gx1 = *xs.last().unwrap_or(&0.0);
    let gy_top = *ys.first().unwrap_or(&0.0);
    let gy_bot = *ys.last().unwrap_or(&0.0);
    let cols = xs.len() - 1;
    let rows = ys.len() - 1;

    let mut grid = vec![vec![String::new(); cols]; rows];
    let mut grid_bold = vec![vec![false; cols]; rows];
    let mut candidate_line_ids = Vec::new();
    let mut populated_cells = 0usize;

    for (line_idx, line) in lines.iter().enumerate() {
        if consumed_lines.contains(&line_idx) {
            continue;
        }
        let ly = line.baseline_y;
        if ly > gy_top + 4.0 || ly < gy_bot - 4.0 {
            continue;
        }
        let mut inside_any = false;
        for seg in &line.segments {
            let cx = (seg.bbox[0] + seg.bbox[2]) * 0.5;
            let cy = (seg.bbox[1] + seg.bbox[3]) * 0.5;
            if cx < gx0 - 4.0 || cx > gx1 + 4.0 {
                continue;
            }
            let r_opt = (0..rows).find(|&r| cy <= ys[r] + 3.0 && cy >= ys[r + 1] - 3.0);
            let c_opt = (0..cols).find(|&c| cx >= xs[c] - 3.0 && cx <= xs[c + 1] + 3.0);
            if let (Some(r), Some(c)) = (r_opt, c_opt) {
                inside_any = true;
                if grid[r][c].is_empty() {
                    populated_cells += 1;
                } else {
                    grid[r][c].push(' ');
                }
                grid[r][c].push_str(&seg.text);
                if seg.bold {
                    grid_bold[r][c] = true;
                }
            }
        }
        if inside_any {
            candidate_line_ids.push(line_idx);
        }
    }

    if populated_cells < 4 || candidate_line_ids.len() < 2 {
        return Vec::new();
    }

    // Tamamen boş sütunları/satırları buda
    let active_rows: Vec<usize> = (0..rows)
        .filter(|&r| grid[r].iter().any(|c| !c.trim().is_empty()))
        .collect();
    let active_cols: Vec<usize> = (0..cols)
        .filter(|&c| active_rows.iter().any(|&r| !grid[r][c].trim().is_empty()))
        .collect();

    if active_rows.len() < 2 || active_cols.len() < 2 {
        return Vec::new();
    }

    for idx in candidate_line_ids {
        consumed_lines.insert(idx);
    }

    let final_rows: Vec<Vec<String>> = active_rows
        .iter()
        .map(|&r| active_cols.iter().map(|&c| grid[r][c].trim().to_string()).collect())
        .collect();
    let col_widths_pt: Vec<f32> = active_cols
        .iter()
        .map(|&c| (xs[c + 1] - xs[c]).max(36.0))
        .collect();
    let first_r = active_rows[0];
    let has_header = active_cols.iter().any(|&c| grid_bold[first_r][c]);

    vec![DetectedTable {
        bbox: [gx0, gy_bot, gx1, gy_top],
        rows: final_rows,
        col_widths_pt,
        has_header,
    }]
}

fn detect_borderless_tables(
    lines: &[LayoutLine],
    consumed_lines: &mut HashSet<usize>,
) -> Vec<DetectedTable> {
    let mut tables = Vec::new();
    let mut idx = 0usize;

    while idx < lines.len() {
        if consumed_lines.contains(&idx) || lines[idx].segments.len() < 2 {
            idx += 1;
            continue;
        }

        let start = idx;
        let mut end = idx + 1;
        let mut anchor_xs: Vec<f32> = lines[start].segments.iter().map(|s| s.bbox[0]).collect();

        while end < lines.len() && !consumed_lines.contains(&end) && lines[end].segments.len() >= 2 {
            let gap_y = (lines[end - 1].baseline_y - lines[end].baseline_y).abs();
            let max_fs = lines[end - 1].font_size.max(lines[end].font_size);
            if gap_y > max_fs * 3.0 {
                break;
            }
            let cur_xs: Vec<f32> = lines[end].segments.iter().map(|s| s.bbox[0]).collect();
            let aligned_count = cur_xs
                .iter()
                .filter(|x| anchor_xs.iter().any(|ax| (*x - *ax).abs() <= 20.0))
                .count();
            if aligned_count < 2 {
                break;
            }
            for x in cur_xs {
                if !anchor_xs.iter().any(|ax| (x - *ax).abs() <= 20.0) {
                    anchor_xs.push(x);
                }
            }
            end += 1;
        }

        if end - start >= 2 && anchor_xs.len() >= 2 {
            anchor_xs.sort_by(|a, b| a.total_cmp(b));
            let col_clusters = cluster_coords(&anchor_xs, 18.0);
            let ncols = col_clusters.len();
            if ncols >= 2 {
                let mut rows_out = Vec::with_capacity(end - start);
                let mut max_right_per_col = vec![0.0f32; ncols];
                for (lidx, line) in lines.iter().enumerate().take(end).skip(start) {
                    let mut row = vec![String::new(); ncols];
                    for seg in &line.segments {
                        let best_c = col_clusters
                            .iter()
                            .enumerate()
                            .min_by(|(_, a), (_, b)| {
                                (seg.bbox[0] - *a)
                                    .abs()
                                    .total_cmp(&(seg.bbox[0] - *b).abs())
                            })
                            .map(|(i, _)| i)
                            .unwrap_or(0);
                        if !row[best_c].is_empty() {
                            row[best_c].push(' ');
                        }
                        row[best_c].push_str(&seg.text);
                        max_right_per_col[best_c] = max_right_per_col[best_c].max(seg.bbox[2]);
                    }
                    rows_out.push(row);
                    consumed_lines.insert(lidx);
                }

                let col_widths_pt: Vec<f32> = (0..ncols)
                    .map(|c| {
                        if c + 1 < ncols {
                            (col_clusters[c + 1] - col_clusters[c]).max(48.0)
                        } else {
                            (max_right_per_col[c] - col_clusters[c] + 12.0).max(48.0)
                        }
                    })
                    .collect();

                let bbox = [
                    lines[start..end]
                        .iter()
                        .map(|l| l.bbox[0])
                        .fold(f32::INFINITY, f32::min),
                    lines[start..end]
                        .iter()
                        .map(|l| l.bbox[1])
                        .fold(f32::INFINITY, f32::min),
                    lines[start..end]
                        .iter()
                        .map(|l| l.bbox[2])
                        .fold(f32::NEG_INFINITY, f32::max),
                    lines[start..end]
                        .iter()
                        .map(|l| l.bbox[3])
                        .fold(f32::NEG_INFINITY, f32::max),
                ];
                let has_header = lines[start].segments.iter().any(|s| s.bold);
                tables.push(DetectedTable {
                    bbox,
                    rows: rows_out,
                    col_widths_pt,
                    has_header,
                });
            }
        }
        idx = end.max(idx + 1);
    }

    tables
}

fn build_text_blocks(lines: &[LayoutLine], consumed: &HashSet<usize>) -> Vec<LayoutBlock> {
    let mut font_sizes: Vec<f32> = lines
        .iter()
        .enumerate()
        .filter(|(i, _)| !consumed.contains(i))
        .map(|(_, l)| l.font_size)
        .collect();
    let body_size = if font_sizes.is_empty() {
        11.0
    } else {
        font_sizes.sort_by(|a, b| a.total_cmp(b));
        font_sizes[font_sizes.len() / 2].max(8.0)
    };

    let mut out = Vec::new();
    let mut idx = 0usize;
    while idx < lines.len() {
        if consumed.contains(&idx) {
            idx += 1;
            continue;
        }
        let line = &lines[idx];
        let trimmed = line.full_text.trim();
        let all_bold = line.segments.iter().all(|s| s.bold);

        let is_h1 = line.font_size >= body_size * 1.42 || (line.font_size >= 17.5 && all_bold);
        let is_h2 =
            !is_h1 && (line.font_size >= body_size * 1.18 || (all_bold && trimmed.len() < 90));
        let is_list = trimmed.starts_with("• ")
            || trimmed.starts_with("- ")
            || trimmed.starts_with("* ")
            || trimmed.starts_with("– ");

        let runs: Vec<LayoutRun> = line
            .segments
            .iter()
            .flat_map(|s| s.runs.iter().cloned())
            .collect();

        if is_h1 || is_h2 {
            out.push(LayoutBlock::Heading {
                level: if is_h1 { 1 } else { 2 },
                bbox: line.bbox,
                runs,
                text: trimmed.to_string(),
            });
            idx += 1;
            continue;
        }

        if is_list {
            let clean_list = trimmed
                .trim_start_matches(['•', '-', '*', '–'])
                .trim_start()
                .to_string();
            out.push(LayoutBlock::ListItem {
                bbox: line.bbox,
                runs,
                text: clean_list,
                font_size: line.font_size,
            });
            idx += 1;
            continue;
        }

        let mut para_runs = runs;
        let mut para_text = trimmed.to_string();
        let mut bbox = line.bbox;
        let mut prev_y = line.baseline_y;
        let start_x = line.bbox[0];
        let base_fs = line.font_size;
        idx += 1;

        while idx < lines.len() && !consumed.contains(&idx) {
            let nxt = &lines[idx];
            let nxt_trim = nxt.full_text.trim();
            let gap = (prev_y - nxt.baseline_y).abs();
            let nxt_bold = nxt.segments.iter().all(|s| s.bold);
            let nxt_special = nxt.font_size >= body_size * 1.18
                || (nxt_bold && nxt_trim.len() < 90)
                || nxt_trim.starts_with("• ")
                || nxt_trim.starts_with("- ")
                || nxt_trim.starts_with("* ");
            if gap > base_fs.max(nxt.font_size) * 1.9
                || nxt_special
                || (nxt.bbox[0] - start_x).abs() > 28.0
                || nxt.segments.len() > 2
            {
                break;
            }

            if para_text.ends_with('-') && !para_text.ends_with(" -") {
                para_text.pop();
                if let Some(last) = para_runs.last_mut() {
                    if last.text.ends_with('-') {
                        last.text.pop();
                    }
                }
            } else {
                para_text.push(' ');
                if let Some(last) = para_runs.last_mut() {
                    last.text.push(' ');
                }
            }
            para_text.push_str(nxt_trim);
            for seg in &nxt.segments {
                for r in &seg.runs {
                    para_runs.push(r.clone());
                }
                para_runs.push(LayoutRun {
                    text: " ".into(),
                    font_size: seg.font_size,
                    bold: seg.bold,
                    italic: seg.italic,
                });
            }
            if para_runs.last().is_some_and(|r| r.text == " ") {
                para_runs.pop();
            }

            bbox = [
                bbox[0].min(nxt.bbox[0]),
                bbox[1].min(nxt.bbox[1]),
                bbox[2].max(nxt.bbox[2]),
                bbox[3].max(nxt.bbox[3]),
            ];
            prev_y = nxt.baseline_y;
            idx += 1;
        }

        out.push(LayoutBlock::Paragraph {
            bbox,
            runs: para_runs,
            text: normalize_nfc(para_text.trim()),
            font_size: base_fs,
        });
    }

    out
}

fn extract_images_from_model(doc: &Document, imgs: &[EditableImage]) -> Vec<ExtractedPageImage> {
    let mut out = Vec::new();
    for im in imgs {
        if im.pixel_width < 8 || im.pixel_height < 8 {
            continue;
        }
        let xid: ObjectId = im.xobject_id;
        if let Ok(dyn_img) = decode_pdf_image_xobject(doc, xid) {
            if let Ok(png_bytes) = encode_dynamic_image_png(&dyn_img) {
                let (w, h) = dyn_img.dimensions();
                out.push(ExtractedPageImage {
                    bbox: im.bbox,
                    width_px: w,
                    height_px: h,
                    png_bytes,
                });
            }
        }
    }
    out
}

pub fn encode_dynamic_image_png(img: &DynamicImage) -> Result<Vec<u8>, ConvertOcrError> {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut out = Vec::new();
    let enc = PngEncoder::new(Cursor::new(&mut out));
    enc.write_image(&rgba, w, h, ColorType::Rgba8.into())?;
    Ok(out)
}

fn decode_pdf_image_xobject(doc: &Document, xid: ObjectId) -> Result<DynamicImage, ConvertOcrError> {
    let stream = match doc.get_object(xid) {
        Ok(Object::Stream(s)) => s,
        _ => {
            return Err(ConvertOcrError::UnsupportedFormat(
                "Görsel XObject akışı bulunamadı.".into(),
            ));
        }
    };
    let w = stream
        .dict
        .get(b"Width")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0) as u32;
    let h = stream
        .dict
        .get(b"Height")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0) as u32;
    if w == 0 || h == 0 {
        return Err(ConvertOcrError::InvalidParams("Görsel boyutları sıfır.".into()));
    }

    let is_jpeg = match stream.dict.get(b"Filter") {
        Ok(Object::Name(n)) => n == b"DCTDecode",
        Ok(Object::Array(arr)) => arr.iter().any(|o| o.as_name().ok() == Some(b"DCTDecode")),
        _ => false,
    };

    let mut rgba = if is_jpeg {
        image::load_from_memory_with_format(&stream.content, ImageFormat::Jpeg)?.to_rgba8()
    } else {
        let raw = stream
            .decompressed_content()
            .unwrap_or_else(|_| stream.content.clone());
        let expected_rgb = (w * h * 3) as usize;
        let expected_gray = (w * h) as usize;
        let expected_cmyk = (w * h * 4) as usize;

        let mut buf = vec![255u8; (w * h * 4) as usize];
        if raw.len() >= expected_rgb {
            for i in 0..(w * h) as usize {
                buf[i * 4] = raw[i * 3];
                buf[i * 4 + 1] = raw[i * 3 + 1];
                buf[i * 4 + 2] = raw[i * 3 + 2];
            }
        } else if raw.len() >= expected_gray {
            for i in 0..(w * h) as usize {
                let g = raw[i];
                buf[i * 4] = g;
                buf[i * 4 + 1] = g;
                buf[i * 4 + 2] = g;
            }
        } else if raw.len() >= expected_cmyk {
            for i in 0..(w * h) as usize {
                let c = raw[i * 4] as f32 / 255.0;
                let m = raw[i * 4 + 1] as f32 / 255.0;
                let y = raw[i * 4 + 2] as f32 / 255.0;
                let k = raw[i * 4 + 3] as f32 / 255.0;
                buf[i * 4] = ((1.0 - c) * (1.0 - k) * 255.0).round() as u8;
                buf[i * 4 + 1] = ((1.0 - m) * (1.0 - k) * 255.0).round() as u8;
                buf[i * 4 + 2] = ((1.0 - y) * (1.0 - k) * 255.0).round() as u8;
            }
        } else {
            return Err(ConvertOcrError::UnsupportedFormat(
                "Desteklenmeyen piksel akışı veya renk uzayı.".into(),
            ));
        }

        RgbaImage::from_raw(w, h, buf).ok_or_else(|| {
            ConvertOcrError::UnsupportedFormat("RGBA görsel tamponu oluşturulamadı.".into())
        })?
    };

    if let Ok(Object::Reference(smask_id)) = stream.dict.get(b"SMask") {
        if let Ok(Object::Stream(sm)) = doc.get_object(*smask_id) {
            let alpha_raw = sm
                .decompressed_content()
                .unwrap_or_else(|_| sm.content.clone());
            if alpha_raw.len() >= (w * h) as usize {
                for (i, px) in rgba.pixels_mut().enumerate() {
                    px[3] = alpha_raw[i];
                }
            }
        }
    }

    Ok(DynamicImage::ImageRgba8(rgba))
}
