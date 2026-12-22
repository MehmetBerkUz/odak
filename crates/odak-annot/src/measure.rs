use chrono::Local;
use lopdf::{Dictionary, Document, Object};
use odak_core::{encode_pdf_date, object_to_text, pdf_text_object, PdfSession};
use odak_fonts::FontRegistry;
use odak_tr_locale::{format_number_tr, normalize_nfc};

use crate::appearance::{bbox_of_points, build_measurement_appearance};
use crate::crud::{
    append_page_annot, deref_dict, deref_obj, new_nm_uuid, read_single_record, rect_array,
    rgb_array, set_ap_normal, set_border_style,
};
use crate::error::AnnotError;
use crate::model::{
    AnnotationKind, AnnotationRecord, LineEndingStyle, MeasureUnit, PageScaleCalibration,
};

/// Sayfa numarasına ait ölçü kalibrasyonunu (`/VP` / `/Measure`) okur; yoksa 1:1 mm döner.
pub fn get_page_scale(
    doc: &Document,
    page_number: u32,
) -> Result<PageScaleCalibration, AnnotError> {
    let page_id = doc
        .get_pages()
        .get(&page_number)
        .copied()
        .ok_or(AnnotError::InvalidPage(page_number))?;
    let page_dict = doc.get_dictionary(page_id).map_err(odak_core::CoreError::from)?;

    let Some(vp_obj) = page_dict.get(b"VP").ok() else {
        return Ok(PageScaleCalibration::default());
    };
    let Object::Array(vp_arr) = deref_obj(doc, vp_obj) else {
        return Ok(PageScaleCalibration::default());
    };
    let Some(first_vp) = vp_arr.first().and_then(|o| deref_dict(doc, o)) else {
        return Ok(PageScaleCalibration::default());
    };
    let Some(measure_obj) = first_vp.get(b"Measure").ok() else {
        return Ok(PageScaleCalibration::default());
    };
    let Some(md) = deref_dict(doc, measure_obj) else {
        return Ok(PageScaleCalibration::default());
    };

    let units_per_pt = md
        .get(b"OdakUnitsPerPt")
        .ok()
        .and_then(|o| match deref_obj(doc, o) {
            Object::Real(r) => Some(*r),
            Object::Integer(i) => Some(*i as f64),
            _ => None,
        })
        .or_else(|| {
            md.get(b"X")
                .ok()
                .and_then(|o| match deref_obj(doc, o) {
                    Object::Array(arr) => arr.first(),
                    _ => None,
                })
                .and_then(|x0| deref_dict(doc, x0))
                .and_then(|xd| xd.get(b"C").ok())
                .and_then(|o| match deref_obj(doc, o) {
                    Object::Real(r) => Some(*r),
                    Object::Integer(i) => Some(*i as f64),
                    _ => None,
                })
        })
        .filter(|&v| v.is_finite() && v > 0.0)
        .unwrap_or_else(|| MeasureUnit::Mm.default_units_per_pt());

    let unit = md
        .get(b"OdakUnit")
        .ok()
        .and_then(|o| object_to_text(deref_obj(doc, o)))
        .or_else(|| {
            md.get(b"X")
                .ok()
                .and_then(|o| match deref_obj(doc, o) {
                    Object::Array(arr) => arr.first(),
                    _ => None,
                })
                .and_then(|x0| deref_dict(doc, x0))
                .and_then(|xd| xd.get(b"U").ok())
                .and_then(|o| object_to_text(deref_obj(doc, o)))
        })
        .map(|s| MeasureUnit::from_str_code(&s))
        .unwrap_or(MeasureUnit::Mm);

    let precision = md
        .get(b"OdakPrecision")
        .ok()
        .and_then(|o| deref_obj(doc, o).as_i64().ok())
        .map(|p| p.clamp(0, 4) as u8)
        .unwrap_or(2);

    let scale_label = md
        .get(b"OdakScaleLabel")
        .or_else(|_| md.get(b"R"))
        .ok()
        .and_then(|o| object_to_text(deref_obj(doc, o)))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "1:1 (Gerçek Boyut)".to_string());

    Ok(PageScaleCalibration {
        scale_label,
        unit,
        units_per_pt,
        precision,
    })
}

