use odak_tr_locale::{cmp_tr, fold_for_search_tr, normalize_nfc};
use serde::{Deserialize, Serialize};

/// Desteklenen PDF açıklama ve işaretleme türleri.
/// Not: Kapsam gereği elektronik veya kriptografik imza türleri kesinlikle içerilmez.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AnnotationKind {
    Highlight,
    Underline,
    StrikeOut,
    Caret,
    ReplaceText,
    StickyNote,
    Callout,
    FreeText,
    Ink,
    Line,
    Square,
    Circle,
    Polygon,
    PolyLine,
    MeasureDistance,
    MeasurePerimeter,
    MeasureArea,
    Stamp,
    FileAttachment,
}

impl AnnotationKind {
    pub fn label_tr(&self) -> &'static str {
        match self {
            Self::Highlight => "Vurgulama",
            Self::Underline => "Altı Çizili",
            Self::StrikeOut => "Üstü Çizili",
            Self::Caret => "Metin Ekleme İşareti",
            Self::ReplaceText => "Metin Değiştirme İşareti",
            Self::StickyNote => "Yapışkan Not",
            Self::Callout => "Çağrı Kutusu",
            Self::FreeText => "Serbest Metin",
            Self::Ink => "Serbest Çizim",
            Self::Line => "Çizgi",
            Self::Square => "Dikdörtgen",
            Self::Circle => "Elips",
            Self::Polygon => "Çokgen",
            Self::PolyLine => "Çoklu Çizgi",
            Self::MeasureDistance => "Mesafe Ölçümü",
            Self::MeasurePerimeter => "Çevre Ölçümü",
            Self::MeasureArea => "Alan Ölçümü",
            Self::Stamp => "Damga",
            Self::FileAttachment => "Dosya Eki",
        }
    }
}

/// İnceleme durum değeri (ISO 32000 `/State` — `Review` modeli).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ReviewState {
    #[default]
    None,
    Accepted,
    Rejected,
    Cancelled,
    Completed,
}

impl ReviewState {
    pub fn to_pdf_state(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Accepted => Some("Accepted"),
            Self::Rejected => Some("Rejected"),
            Self::Cancelled => Some("Cancelled"),
            Self::Completed => Some("Completed"),
        }
    }

    pub fn from_pdf_state(val: &str) -> Self {
        match val.trim() {
            "Accepted" => Self::Accepted,
            "Rejected" => Self::Rejected,
            "Cancelled" => Self::Cancelled,
            "Completed" => Self::Completed,
            _ => Self::None,
        }
    }

    pub fn label_tr(self) -> &'static str {
        match self {
            Self::None => "Durum Yok",
            Self::Accepted => "Kabul Edildi",
            Self::Rejected => "Reddedildi",
            Self::Cancelled => "İptal Edildi",
            Self::Completed => "Tamamlandı",
        }
    }
}

/// Yapışkan not simge türü (ISO 32000 `/Text` `/Name`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum StickyNoteIcon {
    #[default]
    Comment,
    Note,
    Key,
    Help,
    Insert,
    NewParagraph,
    Paragraph,
}

impl StickyNoteIcon {
    pub fn to_pdf_name(self) -> &'static str {
        match self {
            Self::Comment => "Comment",
            Self::Note => "Note",
            Self::Key => "Key",
            Self::Help => "Help",
            Self::Insert => "Insert",
            Self::NewParagraph => "NewParagraph",
            Self::Paragraph => "Paragraph",
        }
    }

    pub fn from_pdf_name(name: &str) -> Self {
        match name.trim() {
            "Note" => Self::Note,
            "Key" => Self::Key,
            "Help" => Self::Help,
            "Insert" => Self::Insert,
            "NewParagraph" => Self::NewParagraph,
            "Paragraph" => Self::Paragraph,
            _ => Self::Comment,
        }
    }
}

/// Çizgi/çağrı ucu stili (ISO 32000 `/LE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LineEndingStyle {
    #[default]
    None,
    OpenArrow,
    ClosedArrow,
    Butt,
    Circle,
    Square,
}

