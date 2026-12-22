use std::collections::{BTreeMap, HashMap, HashSet};

use lopdf::{Dictionary, Document, Object, ObjectId, StringFormat};
use odak_core::{
    object_to_text, pdf_text_object, DocumentTransaction, PdfSession,
};
use odak_fonts::FontRegistry;
use odak_tr_locale::{equals_ignore_case_tr, normalize_nfc};

use crate::appearance::{build_field_appearance_in_tx, sanitize_pdf_state_name};
use crate::error::FormError;
use crate::js_engine::{
    evaluate_calculation_field, evaluate_validation_field, evaluate_visibility_rule,
    format_calc_preset_to_js,
};
use crate::model::{
    normalize_rect_f32, CalculationSpec, CreateFormFieldRequest, FieldValidationResult,
    FormFieldKind, FormFieldRecord, FormRecalcReport, FormTextAlign, UpdateFormFieldRequest,
    ValidationSpec, VisibilityRule,
};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
struct StoredFormMeta {
    #[serde(default)]
    pub kind_override: Option<FormFieldKind>,
    #[serde(default)]
    pub export_value: Option<String>,
    #[serde(default)]
    pub align: FormTextAlign,
    #[serde(default)]
    pub font_family: Option<String>,
    #[serde(default)]
    pub font_size: Option<f32>,
    #[serde(default)]
    pub text_rgb: Option<[f32; 3]>,
    #[serde(default)]
    pub border_rgb: Option<Option<[f32; 3]>>,
    #[serde(default)]
    pub fill_rgb: Option<Option<[f32; 3]>>,
    #[serde(default)]
    pub calculation: CalculationSpec,
    #[serde(default)]
    pub validation: ValidationSpec,
    #[serde(default)]
    pub visibility_rule: Option<VisibilityRule>,
}

fn obj_to_f32(obj: &Object) -> Option<f32> {
    match obj {
        Object::Real(v) => Some(*v as f32),
        Object::Integer(v) => Some(*v as f32),
        _ => None,
    }
}

fn resolve_obj<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Object> {
    let mut cur = obj;
    for _ in 0..8 {
        match cur {
            Object::Reference(id) => cur = doc.objects.get(id)?,
            _ => return Some(cur),
        }
    }
    Some(cur)
}

fn resolve_dict<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Dictionary> {
    match resolve_obj(doc, obj)? {
        Object::Dictionary(d) => Some(d),
        Object::Stream(s) => Some(&s.dict),
        _ => None,
    }
}

fn read_inherited_attr<'a>(
    doc: &'a Document,
    widget: &'a Dictionary,
    key: &[u8],
) -> Option<&'a Object> {
    if let Ok(val) = widget.get(key) {
        return Some(val);
    }
    let mut cur = widget.get(b"Parent").and_then(|o| o.as_reference()).ok();
    for _ in 0..6 {
        let pid = cur?;
        let pdict = doc.get_dictionary(pid).ok()?;
        if let Ok(val) = pdict.get(key) {
            return Some(val);
        }
        cur = pdict.get(b"Parent").and_then(|o| o.as_reference()).ok();
    }
    None
}

fn read_rect(doc: &Document, dict: &Dictionary) -> Option<[f32; 4]> {
    let arr = dict
        .get(b"Rect")
        .ok()
        .and_then(|o| resolve_obj(doc, o))
        .and_then(|o| o.as_array().ok())?;
    if arr.len() < 4 {
        return None;
    }
    Some(normalize_rect_f32([
        obj_to_f32(&arr[0])?,
        obj_to_f32(&arr[1])?,
        obj_to_f32(&arr[2])?,
        obj_to_f32(&arr[3])?,
    ]))
}

fn read_full_field_name(doc: &Document, widget: &Dictionary) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Ok(t) = widget.get(b"T") {
        if let Some(s) = object_to_text(t) {
            if !s.trim().is_empty() {
                parts.push(s.trim().to_string());
            }
        }
    }
    let mut cur = widget.get(b"Parent").and_then(|o| o.as_reference()).ok();
    for _ in 0..6 {
        let Some(pid) = cur else { break };
        let Ok(pdict) = doc.get_dictionary(pid) else {
            break;
        };
        if let Ok(t) = pdict.get(b"T") {
            if let Some(s) = object_to_text(t) {
                if !s.trim().is_empty() {
                    parts.push(s.trim().to_string());
                }
            }
        }
        cur = pdict.get(b"Parent").and_then(|o| o.as_reference()).ok();
    }
    parts.reverse();
    normalize_nfc(&parts.join("."))
}

fn extract_export_value_from_ap(doc: &Document, dict: &Dictionary) -> Option<String> {
    let ap = dict.get(b"AP").ok().and_then(|o| resolve_dict(doc, o))?;
    let n_obj = ap.get(b"N").ok()?;
    let states = resolve_dict(doc, n_obj)?;
    for (k, _) in states.iter() {
        if k != b"Off" {
            return Some(String::from_utf8_lossy(k).into_owned());
        }
    }
    None
}

fn parse_js_action_text(doc: &Document, dict: &Dictionary, trigger_key: &[u8]) -> Option<String> {
    let aa = read_inherited_attr(doc, dict, b"AA")
        .and_then(|o| resolve_dict(doc, o))?;
    let action = aa.get(trigger_key).ok().and_then(|o| resolve_dict(doc, o))?;
    let js_obj = action.get(b"JS").ok()?;
    match resolve_obj(doc, js_obj)? {
        Object::Stream(s) => {
            let bytes = s.decompressed_content().unwrap_or_else(|_| s.content.clone());
            Some(normalize_nfc(&String::from_utf8_lossy(&bytes)))
        }
        other => object_to_text(other),
    }
}

