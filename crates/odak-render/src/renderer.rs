use std::collections::{HashMap, VecDeque};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use hayro::hayro_interpret::{InterpreterSettings, TransformExt};
use hayro::hayro_syntax::Pdf;
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::peniko::ImageAlphaType;
use hayro::vello_cpu::{Pixmap, RenderContext};
use hayro::{render_into, RenderCache, RenderSettings};
use image::codecs::png::PngEncoder;
use image::{ColorType, ImageEncoder};
use lopdf::Document;
use pdfium_render::prelude::*;

use crate::error::RenderError;
use crate::ocg_filter::build_ocg_filtered_pdf_bytes;

static PDFIUM_SINGLETON: OnceLock<Option<Pdfium>> = OnceLock::new();

/// Etkin PDF rasterizasyon arka ucu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderBackendKind {
    Pdfium,
    Hayro,
}

impl RenderBackendKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pdfium => "PDFium",
            Self::Hayro => "Hayro",
        }
    }
}

/// Sayfa veya karo (tile) çizim isteği.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileRequest {
    pub page_number: u32,
    pub dpi: f32,
    /// İsteğe bağlı kırpma dikdörtgeni: `[x, y, width, height]` (piksel cinsinden).
    pub clip_px: Option<[u32; 4]>,
}

/// Düz RGBA8 piksel verisi taşıyan çizilmiş görüntü çıktısı.
#[derive(Debug, Clone)]
pub struct RenderedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl RenderedImage {
    pub fn to_png_bytes(&self) -> Result<Vec<u8>, RenderError> {
        let mut out = Vec::new();
        let encoder = PngEncoder::new(Cursor::new(&mut out));
        encoder
            .write_image(&self.rgba, self.width, self.height, ColorType::Rgba8.into())
            .map_err(|e| RenderError::ImageEncode(e.to_string()))?;
        Ok(out)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    doc_id: String,
    revision: u64,
    page_number: u32,
    dpi_tenths: u32,
    clip_px: Option<[u32; 4]>,
}

struct TileCacheInner {
    max_bytes: usize,
    total_bytes: usize,
    entries: HashMap<CacheKey, Vec<u8>>,
    lru: VecDeque<CacheKey>,
}

/// Bellek sınırlı LRU karo PNG önbelleği (varsayılan 128 MB).
pub struct TileCache {
    inner: Mutex<TileCacheInner>,
}

impl TileCache {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            inner: Mutex::new(TileCacheInner {
                max_bytes: max_bytes.max(1024 * 1024),
                total_bytes: 0,
                entries: HashMap::new(),
                lru: VecDeque::new(),
            }),
        }
    }

    fn get(&self, key: &CacheKey) -> Option<Vec<u8>> {
        let mut guard = self.inner.lock().ok()?;
        let data = guard.entries.get(key).cloned()?;
        if let Some(pos) = guard.lru.iter().position(|k| k == key) {
            guard.lru.remove(pos);
        }
        guard.lru.push_back(key.clone());
        Some(data)
    }

    fn insert(&self, key: CacheKey, png: Vec<u8>) {
        let Ok(mut guard) = self.inner.lock() else {
            return;
        };
        if png.len() > guard.max_bytes {
            return;
        }
        if let Some(old) = guard.entries.remove(&key) {
            guard.total_bytes = guard.total_bytes.saturating_sub(old.len());
            if let Some(pos) = guard.lru.iter().position(|k| k == &key) {
                guard.lru.remove(pos);
            }
        }
        while guard.total_bytes + png.len() > guard.max_bytes {
            let Some(evict_key) = guard.lru.pop_front() else {
                break;
            };
            if let Some(evicted) = guard.entries.remove(&evict_key) {
                guard.total_bytes = guard.total_bytes.saturating_sub(evicted.len());
            }
        }
        guard.total_bytes += png.len();
        guard.lru.push_back(key.clone());
        guard.entries.insert(key, png);
    }

    pub fn invalidate_document(&self, doc_id: &str) {
        let Ok(mut guard) = self.inner.lock() else {
            return;
        };
        let keys_to_remove: Vec<CacheKey> = guard
            .entries
            .keys()
            .filter(|k| k.doc_id == doc_id)
            .cloned()
            .collect();
        for k in keys_to_remove {
            if let Some(removed) = guard.entries.remove(&k) {
                guard.total_bytes = guard.total_bytes.saturating_sub(removed.len());
            }
            guard.lru.retain(|item| item != &k);
        }
    }
}

/// PDFium dinamik kütüphanesini öncelikli kullanan, bulunamadığında saf Rust `hayro` motoruna
/// kesintisiz geçen çok iş parçacıklı PDF çizim motoru.
pub struct PdfRenderEngine {
    cache: TileCache,
}