/// Bir veya tüm sayfalara teknik çizim ölçek kalibrasyonu (`/VP` + `/Measure`) uygular.
pub fn set_page_scale(
    session: &mut PdfSession,
    page_number: u32,
    calibration: &PageScaleCalibration,
    apply_to_all_pages: bool,
) -> Result<PageScaleCalibration, AnnotError> {
    if !calibration.units_per_pt.is_finite() || calibration.units_per_pt <= 0.0 {
        return Err(AnnotError::InvalidGeometry(
            "Ölçek katsayısı sıfırdan büyük olmalıdır.".into(),
        ));
    }

    let target_pages: Vec<u32> = if apply_to_all_pages {
        (1..=session.page_count()).collect()
    } else {
        let _ = session.page_object_id(page_number)?;
        vec![page_number]
    };

    let mut page_bboxes = Vec::with_capacity(target_pages.len());
    for &p in &target_pages {
        let pid = session.page_object_id(p)?;
        let geom = session.page_geometry(p)?;
        page_bboxes.push((pid, geom.crop_box));
    }

    session.apply_mutation_with::<_, _, AnnotError>("Sayfa ölçüm ölçeğini ayarla", |tx| {
        for (pid, bbox) in &page_bboxes {
            let m_dict = build_measure_dict(calibration);
            let m_id = tx.add_object(m_dict);

            let mut vp = Dictionary::new();
            vp.set("Type", Object::Name(b"Viewport".to_vec()));
            vp.set("Name", pdf_text_object(&calibration.scale_label));
            vp.set("BBox", rect_array(*bbox));
            vp.set("Measure", Object::Reference(m_id));

            if let Ok(Object::Dictionary(page_dict)) = tx.get_object_mut(*pid) {
                page_dict.set("VP", Object::Array(vec![Object::Dictionary(vp)]));
            }
        }
        Ok(())
    })?;

    Ok(calibration.clone())
}

/// Sayfa üzerinde çizilen iki noktalı referans doğrusundan gerçek uzunluğa göre ölçek kalibre eder.
pub fn calibrate_scale_from_segment(
    p1: [f32; 2],
    p2: [f32; 2],
    known_length: f64,
    unit: MeasureUnit,
    precision: u8,
) -> Result<PageScaleCalibration, AnnotError> {
    let dx = (p2[0] - p1[0]) as f64;
    let dy = (p2[1] - p1[1]) as f64;
    let dist_pt = (dx * dx + dy * dy).sqrt();
    if !dist_pt.is_finite() || dist_pt < 0.5 {
        return Err(AnnotError::InvalidGeometry(
            "Kalibrasyon için seçilen doğru parçası çok kısa.".into(),
        ));
    }
    if !known_length.is_finite() || known_length <= 0.0 {
        return Err(AnnotError::InvalidGeometry(
            "Bilinen gerçek uzunluk sıfırdan büyük olmalıdır.".into(),
        ));
    }

    let units_per_pt = known_length / dist_pt;
    let prec = precision.min(4);
    let ratio = units_per_pt / unit.default_units_per_pt();
    let scale_label = if (ratio - 1.0).abs() < 0.02 {
        "1:1 (Gerçek Boyut)".to_string()
    } else if ratio >= 1.5 {
        format!("1:{:.0} ({})", ratio.round(), unit.label())
    } else {
        format!(
            "Özel ({} {})",
            format_number_tr(known_length, prec as usize),
            unit.label()
        )
    };

    Ok(PageScaleCalibration {
        scale_label,
        unit,
        units_per_pt,
        precision: prec,
    })
}

/// Sayısal ölçüm değerini Türkçe biçimlendirme (`12,45 m`, `48,20 m²`) ile metne çevirir.
pub fn format_measurement_tr(
    value: f64,
    unit: MeasureUnit,
    is_area: bool,
    precision: u8,
) -> String {
    let unit_str = if is_area {
        unit.area_label()
    } else {
        unit.label()
    };
    format!(
        "{} {}",
        format_number_tr(value, precision.min(6) as usize),
        unit_str
    )
}