fn read_options_list(doc: &Document, dict: &Dictionary) -> Vec<String> {
    let Some(opt_obj) = read_inherited_attr(doc, dict, b"Opt") else {
        return Vec::new();
    };
    let Some(arr) = resolve_obj(doc, opt_obj).and_then(|o| o.as_array().ok()) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        match resolve_obj(doc, item) {
            Some(Object::Array(pair)) if pair.len() >= 2 => {
                if let Some(lbl) = object_to_text(&pair[1]).or_else(|| object_to_text(&pair[0])) {
                    out.push(lbl);
                }
            }
            Some(other) => {
                if let Some(lbl) = object_to_text(other) {
                    out.push(lbl);
                }
            }
            None => {}
        }
    }
    out
}

/// Belgedeki tüm etkileşimli form alanlarını listeler (`/FT /Sig` kapsam gereği filtrelenir).
pub fn list_form_fields(doc: &Document) -> Vec<FormFieldRecord> {
    let mut out = Vec::new();
    let pages: BTreeMap<u32, ObjectId> = doc.get_pages();

    for (&page_number, &page_id) in &pages {
        let Ok(page_dict) = doc.get_dictionary(page_id) else {
            continue;
        };
        let Ok(annots_obj) = page_dict.get(b"Annots") else {
            continue;
        };
        let Some(annots) = resolve_obj(doc, annots_obj).and_then(|o| o.as_array().ok()) else {
            continue;
        };
        for item in annots {
            let Ok(wid) = item.as_reference() else {
                continue;
            };
            let Ok(dict) = doc.get_dictionary(wid) else {
                continue;
            };
            if dict.get(b"Subtype").and_then(|o| o.as_name()).ok() != Some(b"Widget") {
                continue;
            }
            if let Some(rec) = parse_widget_record(doc, page_number, wid, dict) {
                out.push(rec);
            }
        }
    }
    out
}

fn parse_widget_record(
    doc: &Document,
    page_number: u32,
    wid: ObjectId,
    dict: &Dictionary,
) -> Option<FormFieldRecord> {
    let ft = read_inherited_attr(doc, dict, b"FT")
        .and_then(|o| o.as_name().ok())
        .unwrap_or(b"Tx");
    // Kapsam kuralı: imza alanları kesinlikle hariç tutulur
    if ft == b"Sig" {
        return None;
    }

    let stored_meta: StoredFormMeta = read_inherited_attr(doc, dict, b"OdakFormMeta")
        .and_then(|o| resolve_obj(doc, o))
        .and_then(object_to_text)
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default();

    let ff = read_inherited_attr(doc, dict, b"Ff")
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0);

    let kind = stored_meta.kind_override.unwrap_or(match ft {
        b"Btn" => {
            if (ff & (1 << 15)) != 0 {
                FormFieldKind::Radio
            } else {
                FormFieldKind::Checkbox
            }
        }
        b"Ch" => {
            if (ff & (1 << 17)) != 0 {
                FormFieldKind::Dropdown
            } else {
                FormFieldKind::ListBox
            }
        }
        _ => FormFieldKind::Text,
    });

    let rect = read_rect(doc, dict)?;
    let name = {
        let n = read_full_field_name(doc, dict);
        if n.is_empty() {
            format!("alan_{}", wid.0)
        } else {
            n
        }
    };
    let tooltip = read_inherited_attr(doc, dict, b"TU")
        .and_then(|o| resolve_obj(doc, o))
        .and_then(object_to_text)
        .unwrap_or_default();

    let export_value = stored_meta
        .export_value
        .clone()
        .or_else(|| extract_export_value_from_ap(doc, dict))
        .unwrap_or_else(|| "Yes".to_string());

    let value = match kind {
        FormFieldKind::Radio => {
            let as_obj = dict.get(b"AS").ok();
            let raw_state = match as_obj.and_then(|o| resolve_obj(doc, o)) {
                Some(Object::Name(n)) => Some(String::from_utf8_lossy(n).into_owned()),
                Some(other) => object_to_text(other),
                None => match read_inherited_attr(doc, dict, b"V").and_then(|o| resolve_obj(doc, o))
                {
                    Some(Object::Name(n)) => Some(String::from_utf8_lossy(n).into_owned()),
                    Some(other) => object_to_text(other),
                    None => None,
                },
            };
            match raw_state {
                Some(s) if !s.eq_ignore_ascii_case("Off") && equals_ignore_case_tr(s.trim(), &export_value) => {
                    s
                }
                _ => String::new(),
            }
        }
        FormFieldKind::Checkbox => {
            let v_obj = read_inherited_attr(doc, dict, b"V").or_else(|| dict.get(b"AS").ok());
            match v_obj.and_then(|o| resolve_obj(doc, o)) {
                Some(Object::Name(n)) => {
                    let s = String::from_utf8_lossy(n).into_owned();
                    if s.eq_ignore_ascii_case("Off") {
                        String::new()
                    } else {
                        s
                    }
                }
                Some(other) => object_to_text(other).unwrap_or_default(),
                None => String::new(),
            }
        }
        _ => read_inherited_attr(doc, dict, b"V")
            .and_then(|o| resolve_obj(doc, o))
            .and_then(object_to_text)
            .unwrap_or_default(),
    };

    let default_value = read_inherited_attr(doc, dict, b"DV")
        .and_then(|o| resolve_obj(doc, o))
        .and_then(object_to_text)
        .unwrap_or_default();

    let options = read_options_list(doc, dict);
    let required = (ff & (1 << 1)) != 0;
    let read_only = (ff & 1) != 0;
    let multiline = kind == FormFieldKind::Text && (ff & (1 << 12)) != 0;

    let annot_flags = dict.get(b"F").and_then(|o| o.as_i64()).unwrap_or(4);
    let hidden = (annot_flags & 2) != 0;

    let quadding = read_inherited_attr(doc, dict, b"Q")
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0);
    let align = if stored_meta.font_family.is_some() {
        stored_meta.align
    } else {
        match quadding {
            1 => FormTextAlign::Center,
            2 => FormTextAlign::Right,
            _ => FormTextAlign::Left,
        }
    };

    let mut calculation = stored_meta.calculation.clone();
    if matches!(calculation, CalculationSpec::None) {
        if let Some(js) = parse_js_action_text(doc, dict, b"C") {
            if !js.trim().is_empty() {
                calculation = CalculationSpec::CustomJs { script: js };
            }
        }
    }

    let mut validation = stored_meta.validation.clone();
    if validation.custom_js.is_none() {
        if let Some(js) = parse_js_action_text(doc, dict, b"V") {
            if !js.trim().is_empty() {
                validation.custom_js = Some(js);
            }
        }
    }

    Some(FormFieldRecord {
        widget_id: wid,
        page_number,
        kind,
        name,
        tooltip,
        value,
        default_value,
        export_value,
        rect,
        options,
        required,
        read_only,
        multiline,
        hidden,
        align,
        font_family: stored_meta
            .font_family
            .unwrap_or_else(|| "Liberation Sans".to_string()),
        font_size: stored_meta.font_size.unwrap_or(11.0),
        text_rgb: stored_meta.text_rgb.unwrap_or([0.06, 0.09, 0.14]),
        border_rgb: stored_meta.border_rgb.unwrap_or(Some([0.55, 0.62, 0.72])),
        fill_rgb: stored_meta.fill_rgb.unwrap_or(Some([0.985, 0.99, 1.0])),
        calculation,
        validation,
        visibility_rule: stored_meta.visibility_rule,
    })
}

