use std::collections::HashMap;
use std::path::Path;

use lopdf::Document;
use odak_fonts::FontRegistry;
use odak_render::{build_ocg_filtered_pdf_bytes, PdfRenderEngine, TileRequest};
use odak_tr_locale::normalize_nfc;
use serde::{Deserialize, Serialize};

use crate::docx::parse_hex_rgb;
use crate::error::ConvertOcrError;
use crate::layout::{
    encode_dynamic_image_png, extract_page_layout, parse_page_range_spec, LayoutBlock,
};
use crate::office_bridge::ConversionReport;
use crate::pdf_builder::{
    render_slides_to_session, RichRun, RichSlide, RichTableCell, SlideElement, TextAlign,
};
use crate::xml_util::{parse_xml, sanitize_xml_text, xml_escape_text, XmlNode};
use crate::zip_io::{ZipArchive, ZipWriter};

const EMU_PER_PT: f64 = 12_700.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PptxExportMode {
    #[default]
    EditableSlides,
    VisualSlideImages,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PptxExportOptions {
    pub page_range: Option<String>,
    pub mode: PptxExportMode,
    pub dpi: f32,
}

impl Default for PptxExportOptions {
    fn default() -> Self {
        Self {
            page_range: None,
            mode: PptxExportMode::EditableSlides,
            dpi: 150.0,
        }
    }
}

/// PDF sayfalarını düzenlenebilir metin/tablo slaytları veya görsel slaytlar halinde `.pptx` dosyasına dönüştürür.
pub fn pdf_to_pptx(
    doc: &Document,
    render_engine: &PdfRenderEngine,
    output_path: &Path,
    options: &PptxExportOptions,
) -> Result<ConversionReport, ConvertOcrError> {
    let total_pages = doc.get_pages().len() as u32;
    let pages = parse_page_range_spec(options.page_range.as_deref(), total_pages)?;

    let first_layout = extract_page_layout(doc, pages[0], false, false)?;
    let slide_w_emu = (first_layout.width_pt as f64 * EMU_PER_PT).round() as i64;
    let slide_h_emu = (first_layout.height_pt as f64 * EMU_PER_PT).round() as i64;

    let pdf_bytes_opt = if options.mode == PptxExportMode::VisualSlideImages {
        Some(build_ocg_filtered_pdf_bytes(doc)?)
    } else {
        None
    };

    let mut slide_xmls: Vec<String> = Vec::with_capacity(pages.len());
    let mut slide_rels_xmls: Vec<String> = Vec::with_capacity(pages.len());
    let mut media_files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut img_seq = 1usize;
    let mut items_exported = 0usize;

    for &page_num in &pages {
        let mut shapes_xml = String::new();
        let mut s_rels = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
            <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n\
            <Relationship Id=\"rIdLayout\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout\" Target=\"../slideLayouts/slideLayout1.xml\"/>\n",
        );

        let mut shape_id = 2usize;

        if options.mode == PptxExportMode::VisualSlideImages {
            let pdf_bytes = pdf_bytes_opt.as_deref().unwrap();
            let img = render_engine.render_page(
                pdf_bytes,
                &TileRequest {
                    page_number: page_num,
                    dpi: options.dpi.clamp(72.0, 300.0),
                    clip_px: None,
                },
            )?;
            let png = img.to_png_bytes()?;
            let rid = format!("rIdImg{img_seq}");
            let fname = format!("image{img_seq}.png");
            img_seq += 1;
            media_files.push((fname.clone(), png));
            s_rels.push_str(&format!(
                "<Relationship Id=\"{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"../media/{fname}\"/>\n"
            ));
            shapes_xml.push_str(&build_pptx_pic_xml(
                shape_id,
                &rid,
                0,
                0,
                slide_w_emu,
                slide_h_emu,
            ));
            items_exported += 1;
        } else {
            let layout = extract_page_layout(doc, page_num, true, true)?;
            let sx = slide_w_emu as f64 / layout.width_pt.max(1.0) as f64;
            let sy = slide_h_emu as f64 / layout.height_pt.max(1.0) as f64;

            for block in &layout.blocks {
                match block {
                    LayoutBlock::Heading { bbox, runs, .. }
                    | LayoutBlock::Paragraph { bbox, runs, .. }
                    | LayoutBlock::ListItem { bbox, runs, .. } => {
                        let x = (bbox[0].max(0.0) as f64 * sx).round() as i64;
                        let y = ((layout.height_pt - bbox[3]).max(0.0) as f64 * sy).round() as i64;
                        let cx = ((bbox[2] - bbox[0]).max(48.0) as f64 * sx)
                            .round()
                            .min((slide_w_emu - x).max(100_000) as f64)
                            as i64;
                        let cy = ((bbox[3] - bbox[1]).max(18.0) as f64 * sy).round() as i64;
                        shapes_xml.push_str(&build_pptx_textbox_xml(
                            shape_id, x, y, cx, cy, runs,
                        ));
                        shape_id += 1;
                        items_exported += 1;
                    }
                    LayoutBlock::Table(tbl) => {
                        let x = (tbl.bbox[0].max(0.0) as f64 * sx).round() as i64;
                        let y = ((layout.height_pt - tbl.bbox[3]).max(0.0) as f64 * sy).round() as i64;
                        let cx = ((tbl.bbox[2] - tbl.bbox[0]).max(120.0) as f64 * sx).round() as i64;
                        let cy = ((tbl.bbox[3] - tbl.bbox[1]).max(60.0) as f64 * sy).round() as i64;
                        shapes_xml.push_str(&build_pptx_table_xml(shape_id, x, y, cx, cy, tbl));
                        shape_id += 1;
                        items_exported += 1;
                    }
                    LayoutBlock::Image(im) => {
                        let rid = format!("rIdImg{img_seq}");
                        let fname = format!("image{img_seq}.png");
                        img_seq += 1;
                        media_files.push((fname.clone(), im.png_bytes.clone()));
                        s_rels.push_str(&format!(
                            "<Relationship Id=\"{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"../media/{fname}\"/>\n"
                        ));
                        let x = (im.bbox[0].max(0.0) as f64 * sx).round() as i64;
                        let y = ((layout.height_pt - im.bbox[3]).max(0.0) as f64 * sy).round() as i64;
                        let cx = ((im.bbox[2] - im.bbox[0]).max(24.0) as f64 * sx).round() as i64;
                        let cy = ((im.bbox[3] - im.bbox[1]).max(24.0) as f64 * sy).round() as i64;
                        shapes_xml.push_str(&build_pptx_pic_xml(shape_id, &rid, x, y, cx, cy));
                        shape_id += 1;
                        items_exported += 1;
                    }
                }
            }
        }

        s_rels.push_str("</Relationships>\n");
        let slide_xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
            <p:sld xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
            xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
            xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\">\n\
            <p:cSld><p:spTree>\n\
            <p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>\n\
            <p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>\n\
            {shapes_xml}</p:spTree></p:cSld>\n\
            <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>\n\
            </p:sld>\n"
        );
        slide_xmls.push(slide_xml);
        slide_rels_xmls.push(s_rels);
    }

    let mut ct_slides = String::new();
    let mut pres_sld_ids = String::new();
    let mut pres_rels = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n\
        <Relationship Id=\"rIdMaster\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster\" Target=\"slideMasters/slideMaster1.xml\"/>\n",
    );

    for i in 0..slide_xmls.len() {
        let num = i + 1;
        let rid = format!("rIdSlide{num}");
        ct_slides.push_str(&format!(
            "<Override PartName=\"/ppt/slides/slide{num}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slide+xml\"/>\n"
        ));
        pres_sld_ids.push_str(&format!(
            "<p:sldId id=\"{}\" r:id=\"{rid}\"/>\n",
            256 + i
        ));
        pres_rels.push_str(&format!(
            "<Relationship Id=\"{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slides/slide{num}.xml\"/>\n"
        ));
    }
    pres_rels.push_str("</Relationships>\n");

    let content_types = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n\
        <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n\
        <Default Extension=\"xml\" ContentType=\"application/xml\"/>\n\
        <Default Extension=\"png\" ContentType=\"image/png\"/>\n\
        <Override PartName=\"/ppt/presentation.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml\"/>\n\
        <Override PartName=\"/ppt/slideMasters/slideMaster1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml\"/>\n\
        <Override PartName=\"/ppt/slideLayouts/slideLayout1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml\"/>\n\
        <Override PartName=\"/ppt/theme/theme1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.theme+xml\"/>\n\
        {ct_slides}</Types>\n"
    );

    let root_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n\
        <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"ppt/presentation.xml\"/>\n\
        </Relationships>\n";

    let presentation_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <p:presentation xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
        xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
        xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\">\n\
        <p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rIdMaster\"/></p:sldMasterIdLst>\n\
        <p:sldIdLst>\n{pres_sld_ids}</p:sldIdLst>\n\
        <p:sldSz cx=\"{slide_w_emu}\" cy=\"{slide_h_emu}\"/>\n\
        <p:notesSz cx=\"{slide_h_emu}\" cy=\"{slide_w_emu}\"/>\n\
        </p:presentation>\n"
    );

    let slide_master_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <p:sldMaster xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
        xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
        xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\">\n\
        <p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>\
        <p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>\
        <p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr></p:spTree></p:cSld>\n\
        <p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>\n\
        <p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/></p:sldLayoutIdLst>\n\
        </p:sldMaster>\n";

    let slide_master_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n\
        <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout\" Target=\"../slideLayouts/slideLayout1.xml\"/>\n\
        <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme\" Target=\"../theme/theme1.xml\"/>\n\
        </Relationships>\n";

    let slide_layout_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <p:sldLayout xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
        xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
        xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" type=\"blank\" preserve=\"1\">\n\
        <p:cSld name=\"Boş\"><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>\
        <p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr></p:spTree></p:cSld>\n\
        <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>\n\
        </p:sldLayout>\n";

    let slide_layout_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n\
        <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster\" Target=\"../slideMasters/slideMaster1.xml\"/>\n\
        </Relationships>\n";

    let theme_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"OdakPDF\">\n\
        <a:themeElements>\n\
        <a:clrScheme name=\"Odak\"><a:dk1><a:srgbClr val=\"0F172A\"/></a:dk1><a:lt1><a:srgbClr val=\"FFFFFF\"/></a:lt1>\
        <a:dk2><a:srgbClr val=\"1E293B\"/></a:dk2><a:lt2><a:srgbClr val=\"F8FAFC\"/></a:lt2>\
        <a:accent1><a:srgbClr val=\"1D4ED8\"/></a:accent1><a:accent2><a:srgbClr val=\"059669\"/></a:accent2>\
        <a:accent3><a:srgbClr val=\"D97706\"/></a:accent3><a:accent4><a:srgbClr val=\"7C3AED\"/></a:accent4>\
        <a:accent5><a:srgbClr val=\"0284C7\"/></a:accent5><a:accent6><a:srgbClr val=\"DC2626\"/></a:accent6>\
        <a:hlink><a:srgbClr val=\"2563EB\"/></a:hlink><a:folHlink><a:srgbClr val=\"6D28D9\"/></a:folHlink></a:clrScheme>\n\
        <a:fontScheme name=\"OdakFont\"><a:majorFont><a:latin typeface=\"Liberation Sans\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/></a:majorFont>\
        <a:minorFont><a:latin typeface=\"Liberation Sans\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/></a:minorFont></a:fontScheme>\n\
        <a:fmtScheme name=\"OdakFmt\"><a:fillStyleLst><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:fillStyleLst>\
        <a:lnStyleLst><a:ln w=\"9525\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:ln></a:lnStyleLst>\
        <a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst>\
        <a:bgFillStyleLst><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme>\n\
        </a:themeElements></a:theme>\n";

    let mut zip = ZipWriter::new();
    zip.add_utf8_text("[Content_Types].xml", &content_types)?;
    zip.add_utf8_text("_rels/.rels", root_rels)?;
    zip.add_utf8_text("ppt/presentation.xml", &presentation_xml)?;
    zip.add_utf8_text("ppt/_rels/presentation.xml.rels", &pres_rels)?;
    zip.add_utf8_text("ppt/slideMasters/slideMaster1.xml", slide_master_xml)?;
    zip.add_utf8_text("ppt/slideMasters/_rels/slideMaster1.xml.rels", slide_master_rels)?;
    zip.add_utf8_text("ppt/slideLayouts/slideLayout1.xml", slide_layout_xml)?;
    zip.add_utf8_text("ppt/slideLayouts/_rels/slideLayout1.xml.rels", slide_layout_rels)?;
    zip.add_utf8_text("ppt/theme/theme1.xml", theme_xml)?;

    for (i, (sxml, srel)) in slide_xmls.iter().zip(slide_rels_xmls.iter()).enumerate() {
        let num = i + 1;
        zip.add_utf8_text(&format!("ppt/slides/slide{num}.xml"), sxml)?;
        zip.add_utf8_text(&format!("ppt/slides/_rels/slide{num}.xml.rels"), srel)?;
    }
    for (fname, bytes) in media_files {
        zip.add_stored(&format!("ppt/media/{fname}"), &bytes)?;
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
        format_label: "PowerPoint (.pptx)".to_string(),
        pages_processed: pages.len() as u32,
        items_exported,
        bytes_written: bytes.len(),
        engine_used: "OdakPDF Yerleşik OOXML Motoru".to_string(),
        warnings: Vec::new(),
    })
}