/// Sayfa üzerine kalibreli mesafe ölçümü (`/Line` + `LineDimension`) ekler.
#[allow(clippy::too_many_arguments)]
pub fn add_distance_measurement(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
    page_number: u32,
    p1: [f32; 2],
    p2: [f32; 2],
    color_rgb: [f32; 3],
    border_width: f32,
    opacity: f32,
    author: &str,
    contents_opt: Option<&str>,
) -> Result<AnnotationRecord, AnnotError> {
    let page_id = session.page_object_id(page_number)?;
    let scale = get_page_scale(&session.doc, page_number)?;
    let dx = (p2[0] - p1[0]) as f64;
    let dy = (p2[1] - p1[1]) as f64;
    let dist_pt = (dx * dx + dy * dy).sqrt();
    if dist_pt < 0.5 {
        return Err(AnnotError::InvalidGeometry(
            "Mesafe ölçümü için en az 1 noktalık aralık gerekir.".into(),
        ));
    }

    let val = dist_pt * scale.units_per_pt;
    let display = format_measurement_tr(val, scale.unit, false, scale.precision);
    let rect = bbox_of_points(&[p1, p2], 24.0);
    let line_pts = [p1[0], p1[1], p2[0], p2[1]];

    let contents_nfc = normalize_nfc(
        contents_opt
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&display),
    );
    let author_nfc = normalize_nfc(author);
    let now_pdf = encode_pdf_date(Local::now());
    let nm = new_nm_uuid();

    let created_id = session.apply_mutation_with::<_, _, AnnotError>("Mesafe ölçümü ekle", |tx| {
        let ap_id = build_measurement_appearance(
            tx,
            font_registry,
            AnnotationKind::MeasureDistance,
            rect,
            Some(line_pts),
            &[],
            color_rgb,
            None,
            border_width,
            opacity,
            &display,
        )?;
        let m_id = tx.add_object(build_measure_dict(&scale));

        let mut dict = Dictionary::new();
        dict.set("Type", Object::Name(b"Annot".to_vec()));
        dict.set("Subtype", Object::Name(b"Line".to_vec()));
        dict.set("IT", Object::Name(b"LineDimension".to_vec()));
        dict.set("Rect", rect_array(rect));
        dict.set("L", rect_array(line_pts));
        dict.set(
            "LE",
            Object::Array(vec![
                Object::Name(LineEndingStyle::OpenArrow.to_pdf_name().as_bytes().to_vec()),
                Object::Name(LineEndingStyle::OpenArrow.to_pdf_name().as_bytes().to_vec()),
            ]),
        );
        dict.set("Measure", Object::Reference(m_id));
        dict.set("OdakMeasureValue", Object::Real(val));
        dict.set("OdakMeasureUnit", pdf_text_object(scale.unit.xfdf_label()));
        dict.set("OdakMeasureDisplay", pdf_text_object(&display));
        dict.set("NM", pdf_text_object(&nm));
        dict.set("P", Object::Reference(page_id));
        dict.set("F", Object::Integer(4));
        dict.set("C", rgb_array(color_rgb));
        dict.set("CA", Object::Real(opacity.clamp(0.05, 1.0) as f64));
        set_border_style(&mut dict, border_width);
        dict.set("T", pdf_text_object(&author_nfc));
        dict.set("Subj", pdf_text_object("Mesafe Ölçümü"));
        dict.set("Contents", pdf_text_object(&contents_nfc));
        dict.set("CreationDate", pdf_text_object(&now_pdf));
        dict.set("M", pdf_text_object(&now_pdf));
        set_ap_normal(&mut dict, ap_id);

        let id = tx.add_object(dict);
        append_page_annot(tx, page_id, id)?;
        Ok(id)
    })?;

    read_single_record(&session.doc, page_number, created_id)
}

