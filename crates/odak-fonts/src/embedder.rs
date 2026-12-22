use std::collections::{BTreeMap, HashMap};
use std::io::Write;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use lopdf::{Dictionary, Object, ObjectId, Stream, StringFormat};
use odak_core::DocumentTransaction;
use subsetter::{subset, GlyphRemapper};
use ttf_parser::Face;

use crate::error::FontError;
use crate::registry::ResolvedFont;
use crate::shaper::ShapedLine;

/// PDF'e alt-kümelenerek gömülmüş `Type0 Identity-H` Unicode yazıtipinin tutamacı.
#[derive(Debug, Clone)]
pub struct EmbeddedFontHandle {
    pub font_obj_id: ObjectId,
    pub resource_name: String,
    pub gid_map: HashMap<u16, u16>,
    pub hmtx_widths_1000: HashMap<u16, i32>,
    pub units_per_em: u16,
    pub ascent_1000: i32,
    pub descent_1000: i32,
}

/// Şekillendirilmiş satırlarda kullanılan tüm benzersiz GID -> UTF-8 metin eşlemesini toplar.
pub fn collect_used_glyphs(lines: &[ShapedLine]) -> BTreeMap<u16, String> {
    let mut map = BTreeMap::new();
    for line in lines {
        for g in &line.glyphs {
            if !g.text_slice.is_empty() {
                map.entry(g.glyph_id)
                    .or_insert_with(|| g.text_slice.clone());
            } else {
                map.entry(g.glyph_id).or_default();
            }
        }
    }
    map
}