fn ensure_acroform_id_in_tx(tx: &mut DocumentTransaction<'_>) -> Result<ObjectId, FormError> {
    let root_id = tx
        .doc()
        .trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())?;
    let existing = tx
        .doc()
        .get_dictionary(root_id)?
        .get(b"AcroForm")
        .ok()
        .cloned();

    match existing {
        Some(Object::Reference(aid)) => Ok(aid),
        Some(Object::Dictionary(d)) => {
            let aid = tx.add_object(d);
            if let Ok(obj) = tx.get_object_mut(root_id) {
                if let Ok(cat) = obj.as_dict_mut() {
                    cat.set("AcroForm", Object::Reference(aid));
                }
            }
            Ok(aid)
        }
        _ => {
            let mut acro = Dictionary::new();
            acro.set("Fields", Object::Array(Vec::new()));
            acro.set(
                "DA",
                Object::String(b"/Helv 11 Tf 0 g".to_vec(), StringFormat::Literal),
            );
            let aid = tx.add_object(acro);
            if let Ok(obj) = tx.get_object_mut(root_id) {
                if let Ok(cat) = obj.as_dict_mut() {
                    cat.set("AcroForm", Object::Reference(aid));
                }
            }
            Ok(aid)
        }
    }
}

fn compute_ff_flags(field: &FormFieldRecord) -> i64 {
    let mut ff = 0i64;
    if field.read_only {
        ff |= 1;
    }
    if field.required {
        ff |= 1 << 1;
    }
    match field.kind {
        FormFieldKind::Text => {
            if field.multiline {
                ff |= 1 << 12;
            }
        }
        FormFieldKind::Checkbox => {}
        FormFieldKind::Radio => {
            ff |= (1 << 14) | (1 << 15);
        }
        FormFieldKind::Dropdown => {
            ff |= 1 << 17;
        }
        FormFieldKind::ListBox => {}
    }
    ff
}

fn ft_bytes(kind: FormFieldKind) -> &'static [u8] {
    match kind {
        FormFieldKind::Text => b"Tx",
        FormFieldKind::Checkbox | FormFieldKind::Radio => b"Btn",
        FormFieldKind::Dropdown | FormFieldKind::ListBox => b"Ch",
    }
}

fn write_meta_and_aa_to_dict(dict: &mut Dictionary, field: &FormFieldRecord) {
    let meta = StoredFormMeta {
        kind_override: Some(field.kind),
        export_value: Some(field.export_value.clone()),
        align: field.align,
        font_family: Some(field.font_family.clone()),
        font_size: Some(field.font_size),
        text_rgb: Some(field.text_rgb),
        border_rgb: Some(field.border_rgb),
        fill_rgb: Some(field.fill_rgb),
        calculation: field.calculation.clone(),
        validation: field.validation.clone(),
        visibility_rule: field.visibility_rule.clone(),
    };
    if let Ok(json) = serde_json::to_string(&meta) {
        dict.set("OdakFormMeta", pdf_text_object(&json));
    }

    let mut aa = Dictionary::new();
    let calc_js = match &field.calculation {
        CalculationSpec::None => None,
        CalculationSpec::Preset {
            op,
            source_fields,
            ..
        } => Some(format_calc_preset_to_js(*op, source_fields)),
        CalculationSpec::CustomJs { script } => {
            if script.trim().is_empty() {
                None
            } else {
                Some(script.clone())
            }
        }
    };
    if let Some(cjs) = calc_js {
        let mut act = Dictionary::new();
        act.set("Type", Object::Name(b"Action".to_vec()));
        act.set("S", Object::Name(b"JavaScript".to_vec()));
        act.set("JS", pdf_text_object(&cjs));
        aa.set("C", Object::Dictionary(act));
    }
    if let Some(vjs) = &field.validation.custom_js {
        if !vjs.trim().is_empty() {
            let mut act = Dictionary::new();
            act.set("Type", Object::Name(b"Action".to_vec()));
            act.set("S", Object::Name(b"JavaScript".to_vec()));
            act.set("JS", pdf_text_object(vjs));
            aa.set("V", Object::Dictionary(act));
        }
    }
    if aa.is_empty() {
        dict.remove(b"AA");
    } else {
        dict.set("AA", Object::Dictionary(aa));
    }
}