/// Sayfa üzerine kalibreli çevre ölçümü (`/PolyLine` + `PolyLineDimension`) ekler.
#[allow(clippy::too_many_arguments)]
pub fn add_perimeter_measurement(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
    page_number: u32,
    vertices: &[[f32; 2]],
    color_rgb: [f32; 3],
    border_width: f32,
    opacity: f32,
    author: &str,
    contents_opt: Option<&str>,
) -> Result<AnnotationRecord, AnnotError> {
    if vertices.len() < 2 {
        return Err(AnnotError::InvalidGeometry(
            "Çevre ölçümü için en az 2 köşe noktası gerekir.".into(),
        ));
    }
    let page_id = session.page_object_id(page_number)?;
    let scale = get_page_scale(&session.doc, page_number)?;

    let mut total_pt = 0.0_f64;
    for pair in vertices.windows(2) {
        let dx = (pair[1][0] - pair[0][0]) as f64;
        let dy = (pair[1][1] - pair[0][1]) as f64;
        total_pt += (dx * dx + dy * dy).sqrt();
    }

    let val = total_pt * scale.units_per_pt;
    let display = format_measurement_tr(val, scale.unit, false, scale.precision);
    let rect = bbox_of_points(vertices, 24.0);
    let contents_nfc = normalize_nfc(
        contents_opt
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&display),
    );
    let author_nfc = normalize_nfc(author);
    let now_pdf = encode_pdf_date(Local::now());
    let nm = new_nm_uuid();

    let created_id = session.apply_mutation_with::<_, _, AnnotError>("Çevre ölçümü ekle", |tx| {
        let ap_id = build_measurement_appearance(
            tx,
            font_registry,
            AnnotationKind::MeasurePerimeter,
            rect,
            None,
            vertices,
            color_rgb,
            None,
            border_width,
            opacity,
            &display,
        )?;
        let m_id = tx.add_object(build_measure_dict(&scale));

        let mut dict = Dictionary::new();
        dict.set("Type", Object::Name(b"Annot".to_vec()));
        dict.set("Subtype", Object::Name(b"PolyLine".to_vec()));
        dict.set("IT", Object::Name(b"PolyLineDimension".to_vec()));
        dict.set("Rect", rect_array(rect));
        dict.set(
            "Vertices",
            Object::Array(
                vertices
                    .iter()
                    .flat_map(|p| [Object::Real(p[0] as f64), Object::Real(p[1] as f64)])
                    .collect(),
            ),
        );
        dict.set("Measure", Object::Reference(m_id));
        dict.set("OdakMeasureValue", Object::Real(val));
        dict.set("OdakMeasureUnit", pdf_text_object(scale.unit.xfdf_label()));
        dict.set("OdakMeasureDisplay", pdf_text_object(&display));
        dict.set("NM", pdf_text_object(&nm));
        dict.set("P", Object::Reference(page_id));
        dict.set("F", Object::Integer(4));
        dict.set("C", rgb_array(color_rgb));
        dict.set("CA", Object::Real(opacity.clamp(0.05, 1.0) as f64));
        set_border_style(&mut dict, border_width);
        dict.set("T", pdf_text_object(&author_nfc));
        dict.set("Subj", pdf_text_object("Çevre Ölçümü"));
        dict.set("Contents", pdf_text_object(&contents_nfc));
        dict.set("CreationDate", pdf_text_object(&now_pdf));
        dict.set("M", pdf_text_object(&now_pdf));
        set_ap_normal(&mut dict, ap_id);

        let id = tx.add_object(dict);
        append_page_annot(tx, page_id, id)?;
        Ok(id)
    })?;

    read_single_record(&session.doc, page_number, created_id)
}

