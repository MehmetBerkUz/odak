use std::collections::HashSet;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use flate2::write::ZlibEncoder;
use flate2::Compression;
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, GenericImageView, ImageFormat, RgbaImage};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, Stream};
use odak_core::{pdf_text_object, PdfSession};
use odak_render::{build_ocg_filtered_pdf_bytes, PdfRenderEngine, TileRequest};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::error::ConvertOcrError;
use crate::layout::parse_page_range_spec;
use crate::office_bridge::PdfPageFitMode;
use crate::pdf_builder::embed_png_xobject_in_tx;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ImageExportFormat {
    #[default]
    Png,
    Jpeg,
    TiffSinglePage,
    TiffMultiPage,
    WebP,
    Bmp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageExportOptions {
    pub format: ImageExportFormat,
    pub dpi: f32,
    pub jpeg_quality: u8,
    pub page_range: Option<String>,
}

impl Default for ImageExportOptions {
    fn default() -> Self {
        Self {
            format: ImageExportFormat::Png,
            dpi: 150.0,
            jpeg_quality: 90,
            page_range: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageExportReport {
    pub output_dir: String,
    pub files: Vec<String>,
    pub pages_exported: u32,
    pub total_bytes: usize,
    pub format_label: String,
}

/// PDF sayfalarını paralel olarak yüksek çözünürlüklü PNG, JPEG, TIFF (tek/çok sayfalı), WebP veya BMP dosyalarına aktarır.
pub fn pdf_to_images(
    doc: &Document,
    render_engine: &PdfRenderEngine,
    output_dir: &Path,
    filename_prefix: &str,
    options: &ImageExportOptions,
) -> Result<ImageExportReport, ConvertOcrError> {
    let total_pages = doc.get_pages().len() as u32;
    let pages = parse_page_range_spec(options.page_range.as_deref(), total_pages)?;
    let dpi = options.dpi.clamp(72.0, 600.0);
    let clean_prefix = filename_prefix.trim();
    let prefix = if clean_prefix.is_empty() {
        "sayfa"
    } else {
        clean_prefix
    };

    std::fs::create_dir_all(output_dir)?;
    let pdf_bytes = build_ocg_filtered_pdf_bytes(doc)?;

    let rendered_pages: Vec<(u32, RgbaImage)> = pages
        .par_iter()
        .map(|&page_num| {
            let rendered = render_engine.render_page(
                &pdf_bytes,
                &TileRequest {
                    page_number: page_num,
                    dpi,
                    clip_px: None,
                },
            )?;
            let rgba = RgbaImage::from_raw(rendered.width, rendered.height, rendered.rgba)
                .ok_or_else(|| {
                    ConvertOcrError::InvalidParams("Çizilen RGBA piksel tamponu geçersiz.".into())
                })?;
            Ok((page_num, rgba))
        })
        .collect::<Result<Vec<_>, ConvertOcrError>>()?;

    let mut written_files = Vec::new();
    let mut total_bytes = 0usize;

    if options.format == ImageExportFormat::TiffMultiPage {
        let mut rgb_frames: Vec<(u32, u32, Vec<u8>)> = Vec::with_capacity(rendered_pages.len());
        for (_, rgba) in &rendered_pages {
            let (w, h) = rgba.dimensions();
            let mut rgb = Vec::with_capacity((w * h * 3) as usize);
            for p in rgba.pixels() {
                rgb.push(p[0]);
                rgb.push(p[1]);
                rgb.push(p[2]);
            }
            rgb_frames.push((w, h, rgb));
        }
        let tiff_bytes = write_multipage_tiff_rgb8(&rgb_frames, dpi)?;
        let out_path = output_dir.join(format!("{prefix}.tif"));
        std::fs::write(&out_path, &tiff_bytes)?;
        total_bytes += tiff_bytes.len();
        written_files.push(out_path.to_string_lossy().into_owned());
    } else {
        for (page_num, rgba) in &rendered_pages {
            let ext = match options.format {
                ImageExportFormat::Png => "png",
                ImageExportFormat::Jpeg => "jpg",
                ImageExportFormat::TiffSinglePage => "tif",
                ImageExportFormat::WebP => "webp",
                ImageExportFormat::Bmp => "bmp",
                ImageExportFormat::TiffMultiPage => "tif",
            };
            let out_path = output_dir.join(format!("{prefix}_sayfa_{page_num:03}.{ext}"));
            let encoded = encode_single_page_image(rgba, options.format, options.jpeg_quality)?;
            std::fs::write(&out_path, &encoded)?;
            total_bytes += encoded.len();
            written_files.push(out_path.to_string_lossy().into_owned());
        }
    }

    let format_label = match options.format {
        ImageExportFormat::Png => "PNG",
        ImageExportFormat::Jpeg => "JPEG",
        ImageExportFormat::TiffSinglePage => "TIFF (Tek Sayfa)",
        ImageExportFormat::TiffMultiPage => "TIFF (Çok Sayfalı)",
        ImageExportFormat::WebP => "WebP",
        ImageExportFormat::Bmp => "BMP",
    }
    .to_string();

    Ok(ImageExportReport {
        output_dir: output_dir.to_string_lossy().into_owned(),
        files: written_files,
        pages_exported: rendered_pages.len() as u32,
        total_bytes,
        format_label,
    })
}

fn encode_single_page_image(
    rgba: &RgbaImage,
    format: ImageExportFormat,
    jpeg_quality: u8,
) -> Result<Vec<u8>, ConvertOcrError> {
    let mut out = Vec::new();
    match format {
        ImageExportFormat::Png => {
            DynamicImage::ImageRgba8(rgba.clone())
                .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)?;
        }
        ImageExportFormat::Jpeg => {
            let rgb = DynamicImage::ImageRgba8(rgba.clone()).to_rgb8();
            let q = jpeg_quality.clamp(40, 100);
            let mut enc = JpegEncoder::new_with_quality(&mut out, q);
            enc.encode_image(&rgb)?;
        }
        ImageExportFormat::TiffSinglePage | ImageExportFormat::TiffMultiPage => {
            let rgb = DynamicImage::ImageRgba8(rgba.clone()).to_rgb8();
            DynamicImage::ImageRgb8(rgb)
                .write_to(&mut Cursor::new(&mut out), ImageFormat::Tiff)?;
        }
        ImageExportFormat::WebP => {
            DynamicImage::ImageRgba8(rgba.clone())
                .write_to(&mut Cursor::new(&mut out), ImageFormat::WebP)?;
        }
        ImageExportFormat::Bmp => {
            let rgb = DynamicImage::ImageRgba8(rgba.clone()).to_rgb8();
            DynamicImage::ImageRgb8(rgb)
                .write_to(&mut Cursor::new(&mut out), ImageFormat::Bmp)?;
        }
    }
    Ok(out)
}

/// Saf Rust Baseline TIFF 6.0 çok sayfalı RGB8 yazıcısı (DPI çözümleme etiketleriyle birlikte).
pub fn write_multipage_tiff_rgb8(
    frames: &[(u32, u32, Vec<u8>)],
    dpi: f32,
) -> Result<Vec<u8>, ConvertOcrError> {
    if frames.is_empty() {
        return Err(ConvertOcrError::InvalidParams(
            "Çok sayfalı TIFF oluşturmak için en az bir sayfa gerekir.".into(),
        ));
    }
    let dpi_num = dpi.round().clamp(72.0, 1200.0) as u32;
    let mut buf = Vec::new();
    // Little-endian TIFF başlığı: "II", 42, ilk IFD konumu = 8
    buf.extend_from_slice(b"II");
    buf.extend_from_slice(&42u16.to_le_bytes());
    buf.extend_from_slice(&8u32.to_le_bytes());

    for (idx, (w, h, rgb)) in frames.iter().enumerate() {
        let ifd_start = buf.len() as u32;
        let num_entries: u16 = 12;
        let bps_off = ifd_start + 2 + (num_entries as u32) * 12 + 4;
        let xres_off = bps_off + 6;
        let yres_off = xres_off + 8;
        let data_off = yres_off + 8;
        let pad = rgb.len() % 2;
        let next_ifd_off = if idx + 1 == frames.len() {
            0u32
        } else {
            data_off + rgb.len() as u32 + pad as u32
        };

        buf.extend_from_slice(&num_entries.to_le_bytes());
        let push_tag = |out: &mut Vec<u8>, tag: u16, typ: u16, count: u32, val: u32| {
            out.extend_from_slice(&tag.to_le_bytes());
            out.extend_from_slice(&typ.to_le_bytes());
            out.extend_from_slice(&count.to_le_bytes());
            out.extend_from_slice(&val.to_le_bytes());
        };
        push_tag(&mut buf, 256, 4, 1, *w); // ImageWidth
        push_tag(&mut buf, 257, 4, 1, *h); // ImageLength
        push_tag(&mut buf, 258, 3, 3, bps_off); // BitsPerSample
        push_tag(&mut buf, 259, 3, 1, 1); // Compression = None
        push_tag(&mut buf, 262, 3, 1, 2); // PhotometricInterpretation = RGB
        push_tag(&mut buf, 273, 4, 1, data_off); // StripOffsets
        push_tag(&mut buf, 277, 3, 1, 3); // SamplesPerPixel
        push_tag(&mut buf, 278, 4, 1, *h); // RowsPerStrip
        push_tag(&mut buf, 279, 4, 1, rgb.len() as u32); // StripByteCounts
        push_tag(&mut buf, 282, 5, 1, xres_off); // XResolution
        push_tag(&mut buf, 283, 5, 1, yres_off); // YResolution
        push_tag(&mut buf, 296, 3, 1, 2); // ResolutionUnit = Inch

        buf.extend_from_slice(&next_ifd_off.to_le_bytes());
        buf.extend_from_slice(&8u16.to_le_bytes());
        buf.extend_from_slice(&8u16.to_le_bytes());
        buf.extend_from_slice(&8u16.to_le_bytes());
        buf.extend_from_slice(&dpi_num.to_le_bytes());
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&dpi_num.to_le_bytes());
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(rgb);
        if pad == 1 {
            buf.push(0);
        }
    }

    Ok(buf)
}

/// PNG, JPEG, WebP, BMP ve tek/çok sayfalı TIFF görsellerini seçili sığdırma kipinde PDF oturumuna dönüştürür.
pub fn images_to_pdf_session(
    image_paths: &[PathBuf],
    fit_mode: PdfPageFitMode,
    dpi: u32,
    margin_pt: f32,
) -> Result<PdfSession, ConvertOcrError> {
    if image_paths.is_empty() {
        return Err(ConvertOcrError::InvalidParams(
            "PDF oluşturmak için en az bir görsel dosyası seçin.".into(),
        ));
    }

    let mut all_frames: Vec<DynamicImage> = Vec::new();
    for path in image_paths {
        let bytes = std::fs::read(path)?;
        all_frames.extend(decode_all_image_frames(&bytes)?);
    }
    if all_frames.is_empty() {
        return Err(ConvertOcrError::InvalidParams(
            "Görsel dosyalarından çözülebilir kare okunamadı.".into(),
        ));
    }

    let mut session = PdfSession::create_blank(595.28, 841.89);
    let safe_dpi = dpi.clamp(72, 600) as f32;
    let margin = margin_pt.clamp(0.0, 144.0);

    session.apply_mutation_with::<_, _, ConvertOcrError>("Görsellerden PDF oluştur", |tx| {
        let root_id = tx
            .doc()
            .trailer
            .get(b"Root")
            .ok()
            .and_then(|o| o.as_reference().ok())
            .ok_or_else(|| odak_core::CoreError::PdfParse("Catalog bulunamadı.".into()))?;
        let pages_id = tx
            .doc()
            .get_dictionary(root_id)?
            .get(b"Pages")
            .ok()
            .and_then(|o| o.as_reference().ok())
            .ok_or_else(|| odak_core::CoreError::PdfParse("/Pages bulunamadı.".into()))?;

        let mut page_ids = Vec::with_capacity(all_frames.len());
        for frame in &all_frames {
            let (iw, ih) = frame.dimensions();
            let img_id = embed_png_xobject_in_tx(tx, frame)?;

            let nat_w_pt = (iw as f32 * 72.0 / safe_dpi).max(1.0);
            let nat_h_pt = (ih as f32 * 72.0 / safe_dpi).max(1.0);

            let (pw, ph) = match fit_mode {
                PdfPageFitMode::FitA4AutoOrient => {
                    if iw > ih {
                        (841.89f32, 595.28f32)
                    } else {
                        (595.28f32, 841.89f32)
                    }
                }
                PdfPageFitMode::FitA4Portrait => (595.28f32, 841.89f32),
                PdfPageFitMode::FitLetter => {
                    if iw > ih {
                        (792.0f32, 612.0f32)
                    } else {
                        (612.0f32, 792.0f32)
                    }
                }
                PdfPageFitMode::MatchImageNative => {
                    ((nat_w_pt + margin * 2.0).clamp(72.0, 2880.0), (nat_h_pt + margin * 2.0).clamp(72.0, 2880.0))
                }
            };

            let avail_w = (pw - margin * 2.0).max(16.0);
            let avail_h = (ph - margin * 2.0).max(16.0);
            let scale = (avail_w / nat_w_pt).min(avail_h / nat_h_pt);
            let draw_w = nat_w_pt * scale;
            let draw_h = nat_h_pt * scale;
            let draw_x = (pw - draw_w) * 0.5;
            let draw_y = (ph - draw_h) * 0.5;

            let ops = vec![
                Operation::new("q", vec![]),
                Operation::new(
                    "cm",
                    vec![
                        Object::Real(draw_w as f64),
                        0.into(),
                        0.into(),
                        Object::Real(draw_h as f64),
                        Object::Real(draw_x as f64),
                        Object::Real(draw_y as f64),
                    ],
                ),
                Operation::new("Do", vec![Object::Name(b"Im1".to_vec())]),
                Operation::new("Q", vec![]),
            ];
            let raw = (Content { operations: ops })
                .encode()
                .map_err(|e| odak_core::CoreError::PdfParse(e.to_string()))?;
            let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
            enc.write_all(&raw)?;
            let comp = enc.finish()?;
            let mut s_dict = Dictionary::new();
            s_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
            let cid = tx.add_object(Stream::new(s_dict, comp));

            let mut xobj = Dictionary::new();
            xobj.set("Im1", Object::Reference(img_id));
            let mut res = Dictionary::new();
            res.set("XObject", Object::Dictionary(xobj));
            let rid = tx.add_object(res);

            let mbox = vec![
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(pw as f64),
                Object::Real(ph as f64),
            ];
            let mut pdict = Dictionary::new();
            pdict.set("Type", Object::Name(b"Page".to_vec()));
            pdict.set("Parent", Object::Reference(pages_id));
            pdict.set("MediaBox", Object::Array(mbox.clone()));
            pdict.set("CropBox", Object::Array(mbox));
            pdict.set("Resources", Object::Reference(rid));
            pdict.set("Contents", Object::Reference(cid));
            page_ids.push(tx.add_object(pdict));
        }

        let kids: Vec<Object> = page_ids.iter().map(|&id| Object::Reference(id)).collect();
        let count = page_ids.len() as i64;
        let pages_dict = tx.get_object_mut(pages_id)?.as_dict_mut().unwrap();
        pages_dict.set("Kids", Object::Array(kids));
        pages_dict.set("Count", Object::Integer(count));

        if let Some(Object::Reference(info_id)) = tx.doc().trailer.get(b"Info").ok().cloned() {
            if let Ok(Object::Dictionary(info)) = tx.get_object_mut(info_id) {
                info.set("Title", pdf_text_object("Görsellerden Dönüştürülen PDF"));
                info.set("Creator", pdf_text_object("OdakPDF"));
            }
        }
        Ok(())
    })?;

    let bytes = session.to_bytes()?;
    let mut fresh = PdfSession::from_bytes(&bytes)?;
    fresh.dirty = true;
    Ok(fresh)
}

/// Çok sayfalı TIFF dosyalarını her IFD karesi için tek tek ayırarak tüm görsel karelerini çözer.
fn decode_all_image_frames(bytes: &[u8]) -> Result<Vec<DynamicImage>, ConvertOcrError> {
    if bytes.len() >= 8
        && ((bytes[0..4] == [b'I', b'I', 42, 0]) || (bytes[0..4] == [b'M', b'M', 0, 42]))
    {
        let le = bytes[0] == b'I';
        let read_u16 = |off: usize| -> Option<u16> {
            let s = bytes.get(off..off + 2)?;
            Some(if le {
                u16::from_le_bytes([s[0], s[1]])
            } else {
                u16::from_be_bytes([s[0], s[1]])
            })
        };
        let read_u32 = |off: usize| -> Option<u32> {
            let s = bytes.get(off..off + 4)?;
            Some(if le {
                u32::from_le_bytes([s[0], s[1], s[2], s[3]])
            } else {
                u32::from_be_bytes([s[0], s[1], s[2], s[3]])
            })
        };

        let mut ifd_offsets = Vec::new();
        let mut visited = HashSet::new();
        let mut cur = read_u32(4).unwrap_or(0) as usize;
        while cur >= 8 && cur + 2 < bytes.len() && visited.insert(cur) && ifd_offsets.len() < 2000 {
            let n_entries = read_u16(cur).unwrap_or(0) as usize;
            let next_pos = cur + 2 + n_entries * 12;
            if next_pos + 4 > bytes.len() {
                break;
            }
            ifd_offsets.push((cur, next_pos));
            cur = read_u32(next_pos).unwrap_or(0) as usize;
        }

        if ifd_offsets.len() > 1 {
            let mut frames = Vec::with_capacity(ifd_offsets.len());
            for (ifd_off, next_ifd_pos) in ifd_offsets {
                let mut cloned = bytes.to_vec();
                let off_bytes = if le {
                    (ifd_off as u32).to_le_bytes()
                } else {
                    (ifd_off as u32).to_be_bytes()
                };
                cloned[4..8].copy_from_slice(&off_bytes);
                cloned[next_ifd_pos..next_ifd_pos + 4].copy_from_slice(&[0, 0, 0, 0]);
                frames.push(image::load_from_memory_with_format(&cloned, ImageFormat::Tiff)?);
            }
            return Ok(frames);
        }
    }

    Ok(vec![image::load_from_memory(bytes)?])
}