impl Default for PdfRenderEngine {
    fn default() -> Self {
        Self::new(128 * 1024 * 1024)
    }
}

impl PdfRenderEngine {
    pub fn new(cache_bytes: usize) -> Self {
        let _ = get_or_init_pdfium();
        Self {
            cache: TileCache::new(cache_bytes),
        }
    }

    pub fn active_backend(&self) -> RenderBackendKind {
        if get_or_init_pdfium().is_some() {
            RenderBackendKind::Pdfium
        } else {
            RenderBackendKind::Hayro
        }
    }

    pub fn invalidate_document(&self, doc_id: &str) {
        self.cache.invalidate_document(doc_id);
    }

    /// PDF baytlarından belirtilen sayfa veya piksel karosunu düz RGBA8 olarak çizer.
    pub fn render_page(
        &self,
        pdf_bytes: &[u8],
        req: &TileRequest,
    ) -> Result<RenderedImage, RenderError> {
        if req.page_number == 0 {
            return Err(RenderError::InvalidPage(req.page_number));
        }
        if !req.dpi.is_finite() || req.dpi <= 0.0 {
            return Err(RenderError::InvalidParams(format!(
                "Geçersiz DPI değeri: {}",
                req.dpi
            )));
        }

        if let Some(pdfium) = get_or_init_pdfium() {
            if let Ok(img) = render_with_pdfium(pdfium, pdf_bytes, req) {
                return Ok(img);
            }
        }

        render_with_hayro(pdf_bytes, req)
    }

    /// Belirtilen maksimum piksel genişliğine sığacak sayfa küçük resmi üretir.
    pub fn render_thumbnail(
        &self,
        pdf_bytes: &[u8],
        page_number: u32,
        max_width_px: u32,
    ) -> Result<RenderedImage, RenderError> {
        if page_number == 0 {
            return Err(RenderError::InvalidPage(page_number));
        }
        let target_w = max_width_px.max(16) as f32;
        let pdf = Pdf::new(pdf_bytes.to_vec())
            .map_err(|e| RenderError::PdfLoad(format!("{e:?}")))?;
        let page = pdf
            .pages()
            .get((page_number - 1) as usize)
            .ok_or(RenderError::InvalidPage(page_number))?;
        let (base_w_pt, _) = page.render_dimensions();
        let dpi = (target_w / base_w_pt.max(1.0)) * 72.0;
        self.render_page(
            pdf_bytes,
            &TileRequest {
                page_number,
                dpi: dpi.clamp(12.0, 144.0),
                clip_px: None,
            },
        )
    }

    /// Belgenin aktif OCG katman görünürlüğünü uygulayarak LRU önbellekli PNG baytları döndürür.
    pub fn render_page_png_cached(
        &self,
        doc_id: &str,
        revision: u64,
        doc: &Document,
        req: &TileRequest,
    ) -> Result<Vec<u8>, RenderError> {
        let key = CacheKey {
            doc_id: doc_id.to_string(),
            revision,
            page_number: req.page_number,
            dpi_tenths: (req.dpi * 10.0).round().max(1.0) as u32,
            clip_px: req.clip_px,
        };
        if let Some(cached) = self.cache.get(&key) {
            return Ok(cached);
        }

        let pdf_bytes = build_ocg_filtered_pdf_bytes(doc)?;
        let img = self.render_page(&pdf_bytes, req)?;
        let png = img.to_png_bytes()?;
        self.cache.insert(key, png.clone());
        Ok(png)
    }
}

fn get_or_init_pdfium() -> Option<&'static Pdfium> {
    PDFIUM_SINGLETON
        .get_or_init(|| {
            let mut candidates: Vec<PathBuf> = Vec::new();
            let lib_name = Pdfium::pdfium_platform_library_name();
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    candidates.push(dir.join(&lib_name));
                    candidates.push(dir.join("resources").join(&lib_name));
                }
            }
            candidates.push(PathBuf::from("resources").join(&lib_name));
            candidates.push(PathBuf::from(&lib_name));

            for path in candidates {
                if path.exists() {
                    if let Ok(bindings) = Pdfium::bind_to_library(&path) {
                        return Some(Pdfium::new(bindings));
                    }
                }
            }
            if let Ok(bindings) = Pdfium::bind_to_system_library() {
                return Some(Pdfium::new(bindings));
            }
            None
        })
        .as_ref()
}