impl LineEndingStyle {
    pub fn to_pdf_name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::OpenArrow => "OpenArrow",
            Self::ClosedArrow => "ClosedArrow",
            Self::Butt => "Butt",
            Self::Circle => "Circle",
            Self::Square => "Square",
        }
    }

    pub fn from_pdf_name(name: &str) -> Self {
        match name.trim() {
            "OpenArrow" => Self::OpenArrow,
            "ClosedArrow" => Self::ClosedArrow,
            "Butt" => Self::Butt,
            "Circle" => Self::Circle,
            "Square" => Self::Square,
            _ => Self::None,
        }
    }
}

/// Kalibreli ölçüm birimleri.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum MeasureUnit {
    #[default]
    Mm,
    Cm,
    M,
    Km,
    In,
    Ft,
    Pt,
}

impl MeasureUnit {
    pub fn label(self) -> &'static str {
        match self {
            Self::Mm => "mm",
            Self::Cm => "cm",
            Self::M => "m",
            Self::Km => "km",
            Self::In => "inç",
            Self::Ft => "ft",
            Self::Pt => "pt",
        }
    }

    pub fn xfdf_label(self) -> &'static str {
        match self {
            Self::Mm => "mm",
            Self::Cm => "cm",
            Self::M => "m",
            Self::Km => "km",
            Self::In => "in",
            Self::Ft => "ft",
            Self::Pt => "pt",
        }
    }

    pub fn from_str_code(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "cm" => Self::Cm,
            "m" => Self::M,
            "km" => Self::Km,
            "in" | "inç" | "inch" => Self::In,
            "ft" | "feet" => Self::Ft,
            "pt" => Self::Pt,
            _ => Self::Mm,
        }
    }

    pub fn area_label(self) -> &'static str {
        match self {
            Self::Mm => "mm²",
            Self::Cm => "cm²",
            Self::M => "m²",
            Self::Km => "km²",
            Self::In => "inç²",
            Self::Ft => "ft²",
            Self::Pt => "pt²",
        }
    }

    /// 1:1 gerçek boyut oranında 1 PDF noktasına (`1/72 inç`) karşılık gelen birim değeri.
    pub fn default_units_per_pt(self) -> f64 {
        match self {
            Self::Pt => 1.0,
            Self::In => 1.0 / 72.0,
            Self::Ft => 1.0 / (72.0 * 12.0),
            Self::Mm => 25.4 / 72.0,
            Self::Cm => 2.54 / 72.0,
            Self::M => 0.0254 / 72.0,
            Self::Km => 0.0000254 / 72.0,
        }
    }
}

/// Sayfa teknik çizim ölçek kalibrasyonu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageScaleCalibration {
    pub scale_label: String,
    pub unit: MeasureUnit,
    pub units_per_pt: f64,
    pub precision: u8,
}

impl Default for PageScaleCalibration {
    fn default() -> Self {
        Self {
            scale_label: "1:1 (Gerçek Boyut)".to_string(),
            unit: MeasureUnit::Mm,
            units_per_pt: MeasureUnit::Mm.default_units_per_pt(),
            precision: 2,
        }
    }
}

/// Türkçe yerelleştirilmiş dinamik damga hazır şablonları.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DynamicStampPreset {
    Approved,
    Draft,
    Reviewed,
    Void,
    Urgent,
    ForInfo,
    Copy,
    CustomText,
}

impl DynamicStampPreset {
    pub fn default_title_tr(self) -> &'static str {
        match self {
            Self::Approved => "ONAYLANDI",
            Self::Draft => "TASLAK",
            Self::Reviewed => "İNCELENDİ",
            Self::Void => "GEÇERSİZ",
            Self::Urgent => "ACİL",
            Self::ForInfo => "BİLGİ İÇİN",
            Self::Copy => "KOPYA",
            Self::CustomText => "ÖZEL DAMGA",
        }
    }

    pub fn default_rgb(self) -> [f32; 3] {
        match self {
            Self::Approved => [0.07, 0.49, 0.24],
            Self::Draft => [0.12, 0.36, 0.72],
            Self::Reviewed => [0.05, 0.44, 0.54],
            Self::Void => [0.76, 0.14, 0.18],
            Self::Urgent => [0.84, 0.12, 0.14],
            Self::ForInfo => [0.72, 0.43, 0.06],
            Self::Copy => [0.35, 0.42, 0.52],
            Self::CustomText => [0.29, 0.24, 0.66],
        }
    }

    pub fn pdf_stamp_name(self) -> &'static str {
        match self {
            Self::Approved => "Approved",
            Self::Draft => "Draft",
            Self::Reviewed => "Reviewed",
            Self::Void => "Void",
            Self::Urgent => "Urgent",
            Self::ForInfo => "ForInformation",
            Self::Copy => "Copy",
            Self::CustomText => "OdakCustom",
        }
    }
}

