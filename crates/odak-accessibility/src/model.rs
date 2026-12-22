use serde::{Deserialize, Serialize};

/// PDF/UA (ISO 14289-1) standart yapı etiketi rolleri.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum StructRole {
    Document,
    Part,
    Sect,
    H1,
    H2,
    H3,
    H4,
    #[default]
    P,
    L,
    LI,
    Table,
    TR,
    TH,
    TD,
    Figure,
    Formula,
    Caption,
    Link,
    Form,
    Span,
    Artifact,
}

impl StructRole {
    pub fn as_pdf_name(&self) -> &'static [u8] {
        match self {
            Self::Document => b"Document",
            Self::Part => b"Part",
            Self::Sect => b"Sect",
            Self::H1 => b"H1",
            Self::H2 => b"H2",
            Self::H3 => b"H3",
            Self::H4 => b"H4",
            Self::P => b"P",
            Self::L => b"L",
            Self::LI => b"LI",
            Self::Table => b"Table",
            Self::TR => b"TR",
            Self::TH => b"TH",
            Self::TD => b"TD",
            Self::Figure => b"Figure",
            Self::Formula => b"Formula",
            Self::Caption => b"Caption",
            Self::Link => b"Link",
            Self::Form => b"Form",
            Self::Span => b"Span",
            Self::Artifact => b"Artifact",
        }
    }

    pub fn from_pdf_name(name: &[u8]) -> Self {
        match name {
            b"Document" => Self::Document,
            b"Part" => Self::Part,
            b"Sect" => Self::Sect,
            b"H1" | b"H" => Self::H1,
            b"H2" => Self::H2,
            b"H3" => Self::H3,
            b"H4" | b"H5" | b"H6" => Self::H4,
            b"P" => Self::P,
            b"L" => Self::L,
            b"LI" | b"LBody" | b"Lbl" => Self::LI,
            b"Table" => Self::Table,
            b"TR" => Self::TR,
            b"TH" => Self::TH,
            b"TD" => Self::TD,
            b"Figure" => Self::Figure,
            b"Formula" => Self::Formula,
            b"Caption" => Self::Caption,
            b"Link" => Self::Link,
            b"Form" => Self::Form,
            b"Artifact" => Self::Artifact,
            _ => Self::Span,
        }
    }

    pub fn label_tr(&self) -> &'static str {
        match self {
            Self::Document => "Belge (Document)",
            Self::Part => "Bölüm (Part)",
            Self::Sect => "Kısım (Sect)",
            Self::H1 => "Başlık 1 (H1)",
            Self::H2 => "Başlık 2 (H2)",
            Self::H3 => "Başlık 3 (H3)",
            Self::H4 => "Başlık 4 (H4)",
            Self::P => "Paragraf (P)",
            Self::L => "Liste (L)",
            Self::LI => "Liste Öğesi (LI)",
            Self::Table => "Tablo (Table)",
            Self::TR => "Tablo Satırı (TR)",
            Self::TH => "Tablo Başlık Hücresi (TH)",
            Self::TD => "Tablo Veri Hücresi (TD)",
            Self::Figure => "Görsel / Şekil (Figure)",
            Self::Formula => "Formül (Formula)",
            Self::Caption => "Alt Yazı (Caption)",
            Self::Link => "Köprü (Link)",
            Self::Form => "Form Alanı (Form)",
            Self::Span => "Satır İçi Metin (Span)",
            Self::Artifact => "Dekoratif Öğe (Artifact)",
        }
    }
}

/// `/StructTreeRoot` içerisindeki tekil yapı etiketi düğümü.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StructTagNode {
    pub id: String,
    pub object_id: Option<(u32, u16)>,
    pub role: StructRole,
    pub page_number: Option<u32>,
    pub text_preview: String,
    pub alt_text: Option<String>,
    pub actual_text: Option<String>,
    pub lang: Option<String>,
    pub mcid: Option<i64>,
    pub bbox: Option<[f32; 4]>,
    pub children: Vec<StructTagNode>,
}

/// Sesli Okuma (TTS) için cümle bazlı okuma sırası ve vurgulama kutuları.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadingOrderSentence {
    pub index: usize,
    pub page_number: u32,
    pub text: String,
    pub detected_lang: String,
    pub role: StructRole,
    pub rects: Vec<[f32; 4]>,
}

/// Erişilebilirlik uyumluluk bulgu şiddeti.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccessibilitySeverity {
    Error,
    Warning,
    Info,
    Pass,
}

/// Erişilebilirlik denetim kategorisi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccessibilityCategory {
    DocumentMeta,
    Language,
    StructureTree,
    Headings,
    ImagesAltText,
    Tables,
    Forms,
    Links,
    FontsUnicode,
    ReadingOrder,
}

/// Tek bir PDF/UA-1 (ISO 14289-1) denetim sonucu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessibilityIssue {
    pub rule_id: String,
    pub clause_pdf_ua: String,
    pub severity: AccessibilitySeverity,
    pub category: AccessibilityCategory,
    pub title_tr: String,
    pub description_tr: String,
    pub page_numbers: Vec<u32>,
    pub fixable: bool,
    pub fix_hint_tr: Option<String>,
}

/// Belgenin kapsamlı PDF/UA-1 erişilebilirlik raporu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessibilityReport {
    pub passed: bool,
    pub score_percent: u8,
    pub pdf_ua_identifier_present: bool,
    pub marked_tagged: bool,
    pub has_struct_tree: bool,
    pub display_doc_title: bool,
    pub document_lang: Option<String>,
    pub document_title: Option<String>,
    pub total_tags: u32,
    pub figures_count: u32,
    pub figures_missing_alt: u32,
    pub headings_count: u32,
    pub tables_count: u32,
    pub forms_count: u32,
    pub forms_missing_tooltip: u32,
    pub error_count: u32,
    pub warning_count: u32,
    pub pass_count: u32,
    pub issues: Vec<AccessibilityIssue>,
    pub checked_at_tr: String,
}

/// Otomatik PDF/UA yapı etiketleme seçenekleri.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoTagOptions {
    pub document_lang: String,
    pub document_title: Option<String>,
    pub mark_pdf_ua_xmp: bool,
    pub set_display_doc_title: bool,
    pub overwrite_existing: bool,
}

impl Default for AutoTagOptions {
    fn default() -> Self {
        Self {
            document_lang: "tr-TR".to_string(),
            document_title: None,
            mark_pdf_ua_xmp: true,
            set_display_doc_title: true,
            overwrite_existing: true,
        }
    }
}

/// Mevcut bir yapı etiketi düğümünü güncelleme isteği.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagUpdateRequest {
    pub object_id: (u32, u16),
    pub role: Option<StructRole>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub alt_text: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub actual_text: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub lang: Option<Option<String>>,
}

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

/// Yeni bir yapı etiketi düğümü ekleme isteği.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AddTagRequest {
    pub parent_object_id: Option<(u32, u16)>,
    pub role: StructRole,
    pub page_number: u32,
    pub text_preview: String,
    pub alt_text: Option<String>,
    pub lang: Option<String>,
    pub bbox: Option<[f32; 4]>,
}