fn find_radio_group_parent(doc: &Document, group_name: &str) -> Option<ObjectId> {
    let root_id = doc.trailer.get(b"Root").and_then(|o| o.as_reference()).ok()?;
    let catalog = doc.get_dictionary(root_id).ok()?;
    let acro = catalog
        .get(b"AcroForm")
        .ok()
        .and_then(|o| resolve_dict(doc, o))?;
    let fields = acro
        .get(b"Fields")
        .ok()
        .and_then(|o| resolve_obj(doc, o))
        .and_then(|o| o.as_array().ok())?;

    for item in fields {
        let Ok(fid) = item.as_reference() else {
            continue;
        };
        let Ok(d) = doc.get_dictionary(fid) else {
            continue;
        };
        let is_btn = d.get(b"FT").and_then(|o| o.as_name()).ok() == Some(b"Btn");
        let ff = d.get(b"Ff").and_then(|o| o.as_i64()).unwrap_or(0);
        let is_radio = is_btn && (ff & (1 << 15)) != 0;
        let is_parent = d.has(b"Kids");
        if is_radio && is_parent {
            if let Some(t) = d.get(b"T").ok().and_then(object_to_text) {
                if equals_ignore_case_tr(t.trim(), group_name.trim()) {
                    return Some(fid);
                }
            }
        }
    }
    None
}

/// Yeni etkileşimli form pencere öğesi oluşturur (Text, Checkbox, Radio, Dropdown, ListBox).
pub fn create_form_field(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
    req: &CreateFormFieldRequest,
) -> Result<FormFieldRecord, FormError> {
    let clean_name = normalize_nfc(req.name.trim());
    if clean_name.is_empty() {
        return Err(FormError::InvalidInput("Form alanı adı boş olamaz.".into()));
    }
    let pages = session.doc.get_pages();
    let page_id = *pages.get(&req.page_number).ok_or_else(|| {
        FormError::InvalidInput(format!("Sayfa bulunamadı: {}", req.page_number))
    })?;

    session.apply_mutation_with(format!("Form Alanı Ekle ({clean_name})"), |tx| {
        create_form_field_in_tx(tx, font_registry, page_id, req)
    })
}

