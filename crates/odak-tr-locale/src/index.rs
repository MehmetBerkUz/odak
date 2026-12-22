use std::collections::HashSet;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::case::{fold_for_search_tr, normalize_nfc};
use crate::error::LocaleError;
use crate::regex_tr::{find_all_matches, SearchOptions};

/// Yerel klasör dizininde bulunan tek bir sayfa eşleşmesi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderSearchHit {
    pub path: String,
    pub title: String,
    pub page_number: u32,
    pub match_count: usize,
    pub snippet: String,
}

/// Yerel klasör dizini özet istatistikleri.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexStats {
    pub file_count: usize,
    pub page_count: usize,
}

/// Yerel PDF klasörlerini SQLite FTS5 ile artımlı dizinleyen Türkçe-duyarlı arama motoru.
pub struct FolderIndex {
    conn: Connection,
}

impl FolderIndex {
    /// Disk üzerindeki kalıcı dizin veritabanını açar veya oluşturur.
    pub fn open(path: &Path) -> Result<Self, LocaleError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| LocaleError::IndexError(e.to_string()))?;
        }
        let conn = Connection::open(path)?;
        let index = Self { conn };
        index.init_schema()?;
        Ok(index)
    }

    /// Bellek içi geçici dizin veritabanı açar.
    pub fn open_in_memory() -> Result<Self, LocaleError> {
        let conn = Connection::open_in_memory()?;
        let index = Self { conn };
        index.init_schema()?;
        Ok(index)
    }

    fn init_schema(&self) -> Result<(), LocaleError> {
        self.conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS indexed_files (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                path TEXT NOT NULL UNIQUE,
                mtime_secs INTEGER NOT NULL,
                file_size INTEGER NOT NULL,
                title TEXT NOT NULL,
                author TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS page_texts (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                file_id INTEGER NOT NULL REFERENCES indexed_files(id) ON DELETE CASCADE,
                page_number INTEGER NOT NULL,
                raw_text TEXT NOT NULL,
                folded_text TEXT NOT NULL,
                UNIQUE(file_id, page_number)
            );

            -- remove_diacritics 0 kritik: ç, ğ, ı, İ, ö, ş, ü karakterlerini bozmaz
            CREATE VIRTUAL TABLE IF NOT EXISTS pages_fts USING fts5(
                folded_text,
                content='page_texts',
                content_rowid='id',
                tokenize='unicode61 remove_diacritics 0'
            );

            -- Alt dize aramaları için Türkçe katlanmış metin üzerinde trigram dizini
            CREATE VIRTUAL TABLE IF NOT EXISTS pages_fts_trigram USING fts5(
                folded_text,
                content='page_texts',
                content_rowid='id',
                tokenize='trigram case_sensitive 1'
            );

            CREATE TRIGGER IF NOT EXISTS page_texts_ai AFTER INSERT ON page_texts BEGIN
                INSERT INTO pages_fts(rowid, folded_text) VALUES (new.id, new.folded_text);
                INSERT INTO pages_fts_trigram(rowid, folded_text) VALUES (new.id, new.folded_text);
            END;
            CREATE TRIGGER IF NOT EXISTS page_texts_ad AFTER DELETE ON page_texts BEGIN
                INSERT INTO pages_fts(pages_fts, rowid, folded_text) VALUES('delete', old.id, old.folded_text);
                INSERT INTO pages_fts_trigram(pages_fts_trigram, rowid, folded_text) VALUES('delete', old.id, old.folded_text);
            END;
            CREATE TRIGGER IF NOT EXISTS page_texts_au AFTER UPDATE ON page_texts BEGIN
                INSERT INTO pages_fts(pages_fts, rowid, folded_text) VALUES('delete', old.id, old.folded_text);
                INSERT INTO pages_fts(rowid, folded_text) VALUES (new.id, new.folded_text);
                INSERT INTO pages_fts_trigram(pages_fts_trigram, rowid, folded_text) VALUES('delete', old.id, old.folded_text);
                INSERT INTO pages_fts_trigram(rowid, folded_text) VALUES (new.id, new.folded_text);
            END;
            ",
        )?;
        Ok(())
    }

    /// Dosyanın değişiklik zamanı veya boyutuna göre yeniden dizinlenip dizinlenmeyeceğini kontrol eder.
    pub fn needs_reindex(
        &self,
        path: &Path,
        mtime_secs: i64,
        file_size: u64,
    ) -> Result<bool, LocaleError> {
        let path_str = path.to_string_lossy();
        let mut stmt = self
            .conn
            .prepare("SELECT mtime_secs, file_size FROM indexed_files WHERE path = ?1")?;
        let mut rows = stmt.query(params![path_str.as_ref()])?;
        if let Some(row) = rows.next()? {
            let db_mtime: i64 = row.get(0)?;
            let db_size: i64 = row.get(1)?;
            Ok(db_mtime != mtime_secs || db_size != file_size as i64)
        } else {
            Ok(true)
        }
    }

    /// Bir PDF belgesinin sayfa metinlerini dizine ekler veya günceller.
    pub fn upsert_document(
        &mut self,
        path: &Path,
        mtime_secs: i64,
        file_size: u64,
        title: &str,
        author: &str,
        pages: &[String],
    ) -> Result<(), LocaleError> {
        let path_str = path.to_string_lossy().into_owned();
        let nfc_title = normalize_nfc(title);
        let nfc_author = normalize_nfc(author);

        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM indexed_files WHERE path = ?1",
            params![path_str],
        )?;
        tx.execute(
            "INSERT INTO indexed_files (path, mtime_secs, file_size, title, author)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                path_str,
                mtime_secs,
                file_size as i64,
                nfc_title,
                nfc_author
            ],
        )?;
        let file_id = tx.last_insert_rowid();

        {
            let mut insert_page = tx.prepare(
                "INSERT INTO page_texts (file_id, page_number, raw_text, folded_text)
                 VALUES (?1, ?2, ?3, ?4)",
            )?;
            for (idx, page_text) in pages.iter().enumerate() {
                let nfc_raw = normalize_nfc(page_text);
                let folded = fold_for_search_tr(&nfc_raw);
                insert_page.execute(params![file_id, (idx + 1) as i64, nfc_raw, folded])?;
            }
        }

        tx.commit()?;
        Ok(())
    }

    /// Belirtilen dosya yolunu dizinden kaldırır.
    pub fn remove_file(&mut self, path: &Path) -> Result<(), LocaleError> {
        let path_str = path.to_string_lossy();
        self.conn.execute(
            "DELETE FROM indexed_files WHERE path = ?1",
            params![path_str.as_ref()],
        )?;
        Ok(())
    }

    /// Diskte artık bulunmayan dosyaları dizinden temizler.
    pub fn prune_missing_files(&mut self, existing: &HashSet<PathBuf>) -> Result<usize, LocaleError> {
        let existing_strings: HashSet<String> = existing
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();

        let to_remove: Vec<i64> = {
            let mut stmt = self.conn.prepare("SELECT id, path FROM indexed_files")?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut ids = Vec::new();
            for row in rows {
                let (id, path) = row?;
                if !existing_strings.contains(&path) {
                    ids.push(id);
                }
            }
            ids
        };

        let removed_count = to_remove.len();
        if !to_remove.is_empty() {
            let tx = self.conn.transaction()?;
            {
                let mut del = tx.prepare("DELETE FROM indexed_files WHERE id = ?1")?;
                for id in to_remove {
                    del.execute(params![id])?;
                }
            }
            tx.commit()?;
        }
        Ok(removed_count)
    }

    /// Yalnızca belirtilen kök klasör altındaki eksik dosyaları dizinden temizler.
    pub fn prune_missing_files_under(
        &mut self,
        root_dir: &Path,
        existing: &HashSet<PathBuf>,
    ) -> Result<usize, LocaleError> {
        let root_prefix = root_dir.to_string_lossy().into_owned();
        let existing_strings: HashSet<String> = existing
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();

        let to_remove: Vec<i64> = {
            let mut stmt = self.conn.prepare("SELECT id, path FROM indexed_files")?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut ids = Vec::new();
            for row in rows {
                let (id, path) = row?;
                let path_obj = Path::new(&path);
                if (path_obj.starts_with(root_dir) || path.starts_with(&root_prefix))
                    && !existing_strings.contains(&path)
                {
                    ids.push(id);
                }
            }
            ids
        };

        let removed_count = to_remove.len();
        if !to_remove.is_empty() {
            let tx = self.conn.transaction()?;
            {
                let mut del = tx.prepare("DELETE FROM indexed_files WHERE id = ?1")?;
                for id in to_remove {
                    del.execute(params![id])?;
                }
            }
            tx.commit()?;
        }
        Ok(removed_count)
    }

    /// Dizinlenmiş tüm yerel belgelerde Türkçe duyarlı arama yürütür.
    pub fn search(
        &self,
        query: &str,
        opts: &SearchOptions,
        limit: usize,
    ) -> Result<Vec<FolderSearchHit>, LocaleError> {
        let nfc_query = normalize_nfc(query);
        if nfc_query.is_empty() {
            return Err(LocaleError::InvalidRegex("Arama sorgusu boş olamaz".into()));
        }
        // Arama desenini önceden doğrula
        let _ = crate::regex_tr::compile_search_regex(&nfc_query, opts)?;

        let mut candidates: Vec<(String, String, u32, String)> = Vec::new();
        let folded_query = fold_for_search_tr(&nfc_query);
        let fts_tokens = if !opts.use_regex && opts.whole_word && opts.turkish_locale {
            extract_fts_tokens(&nfc_query)
        } else {
            Vec::new()
        };

        if !fts_tokens.is_empty() {
            // Tam sözcük modunda FTS5 unicode61 (remove_diacritics 0) ile hızlı token ön filtresi
            let fts_expr: String = fts_tokens
                .iter()
                .map(|tok| format!("\"{}\"", tok.replace('"', "\"\"")))
                .collect::<Vec<_>>()
                .join(" AND ");
            let mut stmt = self.conn.prepare(
                "SELECT f.path, f.title, p.page_number, p.raw_text
                 FROM pages_fts
                 JOIN page_texts p ON p.id = pages_fts.rowid
                 JOIN indexed_files f ON f.id = p.file_id
                 WHERE pages_fts MATCH ?1
                 ORDER BY f.path ASC, p.page_number ASC",
            )?;
            let rows = stmt.query_map(params![fts_expr], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)? as u32,
                    row.get::<_, String>(3)?,
                ))
            })?;
            for row in rows {
                candidates.push(row?);
            }
        } else if !opts.use_regex && opts.turkish_locale && folded_query.chars().count() >= 3 {
            // Alt dize aramalarında 3+ karakterli sorgular için trigram FTS5 ön filtresi
            let trigram_expr = format!("\"{}\"", folded_query.replace('"', "\"\""));
            let mut stmt = self.conn.prepare(
                "SELECT f.path, f.title, p.page_number, p.raw_text
                 FROM pages_fts_trigram
                 JOIN page_texts p ON p.id = pages_fts_trigram.rowid
                 JOIN indexed_files f ON f.id = p.file_id
                 WHERE pages_fts_trigram MATCH ?1
                 ORDER BY f.path ASC, p.page_number ASC",
            )?;
            let rows = stmt.query_map(params![trigram_expr], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)? as u32,
                    row.get::<_, String>(3)?,
                ))
            })?;
            for row in rows {
                candidates.push(row?);
            }
        } else {
            // Kısa sorgular (< 3 karakter), regex veya Türkçe dışı modlar için tam sayfa taraması
            let mut stmt = self.conn.prepare(
                "SELECT f.path, f.title, p.page_number, p.raw_text
                 FROM page_texts p
                 JOIN indexed_files f ON f.id = p.file_id
                 ORDER BY f.path ASC, p.page_number ASC",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)? as u32,
                    row.get::<_, String>(3)?,
                ))
            })?;
            for row in rows {
                candidates.push(row?);
            }
        }

        let mut hits = Vec::new();
        for (path, title, page_number, raw_text) in candidates {
            let matches = find_all_matches(&raw_text, &nfc_query, opts)?;
            if !matches.is_empty() {
                let first = &matches[0];
                let snippet = build_snippet(&raw_text, first.byte_start, first.byte_end, 48);
                hits.push(FolderSearchHit {
                    path,
                    title,
                    page_number,
                    match_count: matches.len(),
                    snippet,
                });
                if hits.len() >= limit {
                    break;
                }
            }
        }

        Ok(hits)
    }

    /// Dizinlenmiş dosya ve sayfa sayılarını döndürür.
    pub fn stats(&self) -> Result<IndexStats, LocaleError> {
        let file_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM indexed_files", [], |r| r.get(0))?;
        let page_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM page_texts", [], |r| r.get(0))?;
        Ok(IndexStats {
            file_count: file_count.max(0) as usize,
            page_count: page_count.max(0) as usize,
        })
    }
}