fn build_pptx_textbox_xml(
    id: usize,
    x: i64,
    y: i64,
    cx: i64,
    cy: i64,
    runs: &[crate::layout::LayoutRun],
) -> String {
    let mut r_xml = String::new();
    for r in runs {
        let clean = sanitize_xml_text(&r.text);
        if clean.is_empty() {
            continue;
        }
        let sz = (r.font_size.clamp(6.0, 72.0) * 100.0).round() as i32;
        let b_attr = if r.bold { " b=\"1\"" } else { "" };
        let i_attr = if r.italic { " i=\"1\"" } else { "" };
        r_xml.push_str(&format!(
            "<a:r><a:rPr lang=\"tr-TR\" sz=\"{sz}\"{b_attr}{i_attr}><a:latin typeface=\"Liberation Sans\"/></a:rPr><a:t>{}</a:t></a:r>",
            xml_escape_text(&clean)
        ));
    }
    if r_xml.is_empty() {
        r_xml.push_str("<a:endParaRPr lang=\"tr-TR\"/>");
    }
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Metin{id}\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr>\
        <p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
        <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/></p:spPr>\
        <p:txBody><a:bodyPr wrap=\"square\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"/><a:lstStyle/>\
        <a:p>{r_xml}</a:p></p:txBody></p:sp>\n"
    )
}

