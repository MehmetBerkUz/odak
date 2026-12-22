use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use lopdf::{Dictionary, Object, ObjectId, Stream};
use moxcms::{
    ColorProfile, DataColorSpace, Layout, ProfileText, RenderingIntent, Transform8BitExecutor,
    TransformOptions,
};
use odak_core::{pdf_text_object, DocumentTransaction};
use serde::{Deserialize, Serialize};

use crate::error::OptimizePreflightError;

pub const DEFAULT_SRGB_FILENAME: &str = "sRGB.icc";
pub const DEFAULT_CMYK_FILENAME: &str = "CMYK_Coated.icc";

/// Yerel ICC renk profillerinin durumu (ön yüz bilgilendirme ve tanı için).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IccEnvironmentStatus {
    pub srgb_available: bool,
    pub cmyk_available: bool,
    pub srgb_path: Option<String>,
    pub cmyk_path: Option<String>,
    pub srgb_name: Option<String>,
    pub cmyk_name: Option<String>,
}

/// Baskı / standart dönüşümünde kullanılacak ICC işleme amacı (Rendering Intent).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ColorRenderingIntent {
    #[default]
    Perceptual,
    RelativeColorimetric,
    Saturation,
    AbsoluteColorimetric,
}

impl From<ColorRenderingIntent> for RenderingIntent {
    fn from(value: ColorRenderingIntent) -> Self {
        match value {
            ColorRenderingIntent::Perceptual => RenderingIntent::Perceptual,
            ColorRenderingIntent::RelativeColorimetric => RenderingIntent::RelativeColorimetric,
            ColorRenderingIntent::Saturation => RenderingIntent::Saturation,
            ColorRenderingIntent::AbsoluteColorimetric => RenderingIntent::AbsoluteColorimetric,
        }
    }
}

fn candidate_icc_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(env_dir) = std::env::var("ODAK_ICC_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            dirs.push(PathBuf::from(trimmed));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            dirs.push(parent.join("resources").join("icc"));
            dirs.push(parent.join("icc"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("resources").join("icc"));
        dirs.push(cwd.join("..").join("resources").join("icc"));
        dirs.push(cwd.join("..").join("..").join("resources").join("icc"));
    }
    dirs.push(PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../resources/icc"
    )));
    dirs
}

