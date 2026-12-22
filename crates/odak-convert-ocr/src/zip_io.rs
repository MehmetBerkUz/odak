use std::collections::HashMap;
use std::io::{Read, Write};

use chrono::{Datelike, Local, Timelike};
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use odak_tr_locale::normalize_nfc;

use crate::error::ConvertOcrError;

/// Standart IEEE 802.3 CRC-32 sağlama toplamı (`0xEDB88320`).
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320u32 & mask);
        }
    }
    !crc
}

fn normalize_zip_path(name: &str) -> String {
    let s = name.replace('\\', "/");
    s.trim_start_matches("./").trim_start_matches('/').to_string()
}

fn dos_datetime_now() -> (u16, u16) {
    let now = Local::now();
    let year = (now.year().clamp(1980, 2107) - 1980) as u16;
    let month = now.month() as u16;
    let day = now.day() as u16;
    let date = (year << 9) | (month << 5) | day;

    let hour = now.hour() as u16;
    let min = now.minute() as u16;
    let sec2 = (now.second() / 2) as u16;
    let time = (hour << 11) | (min << 5) | sec2;
    (time, date)
}

struct ZipWriteEntry {
    name_bytes: Vec<u8>,
    method: u16,
    crc32: u32,
    uncompressed_size: u32,
    compressed_data: Vec<u8>,
    dos_time: u16,
    dos_date: u16,
}

/// Saf Rust UTF-8 ZIP (OOXML DOCX/XLSX/PPTX) yazıcısı.
pub struct ZipWriter {
    entries: Vec<ZipWriteEntry>,
}

impl Default for ZipWriter {
    fn default() -> Self {
        Self::new()
    }
}

impl ZipWriter {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    pub fn add_stored(&mut self, name: &str, data: &[u8]) -> Result<(), ConvertOcrError> {
        let norm = normalize_zip_path(name);
        if norm.len() > u16::MAX as usize {
            return Err(ConvertOcrError::InvalidArchive(
                "ZIP girdi adı çok uzun.".into(),
            ));
        }
        let uncomp_len = u32::try_from(data.len()).map_err(|_| {
            ConvertOcrError::InvalidArchive("Girdi boyutu 4 GB ZIP sınırını aşıyor.".into())
        })?;
        let (dos_time, dos_date) = dos_datetime_now();
        self.entries.push(ZipWriteEntry {
            name_bytes: norm.into_bytes(),
            method: 0,
            crc32: crc32(data),
            uncompressed_size: uncomp_len,
            compressed_data: data.to_vec(),
            dos_time,
            dos_date,
        });
        Ok(())
    }

    pub fn add_deflated(&mut self, name: &str, data: &[u8]) -> Result<(), ConvertOcrError> {
        let norm = normalize_zip_path(name);
        if norm.len() > u16::MAX as usize {
            return Err(ConvertOcrError::InvalidArchive(
                "ZIP girdi adı çok uzun.".into(),
            ));
        }
        let uncomp_len = u32::try_from(data.len()).map_err(|_| {
            ConvertOcrError::InvalidArchive("Girdi boyutu 4 GB ZIP sınırını aşıyor.".into())
        })?;
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(data)?;
        let compressed = encoder.finish()?;
        let _ = u32::try_from(compressed.len()).map_err(|_| {
            ConvertOcrError::InvalidArchive("Sıkıştırılmış veri 4 GB sınırını aşıyor.".into())
        })?;
        let (dos_time, dos_date) = dos_datetime_now();
        self.entries.push(ZipWriteEntry {
            name_bytes: norm.into_bytes(),
            method: 8,
            crc32: crc32(data),
            uncompressed_size: uncomp_len,
            compressed_data: compressed,
            dos_time,
            dos_date,
        });
        Ok(())
    }

    pub fn add_utf8_text(&mut self, name: &str, text: &str) -> Result<(), ConvertOcrError> {
        self.add_deflated(name, text.as_bytes())
    }

