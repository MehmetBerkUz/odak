pub mod acroform;
pub mod appearance;
pub mod data_io;
pub mod detect;
pub mod error;
pub mod js_engine;
pub mod model;

pub use acroform::{
    clear_form_values, create_form_field, delete_form_field, list_form_fields,
    recalculate_and_validate_form, set_form_field_value, update_form_field,
};
pub use data_io::{
    aggregate_forms_to_spreadsheet, collect_unique_field_values, export_form_data,
    import_form_data,
};
pub use detect::{
    apply_detected_form_fields, detect_and_create_form_fields, detect_form_fields_on_page,
    slugify_turkish_field_name,
};
pub use error::FormError;
pub use js_engine::{
    evaluate_calculation_field, evaluate_validation_field, evaluate_visibility_rule,
    format_calc_preset_to_js, parse_flexible_number, preview_js_script,
};
pub use model::{
    normalize_rect_f32, validate_turkish_tc_kimlik, CalcOp, CalculationSpec,
    CreateFormFieldRequest, DetectedFieldCandidate, FieldFormatKind, FieldValidationResult,
    FormAggregateFormat, FormAggregateOptions, FormAggregationReport, FormDataFormat,
    FormFieldKind, FormFieldRecord, FormImportReport, FormRecalcReport, FormTextAlign,
    JsPreviewResult, UpdateFormFieldRequest, ValidationSpec, VisibilityAction, VisibilityOp,
    VisibilityRule,
};