pub(crate) fn create_form_field_in_tx(
    tx: &mut DocumentTransaction<'_>,
    font_registry: &FontRegistry,
    page_id: ObjectId,
    req: &CreateFormFieldRequest,
) -> Result<FormFieldRecord, FormError> {
    let clean_name = normalize_nfc(req.name.trim());
    let export_val = sanitize_pdf_state_name(&req.export_value);
    let init_val = match req.kind {
        FormFieldKind::Checkbox => {
            if req.default_value.eq_ignore_ascii_case("true")
                || req.default_value.eq_ignore_ascii_case("yes")
                || req.default_value == export_val
            {
                export_val.clone()
            } else {
                String::new()
            }
        }
        FormFieldKind::Radio => {
            if req.default_value == export_val {
                export_val.clone()
            } else {
                String::new()
            }
        }
        _ => normalize_nfc(&req.default_value),
    };

    let mut record = FormFieldRecord {
        widget_id: (0, 0),
        page_number: req.page_number,
        kind: req.kind,
        name: clean_name.clone(),
        tooltip: normalize_nfc(req.tooltip.trim()),
        value: init_val.clone(),
        default_value: normalize_nfc(&req.default_value),
        export_value: export_val.clone(),
        rect: normalize_rect_f32(req.rect),
        options: req.options.iter().map(|s| normalize_nfc(s)).collect(),
        required: req.required,
        read_only: req.read_only,
        multiline: req.multiline,
        hidden: false,
        align: req.align,
        font_family: if req.font_family.trim().is_empty() {
            "Liberation Sans".to_string()
        } else {
            req.font_family.trim().to_string()
        },
        font_size: req.font_size.clamp(6.0, 28.0),
        text_rgb: [0.06, 0.09, 0.14],
        border_rgb: Some([0.55, 0.62, 0.72]),
        fill_rgb: Some([0.985, 0.99, 1.0]),
        calculation: CalculationSpec::None,
        validation: ValidationSpec::default(),
        visibility_rule: None,
    };

    let ap_dict = build_field_appearance_in_tx(tx, font_registry, &record)?;
    let acro_id = ensure_acroform_id_in_tx(tx)?;

    let mut widget = Dictionary::new();
    widget.set("Type", Object::Name(b"Annot".to_vec()));
    widget.set("Subtype", Object::Name(b"Widget".to_vec()));
    widget.set("P", Object::Reference(page_id));
    widget.set(
        "Rect",
        Object::Array(
            record
                .rect
                .iter()
                .map(|&v| Object::Real(v as f64))
                .collect(),
        ),
    );
    widget.set("F", Object::Integer(4));
    widget.set("AP", Object::Dictionary(ap_dict));

    if !record.tooltip.is_empty() {
        widget.set("TU", pdf_text_object(&record.tooltip));
    }

    if req.kind == FormFieldKind::Radio {
        let existing_parent = find_radio_group_parent(tx.doc(), &clean_name);
        let state_name = if init_val == export_val {
            export_val.as_bytes().to_vec()
        } else {
            b"Off".to_vec()
        };
        widget.set("AS", Object::Name(state_name));
        write_meta_and_aa_to_dict(&mut widget, &record);

        let widget_id = tx.add_object(widget);
        record.widget_id = widget_id;

        if let Some(parent_id) = existing_parent {
            if let Ok(obj) = tx.get_object_mut(widget_id) {
                if let Ok(wd) = obj.as_dict_mut() {
                    wd.set("Parent", Object::Reference(parent_id));
                }
            }
            if let Ok(p_obj) = tx.get_object_mut(parent_id) {
                if let Ok(pd) = p_obj.as_dict_mut() {
                    let mut kids = pd
                        .get(b"Kids")
                        .and_then(|o| o.as_array().cloned())
                        .unwrap_or_default();
                    kids.push(Object::Reference(widget_id));
                    pd.set("Kids", Object::Array(kids));
                    if init_val == export_val {
                        pd.set("V", Object::Name(export_val.as_bytes().to_vec()));
                    }
                }
            }
        } else {
            let mut parent = Dictionary::new();
            parent.set("FT", Object::Name(b"Btn".to_vec()));
            parent.set("Ff", Object::Integer(compute_ff_flags(&record)));
            parent.set("T", pdf_text_object(&clean_name));
            if init_val == export_val {
                parent.set("V", Object::Name(export_val.as_bytes().to_vec()));
            }
            parent.set("Kids", Object::Array(vec![Object::Reference(widget_id)]));
            let parent_id = tx.add_object(parent);

            if let Ok(obj) = tx.get_object_mut(widget_id) {
                if let Ok(wd) = obj.as_dict_mut() {
                    wd.set("Parent", Object::Reference(parent_id));
                }
            }
            append_field_ref_to_acroform_in_tx(tx, acro_id, parent_id)?;
        }

        append_annot_ref_to_page_in_tx(tx, page_id, widget_id)?;
        return Ok(record);
    }

    // Tekil alanlar (Text, Checkbox, Dropdown, ListBox) birleşik Field + Widget sözlüğü kullanır
    widget.set("FT", Object::Name(ft_bytes(req.kind).to_vec()));
    widget.set("Ff", Object::Integer(compute_ff_flags(&record)));
    widget.set("T", pdf_text_object(&clean_name));
    widget.set(
        "Q",
        Object::Integer(match record.align {
            FormTextAlign::Left => 0,
            FormTextAlign::Center => 1,
            FormTextAlign::Right => 2,
        }),
    );

    if req.kind == FormFieldKind::Checkbox {
        let state = if init_val.is_empty() {
            b"Off".to_vec()
        } else {
            export_val.as_bytes().to_vec()
        };
        widget.set("V", Object::Name(state.clone()));
        widget.set("AS", Object::Name(state));
    } else {
        widget.set("V", pdf_text_object(&record.value));
        if !record.default_value.is_empty() {
            widget.set("DV", pdf_text_object(&record.default_value));
        }
    }

    if matches!(req.kind, FormFieldKind::Dropdown | FormFieldKind::ListBox) {
        widget.set(
            "Opt",
            Object::Array(record.options.iter().map(|o| pdf_text_object(o)).collect()),
        );
    }

    widget.set(
        "DA",
        Object::String(
            format!("/Helv {:.1} Tf 0.06 0.09 0.14 rg", record.font_size)
                .into_bytes(),
            StringFormat::Literal,
        ),
    );
    write_meta_and_aa_to_dict(&mut widget, &record);

    let widget_id = tx.add_object(widget);
    record.widget_id = widget_id;

    append_annot_ref_to_page_in_tx(tx, page_id, widget_id)?;
    append_field_ref_to_acroform_in_tx(tx, acro_id, widget_id)?;

    Ok(record)
}

fn append_annot_ref_to_page_in_tx(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    widget_id: ObjectId,
) -> Result<(), FormError> {
    let existing = tx.doc().get_dictionary(page_id)?.get(b"Annots").ok().cloned();
    match existing {
        Some(Object::Reference(arr_id)) => {
            let mut arr = tx
                .doc()
                .get_object(arr_id)?
                .as_array()
                .cloned()
                .unwrap_or_default();
            arr.push(Object::Reference(widget_id));
            tx.set_object(arr_id, Object::Array(arr));
        }
        Some(Object::Array(mut arr)) => {
            arr.push(Object::Reference(widget_id));
            if let Ok(obj) = tx.get_object_mut(page_id) {
                if let Ok(pd) = obj.as_dict_mut() {
                    pd.set("Annots", Object::Array(arr));
                }
            }
        }
        _ => {
            if let Ok(obj) = tx.get_object_mut(page_id) {
                if let Ok(pd) = obj.as_dict_mut() {
                    pd.set("Annots", Object::Array(vec![Object::Reference(widget_id)]));
                }
            }
        }
    }
    Ok(())
}

fn append_field_ref_to_acroform_in_tx(
    tx: &mut DocumentTransaction<'_>,
    acro_id: ObjectId,
    field_id: ObjectId,
) -> Result<(), FormError> {
    if let Ok(obj) = tx.get_object_mut(acro_id) {
        if let Ok(acro) = obj.as_dict_mut() {
            let mut fields = acro
                .get(b"Fields")
                .and_then(|o| o.as_array().cloned())
                .unwrap_or_default();
            if !fields.iter().any(|o| o.as_reference().ok() == Some(field_id)) {
                fields.push(Object::Reference(field_id));
            }
            acro.set("Fields", Object::Array(fields));
        }
    }
    Ok(())
}