/// Belirtilen ICC dosya adını paketlenmiş veya çalışma dizinlerindeki yollardan bulur.
pub fn locate_icc_profile(filename: &str) -> Option<PathBuf> {
    for dir in candidate_icc_dirs() {
        let candidate = dir.join(filename);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn extract_profile_name(profile: &ColorProfile, fallback: &str) -> String {
    let Some(desc) = &profile.description else {
        return fallback.to_string();
    };
    let candidate = match desc {
        ProfileText::PlainString(s) => s.trim().to_string(),
        ProfileText::Description(d) => {
            if !d.unicode_string.trim().is_empty() {
                d.unicode_string.trim().to_string()
            } else if !d.ascii_string.trim().is_empty() {
                d.ascii_string.trim().to_string()
            } else {
                d.mac_string.trim().to_string()
            }
        }
        ProfileText::Localizable(items) => items
            .first()
            .map(|item| item.value.trim().to_string())
            .unwrap_or_default(),
    };
    if candidate.is_empty() {
        fallback.to_string()
    } else {
        candidate
    }
}

/// İsteğe bağlı özel profil yolu veya paketlenmiş varsayılan dosya adından ICC baytlarını yükler.
pub fn load_icc_bytes(
    custom_path: Option<&Path>,
    default_filename: &str,
) -> Result<(Vec<u8>, PathBuf), OptimizePreflightError> {
    let resolved = match custom_path {
        Some(path) => {
            if !path.is_file() {
                return Err(OptimizePreflightError::Icc(format!(
                    "Özel ICC profili bulunamadı: {}",
                    path.display()
                )));
            }
            path.to_path_buf()
        }
        None => locate_icc_profile(default_filename).ok_or_else(|| {
            OptimizePreflightError::Icc(format!(
                "Paketlenmiş ICC profili bulunamadı: {default_filename}"
            ))
        })?,
    };
    let bytes = std::fs::read(&resolved)?;
    Ok((bytes, resolved))
}

/// Paketlenmiş sRGB ve Coated CMYK ICC profillerinin kullanılabilirlik durumunu döndürür.
pub fn get_icc_environment_status() -> IccEnvironmentStatus {
    let srgb_path = locate_icc_profile(DEFAULT_SRGB_FILENAME);
    let cmyk_path = locate_icc_profile(DEFAULT_CMYK_FILENAME);

    let srgb_name = srgb_path.as_ref().and_then(|p| {
        std::fs::read(p)
            .ok()
            .and_then(|bytes| ColorProfile::new_from_slice(&bytes).ok())
            .map(|prof| extract_profile_name(&prof, "sRGB IEC61966-2.1"))
    });
    let cmyk_name = cmyk_path.as_ref().and_then(|p| {
        std::fs::read(p)
            .ok()
            .and_then(|bytes| ColorProfile::new_from_slice(&bytes).ok())
            .map(|prof| extract_profile_name(&prof, "ISO Coated CMYK"))
    });

    IccEnvironmentStatus {
        srgb_available: srgb_path.is_some() && srgb_name.is_some(),
        cmyk_available: cmyk_path.is_some() && cmyk_name.is_some(),
        srgb_path: srgb_path.map(|p| p.to_string_lossy().into_owned()),
        cmyk_path: cmyk_path.map(|p| p.to_string_lossy().into_owned()),
        srgb_name,
        cmyk_name,
    }
}

/// `moxcms` tabanlı çevrimdışı sRGB -> CMYK ICC renk dönüştürücüsü.
pub struct RgbToCmykConverter {
    srgb_bytes: Vec<u8>,
    cmyk_bytes: Vec<u8>,
    cmyk_name: String,
    transform: Arc<Transform8BitExecutor>,
}

impl RgbToCmykConverter {
    /// Paketlenmiş veya özel ICC profilleriyle dönüştürücüyü oluşturur.
    pub fn new(
        custom_srgb: Option<&Path>,
        custom_cmyk: Option<&Path>,
        intent: ColorRenderingIntent,
    ) -> Result<Self, OptimizePreflightError> {
        let (srgb_bytes, _) = load_icc_bytes(custom_srgb, DEFAULT_SRGB_FILENAME)?;
        let (cmyk_bytes, _) = load_icc_bytes(custom_cmyk, DEFAULT_CMYK_FILENAME)?;

        let srgb_profile = ColorProfile::new_from_slice(&srgb_bytes).map_err(|e| {
            OptimizePreflightError::Icc(format!("sRGB ICC profili ayrıştırılamadı: {e:?}"))
        })?;
        if srgb_profile.color_space != DataColorSpace::Rgb {
            return Err(OptimizePreflightError::Icc(
                "Kaynak ICC profili RGB renk uzayında olmalıdır.".into(),
            ));
        }

        let cmyk_profile = ColorProfile::new_from_slice(&cmyk_bytes).map_err(|e| {
            OptimizePreflightError::Icc(format!("CMYK ICC profili ayrıştırılamadı: {e:?}"))
        })?;
        if cmyk_profile.color_space != DataColorSpace::Cmyk {
            return Err(OptimizePreflightError::Icc(
                "Hedef ICC profili CMYK renk uzayında olmalıdır.".into(),
            ));
        }

        let cmyk_name = extract_profile_name(&cmyk_profile, "FOGRA39 CMYK Coated");
        let options = TransformOptions {
            rendering_intent: intent.into(),
            ..TransformOptions::default()
        };

        // moxcms 0.8 belgelemesine göre 8-bit CMYK düzeni 4 bayt/piksel olan Layout::Rgba kullanır.
        let transform = srgb_profile
            .create_transform_8bit(Layout::Rgb, &cmyk_profile, Layout::Rgba, options)
            .map_err(|e| {
                OptimizePreflightError::Icc(format!(
                    "sRGB -> CMYK dönüşüm tablosu oluşturulamadı: {e:?}"
                ))
            })?;

        Ok(Self {
            srgb_bytes,
            cmyk_bytes,
            cmyk_name,
            transform,
        })
    }

    pub fn srgb_profile_bytes(&self) -> &[u8] {
        &self.srgb_bytes
    }

    pub fn cmyk_profile_bytes(&self) -> &[u8] {
        &self.cmyk_bytes
    }

    pub fn cmyk_profile_name(&self) -> &str {
        &self.cmyk_name
    }

    /// Tek bir 8-bit RGB pikselini `[C, M, Y, K]` (0..=255) dizisine çevirir.
    pub fn rgb8_to_cmyk8(&self, rgb: [u8; 3]) -> Result<[u8; 4], OptimizePreflightError> {
        let mut dst = [0u8; 4];
        self.transform
            .transform(&rgb, &mut dst)
            .map_err(|e| OptimizePreflightError::Icc(format!("ICC piksel dönüşüm hatası: {e:?}")))?;
        Ok(dst)
    }

    /// 3 kanallı RGB8 tamponunu 4 kanallı CMYK8 tamponuna dönüştürür.
    pub fn rgb8_slice_to_cmyk8(&self, src_rgb: &[u8]) -> Result<Vec<u8>, OptimizePreflightError> {
        if !src_rgb.len().is_multiple_of(3) {
            return Err(OptimizePreflightError::Icc(
                "RGB piksel tampon uzunluğu 3'ün katı olmalıdır.".into(),
            ));
        }
        let pixel_count = src_rgb.len() / 3;
        let mut dst = vec![0u8; pixel_count * 4];
        self.transform.transform(src_rgb, &mut dst).map_err(|e| {
            OptimizePreflightError::Icc(format!("ICC görsel dönüşüm hatası: {e:?}"))
        })?;
        Ok(dst)
    }

    /// PDF içerik akışındaki `0..1` RGB rengini `0..1` CMYK değerine çevirir.
    /// Saf nötr gri değerlerinde baskı netliği için doğrudan siyah kanala (`K`) eşler.
    pub fn rgb_f32_to_cmyk_f32(
        &self,
        r: f32,
        g: f32,
        b: f32,
    ) -> Result<[f32; 4], OptimizePreflightError> {
        let rc = r.clamp(0.0, 1.0);
        let gc = g.clamp(0.0, 1.0);
        let bc = b.clamp(0.0, 1.0);
        if (rc - gc).abs() < 1e-4 && (gc - bc).abs() < 1e-4 {
            return Ok(Self::gray_f32_to_cmyk_f32(rc));
        }
        let cmyk8 = self.rgb8_to_cmyk8([
            (rc * 255.0).round() as u8,
            (gc * 255.0).round() as u8,
            (bc * 255.0).round() as u8,
        ])?;
        Ok([
            cmyk8[0] as f32 / 255.0,
            cmyk8[1] as f32 / 255.0,
            cmyk8[2] as f32 / 255.0,
            cmyk8[3] as f32 / 255.0,
        ])
    }

    /// PDF gri tonlamasını (`0.0 = siyah`, `1.0 = beyaz`) salt `K` mürekkebine çevirir.
    pub fn gray_f32_to_cmyk_f32(gray: f32) -> [f32; 4] {
        let k = (1.0 - gray.clamp(0.0, 1.0)).clamp(0.0, 1.0);
        [0.0, 0.0, 0.0, k]
    }
}

/// ICC profil baytlarını sıkıştırılmış PDF ICC akış nesnesi olarak gömer.
pub fn embed_icc_profile_stream_in_tx(
    tx: &mut DocumentTransaction<'_>,
    icc_bytes: &[u8],
    channels: i64,
    alternate_device_cs: &str,
) -> Result<ObjectId, OptimizePreflightError> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(icc_bytes)?;
    let compressed = encoder.finish()?;

    let mut dict = Dictionary::new();
    dict.set("N", Object::Integer(channels));
    dict.set(
        "Alternate",
        Object::Name(alternate_device_cs.as_bytes().to_vec()),
    );
    dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    Ok(tx.add_object(Stream::new(dict, compressed)))
}

/// Belge `/Catalog` köküne `/OutputIntents` ekler veya günceller.
#[allow(clippy::too_many_arguments)]
pub fn set_output_intent_in_tx(
    tx: &mut DocumentTransaction<'_>,
    subtype: &str,
    output_condition_id: &str,
    output_condition: &str,
    registry_name: &str,
    info: &str,
    icc_bytes: &[u8],
    channels: i64,
    alternate_device_cs: &str,
) -> Result<ObjectId, OptimizePreflightError> {
    let icc_id = embed_icc_profile_stream_in_tx(tx, icc_bytes, channels, alternate_device_cs)?;

    let mut intent = Dictionary::new();
    intent.set("Type", Object::Name(b"OutputIntent".to_vec()));
    intent.set("S", Object::Name(subtype.as_bytes().to_vec()));
    intent.set(
        "OutputConditionIdentifier",
        pdf_text_object(output_condition_id),
    );
    intent.set("OutputCondition", pdf_text_object(output_condition));
    intent.set("RegistryName", pdf_text_object(registry_name));
    intent.set("Info", pdf_text_object(info));
    intent.set("DestOutputProfile", Object::Reference(icc_id));
    let intent_id = tx.add_object(intent);

    let root_id = tx
        .doc()
        .trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())
        .map_err(OptimizePreflightError::Lopdf)?;

    let root_obj = tx.get_object_mut(root_id)?;
    let catalog = root_obj
        .as_dict_mut()
        .map_err(OptimizePreflightError::Lopdf)?;
    catalog.set(
        "OutputIntents",
        Object::Array(vec![Object::Reference(intent_id)]),
    );

    Ok(intent_id)
}