/// PDF sayfası üzerindeki tam açıklama kaydı.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnnotationRecord {
    pub annot_id: (u32, u16),
    pub nm: String,
    pub page_number: u32,
    pub kind: AnnotationKind,
    pub rect: [f32; 4],
    pub quad_points: Vec<[f32; 8]>,
    pub ink_paths: Vec<Vec<[f32; 2]>>,
    pub vertices: Vec<[f32; 2]>,
    pub line_points: Option<[f32; 4]>,
    pub callout_points: Vec<[f32; 2]>,
    pub color_rgb: [f32; 3],
    pub interior_rgb: Option<[f32; 3]>,
    pub opacity: f32,
    pub border_width: f32,
    pub author: String,
    pub subject: String,
    pub contents: String,
    pub created_date: String,
    pub modified_date: String,
    pub state: ReviewState,
    pub in_reply_to_nm: Option<String>,
    pub reply_type: Option<String>,
    pub icon_name: Option<String>,
    pub stamp_name: Option<String>,
    pub measure_value: Option<f64>,
    pub measure_unit: Option<MeasureUnit>,
    pub measure_display: Option<String>,
    pub attachment_filename: Option<String>,
    pub attachment_size: Option<usize>,
}

/// Metin işaretleme (vurgulama, alt/üst çizgi, düzeltme) isteği.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextMarkupRequest {
    pub page_number: u32,
    pub kind: AnnotationKind,
    pub rect: [f32; 4],
    pub quad_points: Option<Vec<[f32; 8]>>,
    pub color_rgb: [f32; 3],
    pub opacity: f32,
    pub author: String,
    pub contents: String,
    pub subject: Option<String>,
}

/// Yapışkan not ekleme isteği.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StickyNoteRequest {
    pub page_number: u32,
    pub point: [f32; 2],
    pub icon: StickyNoteIcon,
    pub color_rgb: [f32; 3],
    pub opacity: f32,
    pub author: String,
    pub contents: String,
    pub subject: Option<String>,
}

/// Oklu çağrı kutusu (`/FreeTextCallout`) isteği.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalloutRequest {
    pub page_number: u32,
    pub callout_points: Vec<[f32; 2]>,
    pub box_rect: [f32; 4],
    pub font_family: String,
    pub font_size: f32,
    pub color_rgb: [f32; 3],
    pub interior_rgb: [f32; 3],
    pub border_width: f32,
    pub opacity: f32,
    pub line_ending: LineEndingStyle,
    pub author: String,
    pub contents: String,
    pub subject: Option<String>,
}

/// Serbest çizim kalemi (`/Ink`) isteği.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InkRequest {
    pub page_number: u32,
    pub paths: Vec<Vec<[f32; 2]>>,
    pub color_rgb: [f32; 3],
    pub border_width: f32,
    pub opacity: f32,
    pub author: String,
    pub contents: String,
    pub subject: Option<String>,
}

/// Geometrik şekil (`/Line`, `/Square`, `/Circle`, `/Polygon`, `/PolyLine`) isteği.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShapeRequest {
    pub page_number: u32,
    pub kind: AnnotationKind,
    pub rect: Option<[f32; 4]>,
    pub line_points: Option<[f32; 4]>,
    pub vertices: Vec<[f32; 2]>,
    pub line_endings: Option<[LineEndingStyle; 2]>,
    pub color_rgb: [f32; 3],
    pub interior_rgb: Option<[f32; 3]>,
    pub border_width: f32,
    pub opacity: f32,
    pub author: String,
    pub contents: String,
    pub subject: Option<String>,
}