/// Mevcut form pencere öğesinin özelliklerini, konumunu, hesaplamalarını veya kurallarını günceller
/// ve tüm form değerlerini yeniden hesaplayıp doğrular.
pub fn update_form_field(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
    req: &UpdateFormFieldRequest,
) -> Result<FormRecalcReport, FormError> {
    session.apply_mutation_with("Form Alanını Güncelle", |tx| {
        let all = list_form_fields(tx.doc());
        let mut field = all
            .into_iter()
            .find(|f| f.widget_id == req.widget_id)
            .ok_or_else(|| {
                FormError::InvalidInput(format!(
                    "Form alanı bulunamadı: {} {}",
                    req.widget_id.0, req.widget_id.1
                ))
            })?;

        if let Some(n) = &req.name {
            let clean = normalize_nfc(n.trim());
            if !clean.is_empty() {
                field.name = clean;
            }
        }
        if let Some(tu) = &req.tooltip {
            field.tooltip = normalize_nfc(tu.trim());
        }
        if let Some(r) = req.rect {
            field.rect = normalize_rect_f32(r);
        }
        if let Some(v) = &req.value {
            field.value = normalize_nfc(v);
        }
        if let Some(dv) = &req.default_value {
            field.default_value = normalize_nfc(dv);
        }
        if let Some(ev) = &req.export_value {
            field.export_value = sanitize_pdf_state_name(ev);
        }
        if let Some(opts) = &req.options {
            field.options = opts.iter().map(|s| normalize_nfc(s)).collect();
        }
        if let Some(reqd) = req.required {
            field.required = reqd;
        }
        if let Some(ro) = req.read_only {
            field.read_only = ro;
        }
        if let Some(ml) = req.multiline {
            field.multiline = ml;
        }
        if let Some(hid) = req.hidden {
            field.hidden = hid;
        }
        if let Some(al) = req.align {
            field.align = al;
        }
        if let Some(ff) = &req.font_family {
            if !ff.trim().is_empty() {
                field.font_family = ff.trim().to_string();
            }
        }
        if let Some(fs) = req.font_size {
            field.font_size = fs.clamp(6.0, 28.0);
        }
        if let Some(calc) = &req.calculation {
            field.calculation = calc.clone();
        }
        if let Some(val) = &req.validation {
            field.validation = val.clone();
        }
        if let Some(vis) = &req.visibility_rule {
            field.visibility_rule = vis.clone();
        }

        write_field_record_to_tx(tx, font_registry, &field)?;
        recalculate_and_validate_in_tx(tx, font_registry)
    })
}

pub(crate) fn write_field_record_to_tx(
    tx: &mut DocumentTransaction<'_>,
    font_registry: &FontRegistry,
    field: &FormFieldRecord,
) -> Result<(), FormError> {
    let ap_dict = build_field_appearance_in_tx(tx, font_registry, field)?;
    let wid = field.widget_id;
    let parent_id = tx
        .doc()
        .get_dictionary(wid)?
        .get(b"Parent")
        .and_then(|o| o.as_reference())
        .ok();

    let mut wd = tx.get_dictionary_mut_cloned(wid)?;
    wd.set(
        "Rect",
        Object::Array(
            field
                .rect
                .iter()
                .map(|&v| Object::Real(v as f64))
                .collect(),
        ),
    );
    wd.set("AP", Object::Dictionary(ap_dict));
    if field.hidden {
        wd.set("F", Object::Integer(6)); // Print (4) + Hidden (2)
    } else {
        wd.set("F", Object::Integer(4)); // Print (4)
    }
    if field.tooltip.is_empty() {
        wd.remove(b"TU");
    } else {
        wd.set("TU", pdf_text_object(&field.tooltip));
    }

    if let Some(pid) = parent_id {
        // Radyo grubu ebeveynini de güncelle
        let state = if !field.value.is_empty() && field.value == field.export_value {
            field.export_value.as_bytes().to_vec()
        } else {
            b"Off".to_vec()
        };
        wd.set("AS", Object::Name(state));
        write_meta_and_aa_to_dict(&mut wd, field);
        tx.set_object(wid, Object::Dictionary(wd));

        if let Ok(mut pd) = tx.get_dictionary_mut_cloned(pid) {
            pd.set("T", pdf_text_object(&field.name));
            pd.set("Ff", Object::Integer(compute_ff_flags(field)));
            if !field.value.is_empty() && field.value == field.export_value {
                pd.set("V", Object::Name(field.export_value.as_bytes().to_vec()));
            }
            write_meta_and_aa_to_dict(&mut pd, field);
            tx.set_object(pid, Object::Dictionary(pd));
        }
        return Ok(());
    }

    wd.set("T", pdf_text_object(&field.name));
    wd.set("Ff", Object::Integer(compute_ff_flags(field)));
    wd.set(
        "Q",
        Object::Integer(match field.align {
            FormTextAlign::Left => 0,
            FormTextAlign::Center => 1,
            FormTextAlign::Right => 2,
        }),
    );

    if field.kind == FormFieldKind::Checkbox {
        let on_s = sanitize_pdf_state_name(&field.export_value);
        let checked = !field.value.trim().is_empty()
            && !field.value.trim().eq_ignore_ascii_case("Off")
            && !field.value.trim().eq_ignore_ascii_case("false")
            && field.value.trim() != "0";
        let state = if checked {
            on_s.as_bytes().to_vec()
        } else {
            b"Off".to_vec()
        };
        wd.set("V", Object::Name(state.clone()));
        wd.set("AS", Object::Name(state));
    } else {
        wd.set("V", pdf_text_object(&field.value));
        if field.default_value.is_empty() {
            wd.remove(b"DV");
        } else {
            wd.set("DV", pdf_text_object(&field.default_value));
        }
    }

    if matches!(field.kind, FormFieldKind::Dropdown | FormFieldKind::ListBox) {
        wd.set(
            "Opt",
            Object::Array(field.options.iter().map(|o| pdf_text_object(o)).collect()),
        );
    }

    write_meta_and_aa_to_dict(&mut wd, field);
    tx.set_object(wid, Object::Dictionary(wd));
    Ok(())
}

trait TxDictExt {
    fn get_dictionary_mut_cloned(&self, id: ObjectId) -> Result<Dictionary, FormError>;
}