    pub fn finish(self) -> Result<Vec<u8>, ConvertOcrError> {
        let mut out = Vec::with_capacity(self.entries.len() * 512 + 256);
        let mut cd_records: Vec<(u32, usize)> = Vec::with_capacity(self.entries.len());

        for (idx, entry) in self.entries.iter().enumerate() {
            let local_offset = u32::try_from(out.len()).map_err(|_| {
                ConvertOcrError::InvalidArchive("ZIP toplam boyutu 4 GB sınırını aşıyor.".into())
            })?;
            let comp_len = entry.compressed_data.len() as u32;
            let name_len = entry.name_bytes.len() as u16;
            // Bayrak bit 11 (0x0800): UTF-8 dosya adı ve açıklama
            let flags: u16 = 0x0800;

            out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes()); // version needed
            out.extend_from_slice(&flags.to_le_bytes());
            out.extend_from_slice(&entry.method.to_le_bytes());
            out.extend_from_slice(&entry.dos_time.to_le_bytes());
            out.extend_from_slice(&entry.dos_date.to_le_bytes());
            out.extend_from_slice(&entry.crc32.to_le_bytes());
            out.extend_from_slice(&comp_len.to_le_bytes());
            out.extend_from_slice(&entry.uncompressed_size.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // extra len
            out.extend_from_slice(&entry.name_bytes);
            out.extend_from_slice(&entry.compressed_data);

            cd_records.push((local_offset, idx));
        }

        let cd_offset = u32::try_from(out.len()).map_err(|_| {
            ConvertOcrError::InvalidArchive("ZIP merkezi dizin konumu 4 GB sınırını aşıyor.".into())
        })?;
        let cd_start = out.len();

        for (local_offset, idx) in cd_records {
            let entry = &self.entries[idx];
            let comp_len = entry.compressed_data.len() as u32;
            let name_len = entry.name_bytes.len() as u16;
            let flags: u16 = 0x0800;

            out.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes()); // version made by
            out.extend_from_slice(&20u16.to_le_bytes()); // version needed
            out.extend_from_slice(&flags.to_le_bytes());
            out.extend_from_slice(&entry.method.to_le_bytes());
            out.extend_from_slice(&entry.dos_time.to_le_bytes());
            out.extend_from_slice(&entry.dos_date.to_le_bytes());
            out.extend_from_slice(&entry.crc32.to_le_bytes());
            out.extend_from_slice(&comp_len.to_le_bytes());
            out.extend_from_slice(&entry.uncompressed_size.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // extra len
            out.extend_from_slice(&0u16.to_le_bytes()); // comment len
            out.extend_from_slice(&0u16.to_le_bytes()); // disk number
            out.extend_from_slice(&0u16.to_le_bytes()); // internal attr
            out.extend_from_slice(&0u32.to_le_bytes()); // external attr
            out.extend_from_slice(&local_offset.to_le_bytes());
            out.extend_from_slice(&entry.name_bytes);
        }

        let cd_size = (out.len() - cd_start) as u32;
        let entry_count = u16::try_from(self.entries.len()).map_err(|_| {
            ConvertOcrError::InvalidArchive("ZIP girdi sayısı 65535 sınırını aşıyor.".into())
        })?;

        out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // disk
        out.extend_from_slice(&0u16.to_le_bytes()); // cd disk
        out.extend_from_slice(&entry_count.to_le_bytes());
        out.extend_from_slice(&entry_count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // comment len
        Ok(out)
    }
}

#[derive(Debug, Clone)]
struct ZipCdEntry {
    name: String,
    method: u16,
    expected_crc32: u32,
    comp_size: usize,
    uncomp_size: usize,
    local_offset: usize,
}

/// Saf Rust ZIP okuyucusu (Veri tanımlayıcılı / bit-3 Office ZIP'lerini tam destekler).
pub struct ZipArchive {
    raw: Vec<u8>,
    entries: HashMap<String, ZipCdEntry>,
    lower_lookup: HashMap<String, String>,
    ordered_names: Vec<String>,
}

fn read_u16_le(buf: &[u8], off: usize) -> Result<u16, ConvertOcrError> {
    let slice = buf
        .get(off..off + 2)
        .ok_or_else(|| ConvertOcrError::InvalidArchive("Beklenmeyen ZIP dosya sonu.".into()))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(buf: &[u8], off: usize) -> Result<u32, ConvertOcrError> {
    let slice = buf
        .get(off..off + 4)
        .ok_or_else(|| ConvertOcrError::InvalidArchive("Beklenmeyen ZIP dosya sonu.".into()))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

impl ZipArchive {
    pub fn from_bytes(raw_bytes: &[u8]) -> Result<Self, ConvertOcrError> {
        if raw_bytes.len() < 22 {
            return Err(ConvertOcrError::InvalidArchive(
                "ZIP arşivi geçersiz veya çok kısa.".into(),
            ));
        }

        let search_start = raw_bytes.len().saturating_sub(65_557);
        let mut eocd_pos = None;
        let mut pos = raw_bytes.len() - 22;
        loop {
            if raw_bytes[pos..pos + 4] == [0x50, 0x4B, 0x05, 0x06] {
                let comment_len = u16::from_le_bytes([raw_bytes[pos + 20], raw_bytes[pos + 21]]) as usize;
                if pos + 22 + comment_len == raw_bytes.len() {
                    eocd_pos = Some(pos);
                    break;
                }
            }
            if pos == search_start {
                break;
            }
            pos -= 1;
        }

        let eocd = eocd_pos.ok_or_else(|| {
            ConvertOcrError::InvalidArchive("ZIP EOCD (son kayıt) imzası bulunamadı.".into())
        })?;

        let total_entries = read_u16_le(raw_bytes, eocd + 10)?;
        let cd_size = read_u32_le(raw_bytes, eocd + 12)?;
        let cd_offset = read_u32_le(raw_bytes, eocd + 16)?;
        if total_entries == u16::MAX || cd_size == u32::MAX || cd_offset == u32::MAX {
            return Err(ConvertOcrError::InvalidArchive(
                "ZIP64 arşivleri bu sürümde desteklenmiyor.".into(),
            ));
        }

        let cd_start = cd_offset as usize;
        let cd_end = cd_start
            .checked_add(cd_size as usize)
            .ok_or_else(|| ConvertOcrError::InvalidArchive("Geçersiz ZIP merkezi dizini.".into()))?;
        if cd_end > eocd {
            return Err(ConvertOcrError::InvalidArchive(
                "ZIP merkezi dizin sınırları dosya dışına taşıyor.".into(),
            ));
        }

        let mut entries = HashMap::new();
        let mut lower_lookup = HashMap::new();
        let mut ordered_names = Vec::new();
        let mut cur = cd_start;

        for _ in 0..total_entries {
            if cur + 46 > cd_end {
                return Err(ConvertOcrError::InvalidArchive(
                    "Bozuk ZIP merkezi dizin başlığı.".into(),
                ));
            }
            let sig = read_u32_le(raw_bytes, cur)?;
            if sig != 0x0201_4B50 {
                return Err(ConvertOcrError::InvalidArchive(
                    "ZIP merkezi dizin imzası hatalı.".into(),
                ));
            }
            let method = read_u16_le(raw_bytes, cur + 10)?;
            let expected_crc32 = read_u32_le(raw_bytes, cur + 16)?;
            let comp_size = read_u32_le(raw_bytes, cur + 20)? as usize;
            let uncomp_size = read_u32_le(raw_bytes, cur + 24)? as usize;
            let name_len = read_u16_le(raw_bytes, cur + 28)? as usize;
            let extra_len = read_u16_le(raw_bytes, cur + 30)? as usize;
            let comment_len = read_u16_le(raw_bytes, cur + 32)? as usize;
            let local_offset = read_u32_le(raw_bytes, cur + 42)? as usize;

            let name_start = cur + 46;
            let name_end = name_start + name_len;
            if name_end + extra_len + comment_len > cd_end {
                return Err(ConvertOcrError::InvalidArchive(
                    "ZIP girdi dosya adı sınırları taşırıyor.".into(),
                ));
            }
            let raw_name = String::from_utf8_lossy(&raw_bytes[name_start..name_end]);
            let norm_name = normalize_zip_path(&raw_name);

            if !norm_name.is_empty() && !norm_name.ends_with('/') {
                lower_lookup.insert(norm_name.to_ascii_lowercase(), norm_name.clone());
                ordered_names.push(norm_name.clone());
                entries.insert(
                    norm_name.clone(),
                    ZipCdEntry {
                        name: norm_name,
                        method,
                        expected_crc32,
                        comp_size,
                        uncomp_size,
                        local_offset,
                    },
                );
            }

            cur = name_end + extra_len + comment_len;
        }

        Ok(Self {
            raw: raw_bytes.to_vec(),
            entries,
            lower_lookup,
            ordered_names,
        })
    }

    pub fn list_names(&self) -> &[String] {
        &self.ordered_names
    }

    pub fn contains(&self, name: &str) -> bool {
        let norm = normalize_zip_path(name);
        self.entries.contains_key(&norm)
            || self.lower_lookup.contains_key(&norm.to_ascii_lowercase())
    }

    pub fn get_bytes(&self, name: &str) -> Result<Vec<u8>, ConvertOcrError> {
        let norm = normalize_zip_path(name);
        let entry = self
            .entries
            .get(&norm)
            .or_else(|| {
                self.lower_lookup
                    .get(&norm.to_ascii_lowercase())
                    .and_then(|canon| self.entries.get(canon))
            })
            .ok_or_else(|| {
                ConvertOcrError::InvalidArchive(format!(
                    "Arşivde beklenen dosya bulunamadı: {norm}"
                ))
            })?;

        let off = entry.local_offset;
        if off + 30 > self.raw.len() || read_u32_le(&self.raw, off)? != 0x0403_4B50 {
            return Err(ConvertOcrError::InvalidArchive(format!(
                "Yerel dosya başlığı bozuk: {}",
                entry.name
            )));
        }
        let lfh_name_len = read_u16_le(&self.raw, off + 26)? as usize;
        let lfh_extra_len = read_u16_le(&self.raw, off + 28)? as usize;
        let data_start = off + 30 + lfh_name_len + lfh_extra_len;
        let data_end = data_start
            .checked_add(entry.comp_size)
            .ok_or_else(|| ConvertOcrError::InvalidArchive("Girdi konumu taşması.".into()))?;
        if data_end > self.raw.len() {
            return Err(ConvertOcrError::InvalidArchive(format!(
                "Sıkıştırılmış veri kesilmiş: {}",
                entry.name
            )));
        }
        let payload = &self.raw[data_start..data_end];

        let out = match entry.method {
            0 => payload.to_vec(),
            8 => {
                let mut decoder = DeflateDecoder::new(payload);
                let mut buf = Vec::with_capacity(entry.uncomp_size);
                decoder.read_to_end(&mut buf)?;
                buf
            }
            other => {
                return Err(ConvertOcrError::InvalidArchive(format!(
                    "Desteklenmeyen ZIP sıkıştırma yöntemi ({other}): {}",
                    entry.name
                )));
            }
        };

        let actual_crc = crc32(&out);
        if actual_crc != entry.expected_crc32 {
            return Err(ConvertOcrError::InvalidArchive(format!(
                "CRC-32 sağlama toplamı uyuşmuyor: {}",
                entry.name
            )));
        }

        Ok(out)
    }

    pub fn get_utf8(&self, name: &str) -> Result<String, ConvertOcrError> {
        let bytes = self.get_bytes(name)?;
        let s = String::from_utf8(bytes).map_err(|_| {
            ConvertOcrError::InvalidArchive(format!(
                "Dosya geçerli UTF-8 kodlamasında değil: {name}"
            ))
        })?;
        let stripped = s.strip_prefix('\u{FEFF}').unwrap_or(&s);
        Ok(normalize_nfc(stripped))
    }
}