/// Mevcut açıklamayı güncelleme isteği.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UpdateAnnotationRequest {
    pub page_number: u32,
    pub annot_id: (u32, u16),
    pub contents: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub color_rgb: Option<[f32; 3]>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub interior_rgb: Option<Option<[f32; 3]>>,
    pub opacity: Option<f32>,
    pub border_width: Option<f32>,
    pub state: Option<ReviewState>,
    pub rect: Option<[f32; 4]>,
}

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

/// Açıklama listesi ve özet raporu için çok ölçütlü filtre.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AnnotationFilter {
    pub kinds: Option<Vec<AnnotationKind>>,
    pub authors: Option<Vec<String>>,
    pub states: Option<Vec<ReviewState>>,
    pub query: Option<String>,
    pub page_number: Option<u32>,
}

/// Açıklama sıralama ölçütü.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AnnotationSortBy {
    #[default]
    Page,
    Author,
    Kind,
    ModifiedDate,
}

/// Açıklamaları Türkçe büyük/küçük harf duyarsız arama (`i↔İ`, `ı↔I`) ve Türkçe alfabetik
/// sıralama kurallarıyla filtreler ve sıralar.
pub fn filter_and_sort_annotations(
    records: &[AnnotationRecord],
    filter: Option<&AnnotationFilter>,
    sort_by: AnnotationSortBy,
) -> Vec<AnnotationRecord> {
    let mut out: Vec<AnnotationRecord> = records
        .iter()
        .filter(|rec| {
            let Some(f) = filter else {
                return true;
            };
            if let Some(page) = f.page_number {
                if rec.page_number != page {
                    return false;
                }
            }
            if let Some(kinds) = &f.kinds {
                if !kinds.is_empty() && !kinds.contains(&rec.kind) {
                    return false;
                }
            }
            if let Some(states) = &f.states {
                if !states.is_empty() && !states.contains(&rec.state) {
                    return false;
                }
            }
            if let Some(authors) = &f.authors {
                if !authors.is_empty() {
                    let rec_author_fold = fold_for_search_tr(&rec.author);
                    let matches_author = authors
                        .iter()
                        .any(|a| fold_for_search_tr(a) == rec_author_fold);
                    if !matches_author {
                        return false;
                    }
                }
            }
            if let Some(q) = &f.query {
                let q_trimmed = normalize_nfc(q.trim());
                if !q_trimmed.is_empty() {
                    let needle = fold_for_search_tr(&q_trimmed);
                    let mut haystack = String::with_capacity(128);
                    haystack.push_str(&rec.contents);
                    haystack.push('\n');
                    haystack.push_str(&rec.author);
                    haystack.push('\n');
                    haystack.push_str(&rec.subject);
                    if let Some(disp) = &rec.measure_display {
                        haystack.push('\n');
                        haystack.push_str(disp);
                    }
                    if let Some(fname) = &rec.attachment_filename {
                        haystack.push('\n');
                        haystack.push_str(fname);
                    }
                    if let Some(sname) = &rec.stamp_name {
                        haystack.push('\n');
                        haystack.push_str(sname);
                    }
                    if !fold_for_search_tr(&haystack).contains(&needle) {
                        return false;
                    }
                }
            }
            true
        })
        .cloned()
        .collect();

    match sort_by {
        AnnotationSortBy::Page => {
            out.sort_by(|a, b| {
                a.page_number
                    .cmp(&b.page_number)
                    .then_with(|| b.rect[3].total_cmp(&a.rect[3]))
                    .then_with(|| a.rect[0].total_cmp(&b.rect[0]))
            });
        }
        AnnotationSortBy::Author => {
            out.sort_by(|a, b| {
                cmp_tr(&a.author, &b.author).then_with(|| a.page_number.cmp(&b.page_number))
            });
        }
        AnnotationSortBy::Kind => {
            out.sort_by(|a, b| {
                cmp_tr(a.kind.label_tr(), b.kind.label_tr())
                    .then_with(|| a.page_number.cmp(&b.page_number))
            });
        }
        AnnotationSortBy::ModifiedDate => {
            out.sort_by(|a, b| {
                b.modified_date
                    .cmp(&a.modified_date)
                    .then_with(|| a.page_number.cmp(&b.page_number))
            });
        }
    }

    out
}