impl TxDictExt for DocumentTransaction<'_> {
    fn get_dictionary_mut_cloned(&self, id: ObjectId) -> Result<Dictionary, FormError> {
        Ok(self.doc().get_dictionary(id)?.clone())
    }
}

/// Form alanının değerini ayarlar, radyo gruplarını ve `/AP` görünümlerini günceller,
/// zincirleme JS hesaplamalarını, koşullu görünürlüğü ve doğrulamaları yürütür.
pub fn set_form_field_value(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
    field_name: &str,
    value: &str,
) -> Result<FormRecalcReport, FormError> {
    let target = normalize_nfc(field_name.trim());
    let clean_val = normalize_nfc(value);
    session.apply_mutation_with(format!("Form Alanı Doldur ({target})"), |tx| {
        apply_field_value_in_tx(tx, font_registry, &target, &clean_val)?;
        recalculate_and_validate_in_tx(tx, font_registry)
    })
}

pub(crate) fn apply_field_value_in_tx(
    tx: &mut DocumentTransaction<'_>,
    font_registry: &FontRegistry,
    field_name: &str,
    value: &str,
) -> Result<bool, FormError> {
    let all = list_form_fields(tx.doc());
    let mut matched = false;

    for mut field in all {
        if !equals_ignore_case_tr(&field.name, field_name) {
            continue;
        }
        matched = true;
        match field.kind {
            FormFieldKind::Radio => {
                let on_val = sanitize_pdf_state_name(&field.export_value);
                let is_selected = equals_ignore_case_tr(value.trim(), &on_val);
                field.value = if is_selected {
                    on_val.clone()
                } else {
                    String::new()
                };
                write_field_record_to_tx(tx, font_registry, &field)?;

                // Ebeveyn grubu /V değerini doğrudan ayarla
                if let Ok(pid) = tx
                    .doc()
                    .get_dictionary(field.widget_id)?
                    .get(b"Parent")
                    .and_then(|o| o.as_reference())
                {
                    if let Ok(mut pd) = tx.get_dictionary_mut_cloned(pid) {
                        let trimmed = value.trim();
                        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("Off") {
                            pd.set("V", Object::Name(b"Off".to_vec()));
                        } else {
                            let state_name = if is_selected {
                                on_val.clone()
                            } else {
                                sanitize_pdf_state_name(trimmed)
                            };
                            pd.set("V", Object::Name(state_name.as_bytes().to_vec()));
                        }
                        tx.set_object(pid, Object::Dictionary(pd));
                    }
                }
            }
            FormFieldKind::Checkbox => {
                let on_val = sanitize_pdf_state_name(&field.export_value);
                let t = value.trim();
                let checked = !t.is_empty()
                    && !t.eq_ignore_ascii_case("Off")
                    && !t.eq_ignore_ascii_case("false")
                    && t != "0";
                field.value = if checked { on_val } else { String::new() };
                write_field_record_to_tx(tx, font_registry, &field)?;
            }
            _ => {
                field.value = value.to_string();
                write_field_record_to_tx(tx, font_registry, &field)?;
            }
        }
    }

    Ok(matched)
}

/// Tüm form değerlerini temizler ve görünümleri günceller.
pub fn clear_form_values(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
) -> Result<FormRecalcReport, FormError> {
    session.apply_mutation_with("Form Değerlerini Temizle", |tx| {
        let names: Vec<String> = {
            let mut seen = HashSet::new();
            let mut out = Vec::new();
            for f in list_form_fields(tx.doc()) {
                if seen.insert(f.name.clone()) {
                    out.push(f.name);
                }
            }
            out
        };
        for name in names {
            apply_field_value_in_tx(tx, font_registry, &name, "")?;
        }
        recalculate_and_validate_in_tx(tx, font_registry)
    })
}

