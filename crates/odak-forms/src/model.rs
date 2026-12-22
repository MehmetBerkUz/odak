use serde::{Deserialize, Serialize};

/// Etkileşimli PDF form alanı türü (kapsam gereği kesinlikle imza alanı içermez).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FormFieldKind {
    #[default]
    Text,
    Checkbox,
    Radio,
    Dropdown,
    ListBox,
}

/// Form metni yatay hizalama seçeneği.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FormTextAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Hazır hesaplama işlemi türü (`AFSimple_Calculate` eşdeğeri).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CalcOp {
    #[default]
    Sum,
    Product,
    Average,
    Min,
    Max,
}

/// Alan için tanımlı hesaplama kuralı.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CalculationSpec {
    #[default]
    None,
    Preset {
        op: CalcOp,
        source_fields: Vec<String>,
        decimal_places: u8,
        turkish_format: bool,
    },
    CustomJs {
        script: String,
    },
}

/// Veri biçimi ve doğrulama türü.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FieldFormatKind {
    #[default]
    None,
    NumberTr,
    NumberEn,
    CurrencyTry,
    Percent,
    DateTr,
    DateIso,
    Email,
    TurkishTcKimlik,
    Regex,
}

/// Form alanı doğrulama ve biçimlendirme kuralı.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ValidationSpec {
    pub format: FieldFormatKind,
    pub min_number: Option<f64>,
    pub max_number: Option<f64>,
    pub pattern: Option<String>,
    pub custom_js: Option<String>,
    pub custom_error_tr: Option<String>,
}

/// Koşullu görünürlük karşılaştırma işleci.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VisibilityOp {
    #[default]
    Equals,
    NotEquals,
    Contains,
    NotEmpty,
    IsEmpty,
    GreaterThan,
    LessThan,
    Checked,
    Unchecked,
}

/// Koşul sağlandığında alanın görünürlük eylemi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VisibilityAction {
    #[default]
    ShowWhenMatched,
    HideWhenMatched,
}

/// Başka bir alanın değerine bağlı koşullu görünürlük kuralı.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisibilityRule {
    pub trigger_field: String,
    pub op: VisibilityOp,
    pub target_value: String,
    pub action: VisibilityAction,
}

/// PDF belgesindeki tek bir etkileşimli form pencere öğesinin (Widget) tam kaydı.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormFieldRecord {
    pub widget_id: (u32, u16),
    pub page_number: u32,
    pub kind: FormFieldKind,
    pub name: String,
    pub tooltip: String,
    pub value: String,
    pub default_value: String,
    pub export_value: String,
    pub rect: [f32; 4],
    pub options: Vec<String>,
    pub required: bool,
    pub read_only: bool,
    pub multiline: bool,
    pub hidden: bool,
    pub align: FormTextAlign,
    pub font_family: String,
    pub font_size: f32,
    pub text_rgb: [f32; 3],
    pub border_rgb: Option<[f32; 3]>,
    pub fill_rgb: Option<[f32; 3]>,
    pub calculation: CalculationSpec,
    pub validation: ValidationSpec,
    pub visibility_rule: Option<VisibilityRule>,
}

/// Yeni etkileşimli form alanı oluşturma isteği.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateFormFieldRequest {
    pub page_number: u32,
    pub kind: FormFieldKind,
    pub name: String,
    pub tooltip: String,
    pub rect: [f32; 4],
    pub default_value: String,
    pub export_value: String,
    pub options: Vec<String>,
    pub required: bool,
    pub read_only: bool,
    pub multiline: bool,
    pub align: FormTextAlign,
    pub font_family: String,
    pub font_size: f32,
}

/// Mevcut form alanının özelliklerini, hesaplamalarını ve kurallarını güncelleme isteği.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateFormFieldRequest {
    pub widget_id: (u32, u16),
    pub name: Option<String>,
    pub tooltip: Option<String>,
    pub rect: Option<[f32; 4]>,
    pub value: Option<String>,
    pub default_value: Option<String>,
    pub export_value: Option<String>,
    pub options: Option<Vec<String>>,
    pub required: Option<bool>,
    pub read_only: Option<bool>,
    pub multiline: Option<bool>,
    pub hidden: Option<bool>,
    pub align: Option<FormTextAlign>,
    pub font_family: Option<String>,
    pub font_size: Option<f32>,
    pub calculation: Option<CalculationSpec>,
    pub validation: Option<ValidationSpec>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub visibility_rule: Option<Option<VisibilityRule>>,
}

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

