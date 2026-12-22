use std::fs::File;
use std::path::{Path, PathBuf};

use chrono::Local;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use memmap2::Mmap;
use odak_tr_locale::normalize_nfc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::atomic_save::{save_document_atomic, SaveReport};
use crate::error::CoreError;
use crate::pdf_string::{encode_pdf_date, object_to_text, pdf_text_object};
use crate::undo::{DocumentTransaction, UndoManager};

/// Tek bir PDF sayfasının geometri ve kutu bilgileri (PDF noktası cinsinden, 1 pt = 1/72 inç).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageGeometry {
    pub page_number: u32,
    pub media_box: [f32; 4],
    pub crop_box: [f32; 4],
    pub trim_box: Option<[f32; 4]>,
    pub bleed_box: Option<[f32; 4]>,
    pub rotation: i32,
    pub width_pt: f32,
    pub height_pt: f32,
}

/// PDF belgesinin /Info sözlüğündeki standart üstveri alanları.
/// Not: Güvenlik, şifreleme veya izin alanları kapsam gereği kesinlikle içerilmez.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentMetadata {
    pub title: String,
    pub author: String,
    pub subject: String,
    pub keywords: String,
    pub creator: String,
    pub producer: String,
    pub creation_date: String,
    pub mod_date: String,
}

/// Ön yüze ve komut katmanına aktarılan özet belge durumu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentSummary {
    pub id: String,
    pub path: Option<String>,
    pub display_name: String,
    pub page_count: u32,
    pub dirty: bool,
    pub revision: u64,
    pub can_undo: bool,
    pub can_redo: bool,
    pub undo_label: Option<String>,
    pub redo_label: Option<String>,
    pub pages: Vec<PageGeometry>,
    pub metadata: DocumentMetadata,
}

/// Açık bir PDF belgesinin oturumu: bellek eşlemeli yükleme, işlem yığını ve atomik kayıt.
pub struct PdfSession {
    pub id: String,
    pub path: Option<PathBuf>,
    pub doc: Document,
    pub dirty: bool,
    pub revision: u64,
    undo_manager: UndoManager,
}

impl PdfSession {
    /// Yerel PDF dosyasını bellek eşlemeli (zero-copy `mmap`) olarak açar.
    pub fn open(path: &Path) -> Result<Self, CoreError> {
        let file = File::open(path)?;
        if file.metadata()?.len() == 0 {
            return Err(CoreError::PdfParse(
                "Dosya boş (0 bayt); geçerli bir PDF belgesi değil.".into(),
            ));
        }
        // SAFETY: Dosya salt okunur olarak açılır; yükleme tamamlanana kadar mmap geçerlidir.
        let mmap = unsafe { Mmap::map(&file)? };
        let doc = Document::load_mem(&mmap)?;
        if doc.is_encrypted() {
            return Err(CoreError::PdfParse(
                "Bu PDF belgesi koruma veya erişim kısıtlaması içerdiği için açılamıyor; yalnızca korumasız PDF belgeleri desteklenir.".into(),
            ));
        }
        Ok(Self {
            id: Uuid::new_v4().to_string(),
            path: Some(path.to_path_buf()),
            doc,
            dirty: false,
            revision: 0,
            undo_manager: UndoManager::default(),
        })
    }