/// Kullanılan glifleri alt-kümeler ve ISO 32000 uyumlu `Type0` (`Identity-H` + `CIDFontType2` +
/// tam `/ToUnicode` CMap + `/W` genişlik dizisi) yazıtipi nesnelerini işlem içine gömer.
pub fn embed_subset_font_in_tx(
    tx: &mut DocumentTransaction<'_>,
    resolved: &ResolvedFont,
    used_glyphs_to_text: &BTreeMap<u16, String>,
    resource_name: String,
) -> Result<EmbeddedFontHandle, FontError> {
    let face = Face::parse(&resolved.ttf_bytes, resolved.face_index)
        .map_err(|e| FontError::ParseFailed(e.to_string()))?;
    let upem = face.units_per_em().max(1);
    let scale_1000 = |v: i32| -> i32 { ((v as f64 / upem as f64) * 1000.0).round() as i32 };

    let mut remapper = GlyphRemapper::new(); // GID 0 otomatik eklenir
    let mut gid_map = HashMap::new();
    gid_map.insert(0u16, 0u16);

    for &old_gid in used_glyphs_to_text.keys() {
        let new_gid = remapper.remap(old_gid);
        gid_map.insert(old_gid, new_gid);
    }

    let subset_ttf = subset(&resolved.ttf_bytes, resolved.face_index, &remapper)
        .map_err(|e| FontError::SubsetFailed(format!("{e:?}")))?;
    let uncompressed_len = subset_ttf.len() as i64;

    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(&subset_ttf)?;
    let compressed_ttf = encoder.finish()?;

    // 1. /FontFile2 akışı
    let mut ff2_dict = Dictionary::new();
    ff2_dict.set("Length1", Object::Integer(uncompressed_len));
    ff2_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    let ff2_id = tx.add_object(Stream::new(ff2_dict, compressed_ttf));

    // Belirlenebilir 6 harfli alt-küme ön eki
    let tag = make_subset_tag(used_glyphs_to_text, &resolved.postscript_name);
    let clean_ps: String = resolved
        .postscript_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let subset_name = format!(
        "{tag}+{}",
        if clean_ps.is_empty() {
            "OdakFont"
        } else {
            &clean_ps
        }
    );

    let bbox = face.global_bounding_box();
    let ascent = scale_1000(face.ascender() as i32);
    let descent = scale_1000(face.descender() as i32);
    let cap_height = face
        .capital_height()
        .map(|h| scale_1000(h as i32))
        .unwrap_or(ascent);

    // 2. /FontDescriptor
    let mut fd_dict = Dictionary::new();
    fd_dict.set("Type", Object::Name(b"FontDescriptor".to_vec()));
    fd_dict.set("FontName", Object::Name(subset_name.as_bytes().to_vec()));
    let mut flags = 32i64; // Nonsymbolic
    if resolved.italic {
        flags |= 64;
    }
    fd_dict.set("Flags", Object::Integer(flags));
    fd_dict.set(
        "FontBBox",
        Object::Array(vec![
            Object::Integer(scale_1000(bbox.x_min as i32) as i64),
            Object::Integer(scale_1000(bbox.y_min as i32) as i64),
            Object::Integer(scale_1000(bbox.x_max as i32) as i64),
            Object::Integer(scale_1000(bbox.y_max as i32) as i64),
        ]),
    );
    fd_dict.set(
        "ItalicAngle",
        Object::Real(face.italic_angle() as f64),
    );
    fd_dict.set("Ascent", Object::Integer(ascent as i64));
    fd_dict.set("Descent", Object::Integer(descent as i64));
    fd_dict.set("CapHeight", Object::Integer(cap_height as i64));
    fd_dict.set(
        "StemV",
        Object::Integer(if resolved.bold { 140 } else { 80 }),
    );
    fd_dict.set("FontFile2", Object::Reference(ff2_id));
    let fd_id = tx.add_object(fd_dict);

    // 3. /W genişlik dizisi ve GID->genişlik haritası
    let mut hmtx_widths_1000 = HashMap::new();
    let mut new_gid_widths: BTreeMap<u16, i32> = BTreeMap::new();
    for (&old_gid, &new_gid) in &gid_map {
        let adv = face
            .glyph_hor_advance(ttf_parser::GlyphId(old_gid))
            .unwrap_or(upem / 2) as i32;
        let w1000 = scale_1000(adv);
        hmtx_widths_1000.insert(old_gid, w1000);
        new_gid_widths.insert(new_gid, w1000);
    }

    let mut w_array = Vec::new();
    for (new_gid, w1000) in &new_gid_widths {
        w_array.push(Object::Integer(*new_gid as i64));
        w_array.push(Object::Array(vec![Object::Integer(*w1000 as i64)]));
    }

    // 4. /CIDFontType2
    let mut cid_sys = Dictionary::new();
    cid_sys.set(
        "Registry",
        Object::String(b"Adobe".to_vec(), StringFormat::Literal),
    );
    cid_sys.set(
        "Ordering",
        Object::String(b"Identity".to_vec(), StringFormat::Literal),
    );
    cid_sys.set("Supplement", Object::Integer(0));

    let mut cid_dict = Dictionary::new();
    cid_dict.set("Type", Object::Name(b"Font".to_vec()));
    cid_dict.set("Subtype", Object::Name(b"CIDFontType2".to_vec()));
    cid_dict.set("BaseFont", Object::Name(subset_name.as_bytes().to_vec()));
    cid_dict.set("CIDSystemInfo", Object::Dictionary(cid_sys));
    cid_dict.set("FontDescriptor", Object::Reference(fd_id));
    cid_dict.set("CIDToGIDMap", Object::Name(b"Identity".to_vec()));
    cid_dict.set("DW", Object::Integer(1000));
    cid_dict.set("W", Object::Array(w_array));
    let cid_id = tx.add_object(cid_dict);

    // 5. /ToUnicode CMap akışı
    let mut bfchar_entries: BTreeMap<u16, String> = BTreeMap::new();
    for (&old_gid, txt) in used_glyphs_to_text {
        if txt.is_empty() {
            continue;
        }
        if let Some(&new_gid) = gid_map.get(&old_gid) {
            bfchar_entries.insert(new_gid, txt.clone());
        }
    }
    let cmap_bytes = build_tounicode_cmap(&bfchar_entries);
    let mut cmap_enc = ZlibEncoder::new(Vec::new(), Compression::best());
    cmap_enc.write_all(&cmap_bytes)?;
    let cmap_compressed = cmap_enc.finish()?;
    let mut cmap_dict = Dictionary::new();
    cmap_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    let cmap_id = tx.add_object(Stream::new(cmap_dict, cmap_compressed));

    // 6. /Type0 üst yazıtipi sözlüğü
    let mut type0_dict = Dictionary::new();
    type0_dict.set("Type", Object::Name(b"Font".to_vec()));
    type0_dict.set("Subtype", Object::Name(b"Type0".to_vec()));
    type0_dict.set("BaseFont", Object::Name(subset_name.as_bytes().to_vec()));
    type0_dict.set("Encoding", Object::Name(b"Identity-H".to_vec()));
    type0_dict.set(
        "DescendantFonts",
        Object::Array(vec![Object::Reference(cid_id)]),
    );
    type0_dict.set("ToUnicode", Object::Reference(cmap_id));
    let font_obj_id = tx.add_object(type0_dict);

    Ok(EmbeddedFontHandle {
        font_obj_id,
        resource_name,
        gid_map,
        hmtx_widths_1000,
        units_per_em: upem,
        ascent_1000: ascent,
        descent_1000: descent,
    })
}

