use std::collections::{BTreeMap, VecDeque};

use lopdf::{Dictionary, Document, Object, ObjectId};

use crate::error::CoreError;

/// Tek bir PDF dolaylı nesnesinin değişiklik öncesi ve sonrası durumu.
#[derive(Debug, Clone)]
pub struct ObjectDiff {
    pub id: ObjectId,
    pub before: Option<Object>,
    pub after: Option<Object>,
}

/// Geri alınabilir / yinelenebilir tek bir belge düzenleme komutu.
#[derive(Debug, Clone)]
pub struct DocumentCommand {
    pub label_tr: String,
    pub diffs: Vec<ObjectDiff>,
    pub before_max_id: u32,
    pub after_max_id: u32,
    pub before_trailer: Dictionary,
    pub after_trailer: Dictionary,
}

impl DocumentCommand {
    pub fn apply_undo(&self, doc: &mut Document) {
        for diff in self.diffs.iter().rev() {
            match &diff.before {
                Some(obj) => {
                    doc.objects.insert(diff.id, obj.clone());
                }
                None => {
                    doc.objects.remove(&diff.id);
                }
            }
        }
        doc.max_id = self.before_max_id;
        doc.trailer = self.before_trailer.clone();
    }

    pub fn apply_redo(&self, doc: &mut Document) {
        for diff in &self.diffs {
            match &diff.after {
                Some(obj) => {
                    doc.objects.insert(diff.id, obj.clone());
                }
                None => {
                    doc.objects.remove(&diff.id);
                }
            }
        }
        doc.max_id = self.after_max_id;
        doc.trailer = self.after_trailer.clone();
    }
}

/// Nesne-farkı tabanlı sınırlı kapasiteli (varsayılan 200 adım) Undo/Redo yöneticisi.
#[derive(Debug, Clone)]
pub struct UndoManager {
    undo_stack: VecDeque<DocumentCommand>,
    redo_stack: Vec<DocumentCommand>,
    max_depth: usize,
}

impl Default for UndoManager {
    fn default() -> Self {
        Self::new(200)
    }
}

impl UndoManager {
    pub fn new(max_depth: usize) -> Self {
        Self {
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
            max_depth: max_depth.max(1),
        }
    }

    pub fn push(&mut self, cmd: DocumentCommand) {
        if cmd.diffs.is_empty()
            && cmd.before_max_id == cmd.after_max_id
            && cmd.before_trailer == cmd.after_trailer
        {
            return;
        }
        self.redo_stack.clear();
        if self.undo_stack.len() >= self.max_depth {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(cmd);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo_stack.back().map(|c| c.label_tr.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo_stack.last().map(|c| c.label_tr.as_str())
    }

    pub fn undo(&mut self, doc: &mut Document) -> Result<String, CoreError> {
        let cmd = self.undo_stack.pop_back().ok_or(CoreError::NothingToUndo)?;
        let label = cmd.label_tr.clone();
        cmd.apply_undo(doc);
        self.redo_stack.push(cmd);
        Ok(label)
    }

    pub fn redo(&mut self, doc: &mut Document) -> Result<String, CoreError> {
        let cmd = self.redo_stack.pop().ok_or(CoreError::NothingToRedo)?;
        let label = cmd.label_tr.clone();
        cmd.apply_redo(doc);
        self.undo_stack.push_back(cmd);
        Ok(label)
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }
}

/// Yalnızca dokunulan nesnelerin anlık görüntüsünü alarak dev PDF'lerde bile O(dokunulan) maliyetle
/// atomik ve geri alınabilir mutasyon sağlayan işlem bağlamı.
pub struct DocumentTransaction<'a> {
    doc: &'a mut Document,
    touched: BTreeMap<ObjectId, Option<Object>>,
    before_max_id: u32,
    before_trailer: Dictionary,
    committed: bool,
}

impl<'a> DocumentTransaction<'a> {
    pub fn begin(doc: &'a mut Document) -> Self {
        let before_max_id = doc.max_id;
        let before_trailer = doc.trailer.clone();
        Self {
            doc,
            touched: BTreeMap::new(),
            before_max_id,
            before_trailer,
            committed: false,
        }
    }

    pub fn doc(&self) -> &Document {
        self.doc
    }

    /// Verilen nesne kimliğini değişiklik öncesi görüntüye dahil eder.
    pub fn snapshot_id(&mut self, id: ObjectId) {
        if !self.touched.contains_key(&id) {
            self.touched.insert(id, self.doc.objects.get(&id).cloned());
        }
    }

    pub fn get_object(&self, id: ObjectId) -> Result<&Object, CoreError> {
        self.doc
            .objects
            .get(&id)
            .ok_or_else(|| CoreError::ObjectNotFound(format!("{} {}", id.0, id.1)))
    }

    pub fn get_object_mut(&mut self, id: ObjectId) -> Result<&mut Object, CoreError> {
        self.snapshot_id(id);
        self.doc
            .objects
            .get_mut(&id)
            .ok_or_else(|| CoreError::ObjectNotFound(format!("{} {}", id.0, id.1)))
    }

    pub fn add_object(&mut self, obj: impl Into<Object>) -> ObjectId {
        let id = self.doc.add_object(obj);
        self.touched.entry(id).or_insert(None);
        id
    }

    pub fn set_object(&mut self, id: ObjectId, obj: impl Into<Object>) {
        self.snapshot_id(id);
        self.doc.objects.insert(id, obj.into());
    }

    pub fn remove_object(&mut self, id: ObjectId) -> Option<Object> {
        self.snapshot_id(id);
        self.doc.objects.remove(&id)
    }

    pub fn trailer_mut(&mut self) -> &mut Dictionary {
        &mut self.doc.trailer
    }

    pub fn commit(mut self, label_tr: impl Into<String>) -> DocumentCommand {
        self.committed = true;
        let mut diffs = Vec::with_capacity(self.touched.len());
        for (id, before) in std::mem::take(&mut self.touched) {
            let after = self.doc.objects.get(&id).cloned();
            if before != after {
                diffs.push(ObjectDiff { id, before, after });
            }
        }
        DocumentCommand {
            label_tr: label_tr.into(),
            diffs,
            before_max_id: self.before_max_id,
            after_max_id: self.doc.max_id,
            before_trailer: self.before_trailer.clone(),
            after_trailer: self.doc.trailer.clone(),
        }
    }

    pub fn rollback(mut self) {
        self.rollback_inner();
        self.committed = true;
    }

    fn rollback_inner(&mut self) {
        for (id, before) in self.touched.iter().rev() {
            match before {
                Some(obj) => {
                    self.doc.objects.insert(*id, obj.clone());
                }
                None => {
                    self.doc.objects.remove(id);
                }
            }
        }
        self.doc.max_id = self.before_max_id;
        self.doc.trailer = self.before_trailer.clone();
    }
}

impl Drop for DocumentTransaction<'_> {
    fn drop(&mut self) {
        if !self.committed {
            self.rollback_inner();
        }
    }
}