/// Formdaki pencere öğesini siler (Sayfa /Annots ve /AcroForm /Fields güncellenir).
pub fn delete_form_field(
    session: &mut PdfSession,
    widget_id: (u32, u16),
) -> Result<Vec<FormFieldRecord>, FormError> {
    session.apply_mutation_with("Form Alanını Sil", |tx| {
        let parent_id = tx
            .doc()
            .get_dictionary(widget_id)
            .ok()
            .and_then(|d| d.get(b"Parent").and_then(|o| o.as_reference()).ok());

        for page_id in tx.doc().get_pages().values().copied().collect::<Vec<_>>() {
            let annots_entry = tx.doc().get_dictionary(page_id)?.get(b"Annots").ok().cloned();
            match annots_entry {
                Some(Object::Reference(arr_id)) => {
                    if let Ok(mut arr) = tx.doc().get_object(arr_id).and_then(|o| o.as_array().cloned()) {
                        let before = arr.len();
                        arr.retain(|o| o.as_reference().ok() != Some(widget_id));
                        if arr.len() != before {
                            tx.set_object(arr_id, Object::Array(arr));
                        }
                    }
                }
                Some(Object::Array(mut arr)) => {
                    let before = arr.len();
                    arr.retain(|o| o.as_reference().ok() != Some(widget_id));
                    if arr.len() != before {
                        if let Ok(obj) = tx.get_object_mut(page_id) {
                            if let Ok(pd) = obj.as_dict_mut() {
                                if arr.is_empty() {
                                    pd.remove(b"Annots");
                                } else {
                                    pd.set("Annots", Object::Array(arr));
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        if let Some(pid) = parent_id {
            if let Ok(mut pd) = tx.get_dictionary_mut_cloned(pid) {
                let mut kids = pd
                    .get(b"Kids")
                    .and_then(|o| o.as_array().cloned())
                    .unwrap_or_default();
                kids.retain(|o| o.as_reference().ok() != Some(widget_id));
                if kids.is_empty() {
                    tx.remove_object(pid);
                    remove_from_acroform_fields_in_tx(tx, pid);
                } else {
                    pd.set("Kids", Object::Array(kids));
                    tx.set_object(pid, Object::Dictionary(pd));
                }
            }
        } else {
            remove_from_acroform_fields_in_tx(tx, widget_id);
        }

        tx.remove_object(widget_id);
        Ok(list_form_fields(tx.doc()))
    })
}

fn remove_from_acroform_fields_in_tx(tx: &mut DocumentTransaction<'_>, target_id: ObjectId) {
    let Ok(root_id) = tx.doc().trailer.get(b"Root").and_then(|o| o.as_reference()) else {
        return;
    };
    let Ok(acro_id) = tx
        .doc()
        .get_dictionary(root_id)
        .and_then(|c| c.get(b"AcroForm"))
        .and_then(|o| o.as_reference())
    else {
        return;
    };
    if let Ok(mut acro) = tx.get_dictionary_mut_cloned(acro_id) {
        let mut dirty = false;
        if let Ok(mut arr) = acro.get(b"Fields").and_then(|o| o.as_array().cloned()) {
            arr.retain(|o| o.as_reference().ok() != Some(target_id));
            acro.set("Fields", Object::Array(arr));
            dirty = true;
        }
        if let Ok(mut co) = acro.get(b"CO").and_then(|o| o.as_array().cloned()) {
            co.retain(|o| o.as_reference().ok() != Some(target_id));
            if co.is_empty() {
                acro.remove(b"CO");
            } else {
                acro.set("CO", Object::Array(co));
            }
            dirty = true;
        }
        if dirty {
            tx.set_object(acro_id, Object::Dictionary(acro));
        }
    }
}

/// Hesaplama sırasını (`/CO`), zincirli JS formüllerini, koşullu görünürlüğü ve doğrulamayı çalıştırır.
pub fn recalculate_and_validate_form(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
) -> Result<FormRecalcReport, FormError> {
    session.apply_mutation_with("Formu Yeniden Hesapla", |tx| {
        recalculate_and_validate_in_tx(tx, font_registry)
    })
}

pub(crate) fn recalculate_and_validate_in_tx(
    tx: &mut DocumentTransaction<'_>,
    font_registry: &FontRegistry,
) -> Result<FormRecalcReport, FormError> {
    let mut fields = list_form_fields(tx.doc());
    let mut value_map: HashMap<String, String> = HashMap::new();
    let mut hidden_map: HashMap<String, bool> = HashMap::new();
    for f in &fields {
        // Radyo buton grubunda gerçek seçili değeri koru
        if f.kind == FormFieldKind::Radio {
            let entry = value_map.entry(f.name.clone()).or_default();
            if entry.is_empty() && !f.value.is_empty() {
                *entry = f.value.clone();
            }
        } else {
            value_map.insert(f.name.clone(), f.value.clone());
        }
        hidden_map.insert(f.name.clone(), f.hidden);
    }

    let mut updated_calculated = Vec::new();
    let mut js_warnings = Vec::new();
    let mut co_ids: Vec<ObjectId> = Vec::new();

    // Zincirli formüller için en fazla 3 geçiş (ör. AraToplam -> KDV -> GenelToplam)
    for pass in 0..3 {
        let mut any_changed = false;
        for field in &mut fields {
            if matches!(field.calculation, CalculationSpec::None) {
                continue;
            }
            if pass == 0 {
                co_ids.push(field.widget_id);
            }
            match evaluate_calculation_field(field, &value_map, &mut hidden_map) {
                Ok(Some(new_val)) => {
                    if field.value != new_val {
                        field.value = new_val.clone();
                        value_map.insert(field.name.clone(), new_val);
                        if !updated_calculated.contains(&field.name) {
                            updated_calculated.push(field.name.clone());
                        }
                        any_changed = true;
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    let msg = format!("{}: {}", field.name, e);
                    if !js_warnings.contains(&msg) {
                        js_warnings.push(msg);
                    }
                }
            }
        }
        if !any_changed {
            break;
        }
    }

    // Güncellenen hesaplama değerlerini belgeye yaz + görünürlük kurallarını uygula
    let mut visibility_changed = Vec::new();
    for f in &mut fields {
        let mut needs_write = updated_calculated.contains(&f.name);

        let target_hidden = if let Some(rule) = &f.visibility_rule {
            evaluate_visibility_rule(rule, &value_map)
        } else {
            hidden_map.get(&f.name).copied().unwrap_or(f.hidden)
        };

        if f.hidden != target_hidden {
            f.hidden = target_hidden;
            visibility_changed.push(f.name.clone());
            needs_write = true;
        }

        if needs_write {
            write_field_record_to_tx(tx, font_registry, f)?;
        }
    }

    // /AcroForm /CO dizisini güncelle
    if !co_ids.is_empty() {
        let acro_id = ensure_acroform_id_in_tx(tx)?;
        if let Ok(mut acro) = tx.get_dictionary_mut_cloned(acro_id) {
            acro.set(
                "CO",
                Object::Array(co_ids.into_iter().map(Object::Reference).collect()),
            );
            tx.set_object(acro_id, Object::Dictionary(acro));
        }
    }

    let updated_fields = list_form_fields(tx.doc());
    let mut validations: Vec<FieldValidationResult> = Vec::new();
    let mut seen_names = HashSet::new();
    for f in &updated_fields {
        if f.hidden {
            continue;
        }
        if !seen_names.insert(f.name.clone()) {
            continue;
        }
        validations.push(evaluate_validation_field(f, &value_map));
    }

    Ok(FormRecalcReport {
        fields: updated_fields,
        validations,
        updated_calculated_fields: updated_calculated,
        visibility_changed_fields: visibility_changed,
        js_warnings_tr: js_warnings,
    })
}