fn build_pptx_table_xml(
    id: usize,
    x: i64,
    y: i64,
    cx: i64,
    cy: i64,
    tbl: &crate::layout::DetectedTable,
) -> String {
    let ncols = tbl.col_widths_pt.len().max(1);
    let col_emu = (cx / ncols as i64).max(400_000);
    let mut grid = String::new();
    for _ in 0..ncols {
        grid.push_str(&format!("<a:gridCol w=\"{col_emu}\"/>"));
    }

    let row_emu = (cy / tbl.rows.len().max(1) as i64).max(250_000);
    let mut rows_xml = String::new();
    for (ri, row) in tbl.rows.iter().enumerate() {
        let is_hdr = ri == 0 && tbl.has_header;
        rows_xml.push_str(&format!("<a:tr h=\"{row_emu}\">"));
        for cell in row {
            let b_attr = if is_hdr { " b=\"1\"" } else { "" };
            let fill = if is_hdr {
                "<a:solidFill><a:srgbClr val=\"E2E8F0\"/></a:solidFill>"
            } else {
                "<a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill>"
            };
            rows_xml.push_str(&format!(
                "<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang=\"tr-TR\" sz=\"1000\"{b_attr}/><a:t>{}</a:t></a:r></a:p></a:txBody><a:tcPr>{fill}</a:tcPr></a:tc>",
                xml_escape_text(cell)
            ));
        }
        rows_xml.push_str("</a:tr>");
    }

    format!(
        "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"Tablo{id}\"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>\
        <p:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></p:xfrm>\
        <a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\">\
        <a:tbl><a:tblPr firstRow=\"1\" bandRow=\"1\"/><a:tblGrid>{grid}</a:tblGrid>{rows_xml}</a:tbl>\
        </a:graphicData></a:graphic></p:graphicFrame>\n"
    )
}