fn render_with_pdfium(
    pdfium: &Pdfium,
    pdf_bytes: &[u8],
    req: &TileRequest,
) -> Result<RenderedImage, RenderError> {
    let document = pdfium
        .load_pdf_from_byte_slice(pdf_bytes, None)
        .map_err(|e| RenderError::PdfLoad(e.to_string()))?;
    let page_idx = (req.page_number - 1) as PdfPageIndex;
    let page = document
        .pages()
        .get(page_idx)
        .map_err(|_| RenderError::InvalidPage(req.page_number))?;

    let scale = req.dpi / 72.0;
    let full_w = (page.width().value * scale).round().max(1.0) as u32;
    let full_h = (page.height().value * scale).round().max(1.0) as u32;

    let config = PdfRenderConfig::new()
        .set_fixed_size(full_w as i32, full_h as i32)
        .set_clear_color(PdfColor::WHITE);

    let bitmap = page
        .render_with_config(&config)
        .map_err(|e| RenderError::PdfLoad(e.to_string()))?;
    let rgba_full = bitmap.as_rgba_bytes();

    if let Some([cx, cy, cw, ch]) = req.clip_px {
        return Ok(crop_rgba(&rgba_full, full_w, full_h, cx, cy, cw, ch));
    }

    Ok(RenderedImage {
        width: full_w,
        height: full_h,
        rgba: rgba_full,
    })
}

fn render_with_hayro(pdf_bytes: &[u8], req: &TileRequest) -> Result<RenderedImage, RenderError> {
    let pdf = Pdf::new(pdf_bytes.to_vec())
        .map_err(|e| RenderError::PdfLoad(format!("{e:?}")))?;
    let page = pdf
        .pages()
        .get((req.page_number - 1) as usize)
        .ok_or(RenderError::InvalidPage(req.page_number))?;

    let (base_w_pt, base_h_pt) = page.render_dimensions();
    let scale = req.dpi / 72.0;
    let full_w = (base_w_pt * scale).round().max(1.0) as u32;
    let full_h = (base_h_pt * scale).round().max(1.0) as u32;

    let (out_w, out_h, tx, ty) = if let Some([cx, cy, cw, ch]) = req.clip_px {
        if cx >= full_w || cy >= full_h || cw == 0 || ch == 0 {
            return Err(RenderError::InvalidParams(
                "Kırpma karosu sayfa sınırlarının dışında.".into(),
            ));
        }
        let clipped_w = cw.min(full_w - cx).min(u16::MAX as u32);
        let clipped_h = ch.min(full_h - cy).min(u16::MAX as u32);
        (clipped_w as u16, clipped_h as u16, -(cx as f64), -(cy as f64))
    } else {
        (
            full_w.min(u16::MAX as u32) as u16,
            full_h.min(u16::MAX as u32) as u16,
            0.0,
            0.0,
        )
    };

    let mut ctx = RenderContext::new(out_w, out_h);
    let transform = Affine::translate((tx, ty))
        * Affine::scale(scale as f64)
        * page.initial_transform(true).to_kurbo();

    let cache = RenderCache::new();
    let interpreter_settings = InterpreterSettings::default();
    let render_settings = RenderSettings::default();

    render_into(
        page,
        &cache,
        &interpreter_settings,
        &render_settings,
        &mut ctx,
        transform,
    );
    ctx.flush();

    let mut pixmap = Pixmap::new(ctx.width(), ctx.height());
    ctx.render_with(
        &mut pixmap,
        &mut hayro::vello_cpu::Resources::default(),
        hayro::vello_cpu::RasterizerSettings {
            target_init: hayro::vello_cpu::TargetInit::Clear(WHITE),
            ..Default::default()
        },
    );

    let rgba = pixmap.take_rgba8(ImageAlphaType::Alpha);
    Ok(RenderedImage {
        width: out_w as u32,
        height: out_h as u32,
        rgba,
    })
}

fn crop_rgba(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    cx: u32,
    cy: u32,
    cw: u32,
    ch: u32,
) -> RenderedImage {
    let clamped_x = cx.min(src_w.saturating_sub(1));
    let clamped_y = cy.min(src_h.saturating_sub(1));
    let out_w = cw.min(src_w.saturating_sub(clamped_x)).max(1);
    let out_h = ch.min(src_h.saturating_sub(clamped_y)).max(1);

    let mut dst = Vec::with_capacity((out_w * out_h * 4) as usize);
    let row_bytes = (out_w * 4) as usize;
    for row in 0..out_h {
        let start = (((clamped_y + row) * src_w + clamped_x) * 4) as usize;
        dst.extend_from_slice(&src[start..start + row_bytes]);
    }
    RenderedImage {
        width: out_w,
        height: out_h,
        rgba: dst,
    }
}