/// Şekillendirilmiş satırı alt-kümelenmiş `Identity-H` 2-bayt GID kodlarıyla `TJ` dizisine dönüştürür
/// ve HarfBuzz kerning farklarını 1/1000 em ayarlaması olarak korur.
pub fn encode_shaped_line_to_tj(line: &ShapedLine, handle: &EmbeddedFontHandle) -> Object {
    let mut items: Vec<Object> = Vec::new();
    let mut cur_bytes: Vec<u8> = Vec::new();
    let upem = handle.units_per_em.max(1) as f64;

    for glyph in &line.glyphs {
        let new_gid = handle.gid_map.get(&glyph.glyph_id).copied().unwrap_or(0);
        cur_bytes.extend_from_slice(&new_gid.to_be_bytes());

        let hmtx_w = handle
            .hmtx_widths_1000
            .get(&glyph.glyph_id)
            .copied()
            .unwrap_or(0);
        let shaped_w = ((glyph.x_advance_units as f64 / upem) * 1000.0).round() as i32;
        let kerning_adj = hmtx_w - shaped_w;
        if kerning_adj.abs() >= 2 {
            items.push(Object::String(
                std::mem::take(&mut cur_bytes),
                StringFormat::Hexadecimal,
            ));
            items.push(Object::Integer(kerning_adj as i64));
        }
    }

    if !cur_bytes.is_empty() {
        items.push(Object::String(cur_bytes, StringFormat::Hexadecimal));
    }
    if items.is_empty() {
        items.push(Object::String(Vec::new(), StringFormat::Hexadecimal));
    }

    Object::Array(items)
}

fn build_tounicode_cmap(entries: &BTreeMap<u16, String>) -> Vec<u8> {
    let mut out = String::from(
        "/CIDInit /ProcSet findresource begin\n\
         12 dict begin\n\
         begincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n\
         /CMapType 2 def\n\
         1 begincodespacerange\n\
         <0000> <FFFF>\n\
         endcodespacerange\n",
    );

    let items: Vec<(&u16, &String)> = entries.iter().collect();
    for chunk in items.chunks(100) {
        out.push_str(&format!("{} beginbfchar\n", chunk.len()));
        for (&gid, txt) in chunk {
            let mut utf16_hex = String::new();
            for unit in txt.encode_utf16() {
                utf16_hex.push_str(&format!("{unit:04X}"));
            }
            if !utf16_hex.is_empty() {
                out.push_str(&format!("<{gid:04X}> <{utf16_hex}>\n"));
            }
        }
        out.push_str("endbfchar\n");
    }

    out.push_str(
        "endcmap\n\
         CMapName currentdict /CMap defineresource pop\n\
         end\n\
         end\n",
    );
    out.into_bytes()
}

fn make_subset_tag(used: &BTreeMap<u16, String>, ps_name: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for (&k, v) in used {
        hash ^= k as u64;
        hash = hash.wrapping_mul(0x100000001b3);
        for b in v.as_bytes() {
            hash ^= *b as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    for b in ps_name.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }

    let mut tag = String::with_capacity(6);
    for i in 0..6 {
        let idx = ((hash >> (i * 5)) % 26) as u8;
        tag.push((b'A' + idx) as char);
    }
    tag
}