fn build_pptx_pic_xml(id: usize, rid: &str, x: i64, y: i64, cx: i64, cy: i64) -> String {
    format!(
        "<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"Gorsel{id}\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>\
        <p:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>\
        <p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
        <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>\n"
    )
}

/// Yerel PowerPoint (`.pptx`) sunumunu slayt en-boy oranı, metin kutuları, tabloları ve görselleriyle PDF'e dönüştürür.
pub fn pptx_to_pdf_session(
    input_path: &Path,
    registry: &FontRegistry,
) -> Result<odak_core::PdfSession, ConvertOcrError> {
    let bytes = std::fs::read(input_path)?;
    let archive = ZipArchive::from_bytes(&bytes)?;
    let pres_xml = archive.get_utf8("ppt/presentation.xml")?;
    let pres_root = parse_xml(&pres_xml)?;

    let (slide_w_pt, slide_h_pt) = pres_root
        .descendants_named("sldSz")
        .first()
        .and_then(|sz| {
            let cx = sz.attr("cx")?.parse::<f64>().ok()?;
            let cy = sz.attr("cy")?.parse::<f64>().ok()?;
            Some(((cx / EMU_PER_PT) as f32, (cy / EMU_PER_PT) as f32))
        })
        .unwrap_or((720.0, 540.0));

    let mut pres_rels: HashMap<String, String> = HashMap::new();
    if let Ok(rxml) = archive.get_utf8("ppt/_rels/presentation.xml.rels") {
        if let Ok(rroot) = parse_xml(&rxml) {
            for rel in rroot.children_named("Relationship") {
                if let (Some(id), Some(target)) = (rel.attr("Id"), rel.attr("Target")) {
                    pres_rels.insert(id.to_string(), target.trim_start_matches('/').to_string());
                }
            }
        }
    }

    let mut slide_paths: Vec<String> = Vec::new();
    for sld_id in pres_root.descendants_named("sldId") {
        // r:id özniteliğini doğrudan okuyarak sayısal id ile çakışmayı önle
        if let Some(rid) = sld_id.attrs.get("r:id") {
            if let Some(target) = pres_rels.get(rid) {
                let p = if target.starts_with("ppt/") {
                    target.clone()
                } else {
                    format!("ppt/{target}")
                };
                slide_paths.push(p);
            }
        }
    }

    if slide_paths.is_empty() {
        let mut fallback: Vec<String> = archive
            .list_names()
            .iter()
            .filter(|n| n.starts_with("ppt/slides/slide") && n.ends_with(".xml"))
            .cloned()
            .collect();
        fallback.sort();
        slide_paths = fallback;
    }

    let mut rich_slides = Vec::with_capacity(slide_paths.len());
    for spath in slide_paths {
        let Ok(sxml) = archive.get_utf8(&spath) else {
            continue;
        };
        let Ok(sroot) = parse_xml(&sxml) else {
            continue;
        };

        let rels_path = spath.replace("ppt/slides/", "ppt/slides/_rels/") + ".rels";
        let mut s_rels: HashMap<String, String> = HashMap::new();
        if let Ok(srxml) = archive.get_utf8(&rels_path) {
            if let Ok(srroot) = parse_xml(&srxml) {
                for rel in srroot.children_named("Relationship") {
                    if let (Some(id), Some(target)) = (rel.attr("Id"), rel.attr("Target")) {
                        s_rels.insert(id.to_string(), target.to_string());
                    }
                }
            }
        }

        let mut elements = Vec::new();

        for pic in sroot.descendants_named("pic") {
            let (x_pt, y_top_pt, w_pt, h_pt) = read_xfrm_pt(pic, slide_w_pt, slide_h_pt);
            if let Some(blip) = pic.descendants_named("blip").first() {
                if let Some(rid) = blip.attrs.get("r:embed").map(String::as_str).or_else(|| blip.attr("embed")) {
                    if let Some(target) = s_rels.get(rid) {
                        let media_path = resolve_pptx_rel_path(target);
                        if let Ok(raw) = archive.get_bytes(&media_path) {
                            if let Ok(dyn_img) = image::load_from_memory(&raw) {
                                if let Ok(png) = encode_dynamic_image_png(&dyn_img) {
                                    elements.push(SlideElement::Image {
                                        x_pt,
                                        y_top_pt,
                                        w_pt,
                                        h_pt,
                                        png_bytes: png,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }

        for gf in sroot.descendants_named("graphicFrame") {
            if let Some(tbl) = gf.descendants_named("tbl").first() {
                let (x_pt, y_top_pt, w_pt, _) = read_xfrm_pt(gf, slide_w_pt, slide_h_pt);
                let mut rows = Vec::new();
                for (ri, tr) in tbl.children_named("tr").iter().enumerate() {
                    let mut row = Vec::new();
                    for tc in tr.children_named("tc") {
                        let txt: String = tc
                            .descendants_named("t")
                            .into_iter()
                            .map(|t| t.collect_text())
                            .collect::<Vec<_>>()
                            .join(" ");
                        row.push(RichTableCell::from_text(normalize_nfc(txt.trim()), ri == 0));
                    }
                    if !row.is_empty() {
                        rows.push(row);
                    }
                }
                if !rows.is_empty() {
                    elements.push(SlideElement::Table {
                        x_pt,
                        y_top_pt,
                        w_pt: w_pt.max(120.0),
                        rows,
                    });
                }
            }
        }

        for sp in sroot.descendants_named("sp") {
            let Some(tx_body) = sp.child("txBody") else {
                continue;
            };
            let (x_pt, y_top_pt, w_pt, h_pt) = read_xfrm_pt(sp, slide_w_pt, slide_h_pt);
            let mut paragraphs = Vec::new();
            for p in tx_body.children_named("p") {
                let align = match p.child("pPr").and_then(|pr| pr.attr("algn")) {
                    Some("ctr") => TextAlign::Center,
                    Some("r") => TextAlign::Right,
                    _ => TextAlign::Left,
                };
                let mut runs = Vec::new();
                for r in p.children_named("r") {
                    let r_pr = r.child("rPr");
                    let bold = r_pr.and_then(|pr| pr.attr("b")).is_some_and(|v| v == "1" || v == "true");
                    let italic = r_pr.and_then(|pr| pr.attr("i")).is_some_and(|v| v == "1" || v == "true");
                    let font_size = r_pr
                        .and_then(|pr| pr.attr("sz"))
                        .and_then(|v| v.parse::<f32>().ok())
                        .map(|s| (s / 100.0).clamp(7.0, 64.0))
                        .unwrap_or(14.0);
                    let color_rgb = r_pr
                        .and_then(|pr| pr.descendants_named("srgbClr").first().copied())
                        .and_then(|c| c.attr("val"))
                        .and_then(parse_hex_rgb)
                        .unwrap_or([0.07, 0.09, 0.14]);
                    let txt: String = r
                        .children_named("t")
                        .into_iter()
                        .map(|t| t.collect_text())
                        .collect();
                    if !txt.is_empty() {
                        runs.push(RichRun {
                            text: normalize_nfc(&txt),
                            bold,
                            italic,
                            font_size,
                            color_rgb,
                            font_family: "Liberation Sans".to_string(),
                        });
                    }
                }
                if !runs.is_empty() {
                    paragraphs.push((runs, align));
                }
            }
            if !paragraphs.is_empty() {
                elements.push(SlideElement::TextBox {
                    x_pt,
                    y_top_pt,
                    w_pt: w_pt.max(60.0),
                    h_pt: h_pt.max(20.0),
                    paragraphs,
                });
            }
        }

        rich_slides.push(RichSlide {
            width_pt: slide_w_pt,
            height_pt: slide_h_pt,
            bg_rgb: Some([1.0, 1.0, 1.0]),
            elements,
        });
    }

    let title = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(normalize_nfc)
        .unwrap_or_else(|| "PowerPoint Sunumu".to_string());

    render_slides_to_session(&rich_slides, &title, registry)
}

fn read_xfrm_pt(node: &XmlNode, slide_w: f32, slide_h: f32) -> (f32, f32, f32, f32) {
    if let Some(xfrm) = node.descendants_named("xfrm").first() {
        let x = xfrm
            .child("off")
            .and_then(|o| o.attr("x"))
            .and_then(|v| v.parse::<f64>().ok())
            .map(|e| (e / EMU_PER_PT) as f32)
            .unwrap_or(36.0);
        let y = xfrm
            .child("off")
            .and_then(|o| o.attr("y"))
            .and_then(|v| v.parse::<f64>().ok())
            .map(|e| (e / EMU_PER_PT) as f32)
            .unwrap_or(36.0);
        let w = xfrm
            .child("ext")
            .and_then(|e| e.attr("cx"))
            .and_then(|v| v.parse::<f64>().ok())
            .map(|e| (e / EMU_PER_PT) as f32)
            .unwrap_or((slide_w - 72.0).max(80.0));
        let h = xfrm
            .child("ext")
            .and_then(|e| e.attr("cy"))
            .and_then(|v| v.parse::<f64>().ok())
            .map(|e| (e / EMU_PER_PT) as f32)
            .unwrap_or((slide_h - 72.0).max(40.0));
        return (x.max(0.0), y.max(0.0), w.max(20.0), h.max(16.0));
    }
    (36.0, 36.0, (slide_w - 72.0).max(80.0), 80.0)
}

fn resolve_pptx_rel_path(target: &str) -> String {
    let cleaned = target.replace('\\', "/");
    if let Some(rest) = cleaned.strip_prefix("../") {
        format!("ppt/{rest}")
    } else if cleaned.starts_with("ppt/") {
        cleaned
    } else {
        format!("ppt/slides/{}", cleaned.trim_start_matches('/'))
    }
}