    /// Bellek içi PDF baytlarından oturum açar.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CoreError> {
        if bytes.is_empty() {
            return Err(CoreError::PdfParse(
                "Belge verisi boş; geçerli bir PDF belgesi değil.".into(),
            ));
        }
        let doc = Document::load_mem(bytes)?;
        if doc.is_encrypted() {
            return Err(CoreError::PdfParse(
                "Bu PDF belgesi koruma veya erişim kısıtlaması içerdiği için açılamıyor; yalnızca korumasız PDF belgeleri desteklenir.".into(),
            ));
        }
        Ok(Self {
            id: Uuid::new_v4().to_string(),
            path: None,
            doc,
            dirty: false,
            revision: 0,
            undo_manager: UndoManager::default(),
        })
    }

    /// Belirtilen sayfa boyutlarıyla (varsayılan A4: 595.28 x 841.89 pt) tek sayfalık boş PDF oluşturur.
    pub fn create_blank(width_pt: f32, height_pt: f32) -> Self {
        Self::create_blank_with_pages(1, width_pt, height_pt)
    }

    /// Belirtilen sayıda boş sayfaya sahip geçerli bir PDF 1.7 belgesi oluşturur.
    pub fn create_blank_with_pages(pages: usize, width_pt: f32, height_pt: f32) -> Self {
        let page_count = pages.max(1);
        let mut doc = Document::new();
        doc.version = "1.7".to_string();

        let pages_id = doc.new_object_id();

        let mut kids = Vec::with_capacity(page_count);
        for _ in 0..page_count {
            let resources_id = doc.add_object(Dictionary::new());
            let content_id = doc.add_object(Stream::new(Dictionary::new(), Vec::new()));
            let mut page_dict = Dictionary::new();
            page_dict.set("Type", Object::Name(b"Page".to_vec()));
            page_dict.set("Parent", Object::Reference(pages_id));
            page_dict.set(
                "MediaBox",
                Object::Array(vec![
                    Object::Real(0.0),
                    Object::Real(0.0),
                    Object::Real(width_pt as f64),
                    Object::Real(height_pt as f64),
                ]),
            );
            page_dict.set("Resources", Object::Reference(resources_id));
            page_dict.set("Contents", Object::Reference(content_id));
            let page_id = doc.add_object(page_dict);
            kids.push(Object::Reference(page_id));
        }

        let mut pages_dict = Dictionary::new();
        pages_dict.set("Type", Object::Name(b"Pages".to_vec()));
        pages_dict.set("Kids", Object::Array(kids));
        pages_dict.set("Count", Object::Integer(page_count as i64));
        doc.objects.insert(pages_id, Object::Dictionary(pages_dict));

        let mut catalog_dict = Dictionary::new();
        catalog_dict.set("Type", Object::Name(b"Catalog".to_vec()));
        catalog_dict.set("Pages", Object::Reference(pages_id));
        let catalog_id = doc.add_object(catalog_dict);

        let now_str = encode_pdf_date(Local::now());
        let mut info_dict = Dictionary::new();
        info_dict.set("Title", pdf_text_object("Adsız Belge"));
        info_dict.set("Creator", pdf_text_object("OdakPDF"));
        info_dict.set("Producer", pdf_text_object("OdakPDF Yerel PDF Motoru"));
        info_dict.set("CreationDate", pdf_text_object(&now_str));
        info_dict.set("ModDate", pdf_text_object(&now_str));
        let info_id = doc.add_object(info_dict);

        doc.trailer.set("Root", Object::Reference(catalog_id));
        doc.trailer.set("Info", Object::Reference(info_id));

        Self {
            id: Uuid::new_v4().to_string(),
            path: None,
            doc,
            dirty: false,
            revision: 0,
            undo_manager: UndoManager::default(),
        }
    }

    pub fn display_name(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Adsız Belge.pdf".to_string())
    }

    pub fn page_count(&self) -> u32 {
        self.doc.get_pages().len() as u32
    }

    pub fn page_object_id(&self, page_num: u32) -> Result<ObjectId, CoreError> {
        let pages = self.doc.get_pages();
        pages
            .get(&page_num)
            .copied()
            .ok_or(CoreError::InvalidPage(page_num))
    }

    /// Belirtilen sayfanın /MediaBox, /CropBox, /TrimBox, /BleedBox ve /Rotate değerlerini
    /// /Pages atasından kalıtım alarak çözümler.
    pub fn page_geometry(&self, page_num: u32) -> Result<PageGeometry, CoreError> {
        let page_id = self.page_object_id(page_num)?;
        let media_box = self
            .resolve_inherited_box(page_id, b"MediaBox")
            .unwrap_or([0.0, 0.0, 595.28, 841.89]);
        let crop_box = self
            .resolve_inherited_box(page_id, b"CropBox")
            .unwrap_or(media_box);
        let trim_box = self.resolve_inherited_box(page_id, b"TrimBox");
        let bleed_box = self.resolve_inherited_box(page_id, b"BleedBox");
        let rotation = self.resolve_inherited_rotation(page_id);

        let raw_w = (crop_box[2] - crop_box[0]).abs();
        let raw_h = (crop_box[3] - crop_box[1]).abs();
        let norm_rot = rotation.rem_euclid(360);
        let (width_pt, height_pt) = if norm_rot == 90 || norm_rot == 270 {
            (raw_h, raw_w)
        } else {
            (raw_w, raw_h)
        };

        Ok(PageGeometry {
            page_number: page_num,
            media_box,
            crop_box,
            trim_box,
            bleed_box,
            rotation: norm_rot,
            width_pt,
            height_pt,
        })
    }

    pub fn all_page_geometries(&self) -> Vec<PageGeometry> {
        let count = self.page_count();
        (1..=count)
            .filter_map(|n| self.page_geometry(n).ok())
            .collect()
    }

    fn resolve_inherited_box(&self, start_id: ObjectId, key: &[u8]) -> Option<[f32; 4]> {
        let mut current = Some(start_id);
        let mut guard = 0usize;
        while let Some(id) = current {
            if guard > 64 {
                break;
            }
            guard += 1;
            let dict = self.doc.get_dictionary(id).ok()?;
            if let Ok(obj) = dict.get(key) {
                if let Some(arr) = self.deref_array(obj) {
                    if arr.len() >= 4 {
                        return Some([
                            obj_to_f32(&arr[0]).unwrap_or(0.0),
                            obj_to_f32(&arr[1]).unwrap_or(0.0),
                            obj_to_f32(&arr[2]).unwrap_or(595.28),
                            obj_to_f32(&arr[3]).unwrap_or(841.89),
                        ]);
                    }
                }
            }
            current = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
        }
        None
    }

    fn resolve_inherited_rotation(&self, start_id: ObjectId) -> i32 {
        let mut current = Some(start_id);
        let mut guard = 0usize;
        while let Some(id) = current {
            if guard > 64 {
                break;
            }
            guard += 1;
            let Ok(dict) = self.doc.get_dictionary(id) else {
                break;
            };
            if let Ok(obj) = dict.get(b"Rotate") {
                if let Ok(val) = self.deref_object(obj).as_i64() {
                    return val as i32;
                }
            }
            current = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
        }
        0
    }

    fn deref_object<'a>(&'a self, mut obj: &'a Object) -> &'a Object {
        let mut guard = 0usize;
        while let Object::Reference(id) = obj {
            if guard > 32 {
                break;
            }
            guard += 1;
            if let Some(target) = self.doc.objects.get(id) {
                obj = target;
            } else {
                break;
            }
        }
        obj
    }

    fn deref_array<'a>(&'a self, obj: &'a Object) -> Option<&'a [Object]> {
        match self.deref_object(obj) {
            Object::Array(arr) => Some(arr.as_slice()),
            _ => None,
        }
    }

    /// Belgenin /Info sözlüğünden üstveri okur.
    pub fn metadata(&self) -> DocumentMetadata {
        let mut meta = DocumentMetadata::default();
        let Ok(info_ref) = self.doc.trailer.get(b"Info") else {
            return meta;
        };
        let info_dict = match info_ref {
            Object::Reference(id) => match self.doc.get_dictionary(*id) {
                Ok(d) => d,
                Err(_) => return meta,
            },
            Object::Dictionary(d) => d,
            _ => return meta,
        };

        let read_field = |key: &[u8]| -> String {
            info_dict
                .get(key)
                .ok()
                .and_then(|o| object_to_text(self.deref_object(o)))
                .unwrap_or_default()
        };

        meta.title = read_field(b"Title");
        meta.author = read_field(b"Author");
        meta.subject = read_field(b"Subject");
        meta.keywords = read_field(b"Keywords");
        meta.creator = read_field(b"Creator");
        meta.producer = read_field(b"Producer");
        meta.creation_date = read_field(b"CreationDate");
        meta.mod_date = read_field(b"ModDate");
        meta
    }

    /// Belge üstverisini günceller ve Undo yığınına kaydeder.
    pub fn set_metadata(&mut self, meta: DocumentMetadata) -> Result<(), CoreError> {
        self.apply_mutation("Belge özelliklerini güncelle", |tx| {
            let info_id = match tx.doc().trailer.get(b"Info").ok().and_then(|o| o.as_reference().ok()) {
                Some(id) if tx.doc().objects.contains_key(&id) => id,
                _ => {
                    let id = tx.add_object(Dictionary::new());
                    tx.trailer_mut().set("Info", Object::Reference(id));
                    id
                }
            };

            let mod_date = if meta.mod_date.trim().is_empty() {
                encode_pdf_date(Local::now())
            } else {
                normalize_nfc(&meta.mod_date)
            };

            let obj = tx.get_object_mut(info_id)?;
            let dict = obj
                .as_dict_mut()
                .map_err(|e| CoreError::PdfParse(e.to_string()))?;

            set_or_remove_text(dict, b"Title", &meta.title);
            set_or_remove_text(dict, b"Author", &meta.author);
            set_or_remove_text(dict, b"Subject", &meta.subject);
            set_or_remove_text(dict, b"Keywords", &meta.keywords);
            set_or_remove_text(dict, b"Creator", &meta.creator);
            if meta.producer.trim().is_empty() {
                set_or_remove_text(dict, b"Producer", "OdakPDF Yerel PDF Motoru");
            } else {
                set_or_remove_text(dict, b"Producer", &meta.producer);
            }
            if !meta.creation_date.trim().is_empty() {
                set_or_remove_text(dict, b"CreationDate", &meta.creation_date);
            }
            set_or_remove_text(dict, b"ModDate", &mod_date);

            Ok(())
        })
    }

    /// Tek bir tersinir işlem (Undo/Redo) içinde belge mutasyonu uygular.
    pub fn apply_mutation<F, R>(
        &mut self,
        label_tr: impl Into<String>,
        f: F,
    ) -> Result<R, CoreError>
    where
        F: FnOnce(&mut DocumentTransaction<'_>) -> Result<R, CoreError>,
    {
        self.apply_mutation_with(label_tr, f)
    }

    /// Tek bir tersinir işlem (Undo/Redo) içinde özel hata türüyle belge mutasyonu uygular.
    pub fn apply_mutation_with<F, R, E>(
        &mut self,
        label_tr: impl Into<String>,
        f: F,
    ) -> Result<R, E>
    where
        F: FnOnce(&mut DocumentTransaction<'_>) -> Result<R, E>,
    {
        let label = label_tr.into();
        let mut tx = DocumentTransaction::begin(&mut self.doc);
        match f(&mut tx) {
            Ok(result) => {
                let cmd = tx.commit(label);
                if !cmd.diffs.is_empty()
                    || cmd.before_max_id != cmd.after_max_id
                    || cmd.before_trailer != cmd.after_trailer
                {
                    self.undo_manager.push(cmd);
                    self.dirty = true;
                    self.revision = self.revision.saturating_add(1);
                }
                Ok(result)
            }
            Err(err) => {
                tx.rollback();
                Err(err)
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        self.undo_manager.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.undo_manager.can_redo()
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo_manager.undo_label()
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.undo_manager.redo_label()
    }

    /// Son değişikliği geri alır.
    pub fn undo(&mut self) -> Result<String, CoreError> {
        let label = self.undo_manager.undo(&mut self.doc)?;
        self.dirty = true;
        self.revision = self.revision.saturating_add(1);
        Ok(label)
    }

    /// Geri alınan değişikliği yineler.
    pub fn redo(&mut self) -> Result<String, CoreError> {
        let label = self.undo_manager.redo(&mut self.doc)?;
        self.dirty = true;
        self.revision = self.revision.saturating_add(1);
        Ok(label)
    }

    /// Belgeyi mevcut dosya yoluna atomik olarak kaydeder.
    pub fn save(&mut self) -> Result<SaveReport, CoreError> {
        let target = self.path.clone().ok_or(CoreError::NoSavePath)?;
        let report = save_document_atomic(&mut self.doc, &target)?;
        self.dirty = false;
        Ok(report)
    }

    /// Belgeyi yeni bir dosya yoluna atomik olarak kaydeder ve etkin yolu günceller.
    pub fn save_as(&mut self, path: &Path) -> Result<SaveReport, CoreError> {
        let report = save_document_atomic(&mut self.doc, path)?;
        self.path = Some(path.to_path_buf());
        self.dirty = false;
        Ok(report)
    }

    /// Belgeyi bellek içi PDF bayt dizisine serileştirir.
    pub fn to_bytes(&mut self) -> Result<Vec<u8>, CoreError> {
        let mut buf = Vec::new();
        self.doc.save_to(&mut buf)?;
        Ok(buf)
    }

    /// Ön yüz için eksiksiz belge özetini üretir.
    pub fn summary(&self) -> DocumentSummary {
        DocumentSummary {
            id: self.id.clone(),
            path: self.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
            display_name: self.display_name(),
            page_count: self.page_count(),
            dirty: self.dirty,
            revision: self.revision,
            can_undo: self.can_undo(),
            can_redo: self.can_redo(),
            undo_label: self.undo_label().map(|s| s.to_string()),
            redo_label: self.redo_label().map(|s| s.to_string()),
            pages: self.all_page_geometries(),
            metadata: self.metadata(),
        }
    }
}

fn set_or_remove_text(dict: &mut Dictionary, key: &[u8], value: &str) {
    let nfc = normalize_nfc(value);
    if nfc.is_empty() {
        dict.remove(key);
    } else {
        dict.set(key, pdf_text_object(&nfc));
    }
}

pub(crate) fn obj_to_f32(obj: &Object) -> Option<f32> {
    match obj {
        Object::Real(v) => Some(*v as f32),
        Object::Integer(v) => Some(*v as f32),
        _ => None,
    }
}