fn extract_fts_tokens(query: &str) -> Vec<String> {
    let folded = fold_for_search_tr(query);
    let mut tokens = Vec::new();
    let mut cur = String::new();
    for ch in folded.chars() {
        if ch.is_alphanumeric() {
            cur.push(ch);
        } else if !cur.is_empty() {
            tokens.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

fn clamp_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn build_snippet(text: &str, match_start: usize, match_end: usize, radius_chars: usize) -> String {
    let nfc = normalize_nfc(text);
    let start = clamp_char_boundary(&nfc, match_start);
    let end = clamp_char_boundary(&nfc, match_end).max(start);
    let before = &nfc[..start];
    let after = &nfc[end..];

    let before_chars: Vec<char> = before.chars().collect();
    let prefix_start = before_chars.len().saturating_sub(radius_chars);
    let prefix: String = before_chars[prefix_start..].iter().collect();

    let matched = &nfc[start..end];
    let suffix: String = after.chars().take(radius_chars).collect();

    let mut out = String::new();
    if prefix_start > 0 {
        out.push('…');
    }
    out.push_str(prefix.trim_start());
    out.push_str(matched);
    out.push_str(suffix.trim_end());
    if after.chars().count() > radius_chars {
        out.push('…');
    }
    out.replace(['\r', '\n'], " ")
}