/// Tek bir form alanının doğrulama sonucu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldValidationResult {
    pub field_name: String,
    pub valid: bool,
    pub message_tr: Option<String>,
}

/// Değer güncellemesi / yeniden hesaplama sonrası toplu form durumu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormRecalcReport {
    pub fields: Vec<FormFieldRecord>,
    pub validations: Vec<FieldValidationResult>,
    pub updated_calculated_fields: Vec<String>,
    pub visibility_changed_fields: Vec<String>,
    pub js_warnings_tr: Vec<String>,
}

/// JS editöründe canlı betik önizleme sonucu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsPreviewResult {
    pub success: bool,
    pub value_str: String,
    pub accepted: bool,
    pub display_hidden: Option<bool>,
    pub steps_executed: usize,
    pub error_tr: Option<String>,
}

/// Statik PDF sayfasında geometrik olarak algılanan form alanı adayı.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetectedFieldCandidate {
    pub page_number: u32,
    pub kind: FormFieldKind,
    pub suggested_name: String,
    pub suggested_label: String,
    pub rect: [f32; 4],
    pub suggested_format: FieldFormatKind,
    pub confidence: f32,
}

/// Form verisi içe/dışa aktarım biçimi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FormDataFormat {
    #[default]
    Xfdf,
    Fdf,
    Xml,
    Csv,
}

/// Form verisi içe aktarım sonucu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormImportReport {
    pub format: FormDataFormat,
    pub fields_imported: u32,
    pub fields_unmatched: u32,
    pub unmatched_names: Vec<String>,
    pub warnings_tr: Vec<String>,
}

/// Birden fazla doldurulmuş formu birleştirme çıktı biçimi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FormAggregateFormat {
    #[default]
    Xlsx,
    Csv,
}

/// Çoklu form tablo birleştirme seçenekleri.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormAggregateOptions {
    pub format: FormAggregateFormat,
    pub parse_turkish_numbers: bool,
    pub csv_delimiter: char,
    pub include_source_filename: bool,
}

impl Default for FormAggregateOptions {
    fn default() -> Self {
        Self {
            format: FormAggregateFormat::Xlsx,
            parse_turkish_numbers: true,
            csv_delimiter: ';',
            include_source_filename: true,
        }
    }
}

/// Çoklu form tablo birleştirme raporu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormAggregationReport {
    pub files_processed: u32,
    pub files_skipped: u32,
    pub columns_count: u32,
    pub rows_exported: u32,
    pub bytes_written: u64,
    pub output_path: String,
    pub warnings_tr: Vec<String>,
}

pub fn normalize_rect_f32(r: [f32; 4]) -> [f32; 4] {
    [
        r[0].min(r[2]),
        r[1].min(r[3]),
        r[0].max(r[2]),
        r[1].max(r[3]),
    ]
}

/// Resmi 11 haneli T.C. Kimlik Numarası algoritma doğrulaması.
pub fn validate_turkish_tc_kimlik(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.len() != 11 || !trimmed.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let digits: Vec<isize> = trimmed
        .chars()
        .map(|c| (c as u8 - b'0') as isize)
        .collect();
    if digits[0] == 0 {
        return false;
    }
    let odd_sum = digits[0] + digits[2] + digits[4] + digits[6] + digits[8];
    let even_sum = digits[1] + digits[3] + digits[5] + digits[7];
    let d10 = (odd_sum * 7 - even_sum).rem_euclid(10);
    if d10 != digits[9] {
        return false;
    }
    let sum_10: isize = digits[0..10].iter().sum();
    let d11 = sum_10.rem_euclid(10);
    d11 == digits[10]
}