/// Sayfa üzerine kalibreli alan ölçümü (`/Polygon` + `PolygonDimension`, Shoelace formülü) ekler.
#[allow(clippy::too_many_arguments)]
pub fn add_area_measurement(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
    page_number: u32,
    vertices: &[[f32; 2]],
    color_rgb: [f32; 3],
    interior_rgb: Option<[f32; 3]>,
    border_width: f32,
    opacity: f32,
    author: &str,
    contents_opt: Option<&str>,
) -> Result<AnnotationRecord, AnnotError> {
    if vertices.len() < 3 {
        return Err(AnnotError::InvalidGeometry(
            "Alan ölçümü için en az 3 köşe noktası gerekir.".into(),
        ));
    }
    let page_id = session.page_object_id(page_number)?;
    let scale = get_page_scale(&session.doc, page_number)?;

    // Shoelace formülü (PDF nokta karesi)
    let mut twice_area = 0.0_f64;
    let n = vertices.len();
    for i in 0..n {
        let j = (i + 1) % n;
        twice_area += (vertices[i][0] as f64) * (vertices[j][1] as f64)
            - (vertices[j][0] as f64) * (vertices[i][1] as f64);
    }
    let area_pt2 = 0.5 * twice_area.abs();
    let val = area_pt2 * scale.units_per_pt * scale.units_per_pt;
    let display = format_measurement_tr(val, scale.unit, true, scale.precision);
    let rect = bbox_of_points(vertices, 24.0);
    let fill = interior_rgb.unwrap_or(color_rgb);

    let contents_nfc = normalize_nfc(
        contents_opt
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&display),
    );
    let author_nfc = normalize_nfc(author);
    let now_pdf = encode_pdf_date(Local::now());
    let nm = new_nm_uuid();

    let created_id = session.apply_mutation_with::<_, _, AnnotError>("Alan ölçümü ekle", |tx| {
        let ap_id = build_measurement_appearance(
            tx,
            font_registry,
            AnnotationKind::MeasureArea,
            rect,
            None,
            vertices,
            color_rgb,
            Some(fill),
            border_width,
            opacity,
            &display,
        )?;
        let m_id = tx.add_object(build_measure_dict(&scale));

        let mut dict = Dictionary::new();
        dict.set("Type", Object::Name(b"Annot".to_vec()));
        dict.set("Subtype", Object::Name(b"Polygon".to_vec()));
        dict.set("IT", Object::Name(b"PolygonDimension".to_vec()));
        dict.set("Rect", rect_array(rect));
        dict.set(
            "Vertices",
            Object::Array(
                vertices
                    .iter()
                    .flat_map(|p| [Object::Real(p[0] as f64), Object::Real(p[1] as f64)])
                    .collect(),
            ),
        );
        dict.set("Measure", Object::Reference(m_id));
        dict.set("OdakMeasureValue", Object::Real(val));
        dict.set("OdakMeasureUnit", pdf_text_object(scale.unit.xfdf_label()));
        dict.set("OdakMeasureDisplay", pdf_text_object(&display));
        dict.set("NM", pdf_text_object(&nm));
        dict.set("P", Object::Reference(page_id));
        dict.set("F", Object::Integer(4));
        dict.set("C", rgb_array(color_rgb));
        dict.set("IC", rgb_array(fill));
        dict.set("CA", Object::Real(opacity.clamp(0.05, 1.0) as f64));
        set_border_style(&mut dict, border_width);
        dict.set("T", pdf_text_object(&author_nfc));
        dict.set("Subj", pdf_text_object("Alan Ölçümü"));
        dict.set("Contents", pdf_text_object(&contents_nfc));
        dict.set("CreationDate", pdf_text_object(&now_pdf));
        dict.set("M", pdf_text_object(&now_pdf));
        set_ap_normal(&mut dict, ap_id);

        let id = tx.add_object(dict);
        append_page_annot(tx, page_id, id)?;
        Ok(id)
    })?;

    read_single_record(&session.doc, page_number, created_id)
}

fn build_measure_dict(scale: &PageScaleCalibration) -> Dictionary {
    let mut x_entry = Dictionary::new();
    x_entry.set("Type", Object::Name(b"NumberFormat".to_vec()));
    x_entry.set("U", pdf_text_object(scale.unit.xfdf_label()));
    x_entry.set("C", Object::Real(scale.units_per_pt));
    x_entry.set("F", Object::Name(b"D".to_vec()));
    x_entry.set("D", Object::Integer(10i64.pow(scale.precision.min(4) as u32)));
    x_entry.set("RD", pdf_text_object(","));
    x_entry.set("RT", pdf_text_object("."));

    let mut d_entry = x_entry.clone();
    d_entry.set("C", Object::Real(1.0));

    let mut a_entry = x_entry.clone();
    a_entry.set("U", pdf_text_object(scale.unit.area_label()));
    a_entry.set("C", Object::Real(1.0));

    let mut m = Dictionary::new();
    m.set("Type", Object::Name(b"Measure".to_vec()));
    m.set("Subtype", Object::Name(b"RL".to_vec()));
    m.set("R", pdf_text_object(&scale.scale_label));
    m.set("X", Object::Array(vec![Object::Dictionary(x_entry)]));
    m.set("D", Object::Array(vec![Object::Dictionary(d_entry)]));
    m.set("A", Object::Array(vec![Object::Dictionary(a_entry)]));
    m.set("O", Object::Array(vec![Object::Integer(0), Object::Integer(0)]));
    m.set("OdakUnitsPerPt", Object::Real(scale.units_per_pt));
    m.set("OdakUnit", pdf_text_object(scale.unit.xfdf_label()));
    m.set("OdakPrecision", Object::Integer(scale.precision as i64));
    m.set("OdakScaleLabel", pdf_text_object(&scale.scale_label));
    m
}
