# OdakPDF

**OdakPDF**, kişisel kullanım için geliştirilmiş, **%100 çevrimdışı ve yerel** çalışan, tam **Türkçe kullanıcı arayüzlü** (UTF-8, `i↔İ` / `ı↔I` duyarlı) masaüstü PDF görüntüleme ve düzenleme uygulamasıdır.

- **Sıfır Bulut / Sıfır Ağ Erişimi:** Uygulama `connect-src 'none'` CSP güvenlik politikasıyla çalışır. `Cargo.lock` içinde hiçbir HTTP istemcisi, güncelleme veya telemetri paketi bulunmaz.
- **Kişisel Kullanım Tasarımı:** Kullanıcı hesabı, giriş ekranı, lisans anahtarı veya sunucu gereksinimi yoktur.
- **Sürüm:** `0.1.0` (`Tauri v2` + `React 19` + `TypeScript` + `Rust` çalışma alanı)

---

## Temel Özellikler

1. **Görüntüleme, Okuma ve Gezinme (`odak-core`, `odak-render`, `odak-tr-locale`)**
   - Sekmeli çoklu belge, yatay/dikey bölünmüş görünüm, dikkat dağıtmayan Okuma Modu ve dinamik Yeniden Akış (Reflow) Modu.
   - Küçük resimler kenar çubuğu, iç içe Yer İmleri (`/Outlines`) düzenleyici, OCG grafik katman yöneticisi (görünürlük, kilit, birleştirme).
   - SQLite FTS5 tabanlı yerel klasör dizinleme; Türkçe `i↔İ` / `ı↔I` kurallarına duyarlı arama, tam sözcük ve düzenli ifade (regex) desteği.
   - Öncelikli PDFium çizim motoru ve yerleşik saf Rust `hayro` yedeği.

2. **İçerik ve Sayfa İçi Gerçek Düzenleme (`odak-fonts`, `odak-stream-editor`)**
   - Gerçek PDF içerik akışı üzerinde (`BT..ET`) otomatik satır sarmalı paragraf düzenleme (üstüne beyaz kutu kapatma yok).
   - `rustybuzz` (`TRK`) şekillendirme ve `Identity-H` TrueType alt-küme gömme ile tam Türkçe Unicode desteği.
   - Metin bloklarını bağlama/birleştirme (`FlowChain`), görsel ve vektör nesne manipülasyonu (taşı, boyutlandır, kırp, döndür, değiştir, hizala).
   - Toplu üstbilgi/altbilgi/sayfa numaraları, filigran/arka plan, köprüler ve gömülü ses/video/3B nesne desteği.

3. **Sayfa Yönetimi ve Organizasyon (`odak-pages`, `odak-platform-win`)**
   - Çok biçimli birleştirme, bölme (sayfa sayısı, MB boyutu, yer imi), sürükle-bırak düzenleme, döndürme, silme, ayıklama.
   - Yer imi ve köprü koruyarak sayfa değiştirme, boş veya yerel WIA/SANE tarayıcıdan sayfa ekleme.
   - Kenar boşluğu kırpma, A4/Letter tekdüze boyutlandırma ve tek/çoklu belge Bates numaralandırma.

4. **Açıklama, Ölçüm, Damga ve Çevrimdışı İnceleme (`odak-annot`)**
   - Vurgulama, alt/üst çizgi, metin ekleme/değiştirme işareti, yapışkan not, çağrı kutusu, serbest çizim ve geometrik şekiller.
   - Kalibreli ölçekli mesafe, çevre ve alan ölçümü.
   - Türkçe dinamik damgalar (*Onaylandı*, *Taslak*, *İncelendi* vb.), özel görsel damgalar ve gömülü dosya ekleri.
   - Yan yana belge karşılaştırma (metin + biçimlendirme + görsel fark), çevrimdışı XFDF içe/dışa aktarım ve yorum özeti raporu.

5. **Çift Yönlü Dönüştürme ve Çevrimdışı OCR (`odak-convert-ocr`)**
   - Yerel `PDF ↔ DOCX / XLSX / PPTX / HTML / Görsel` dönüştürme (isteğe bağlı yerel Windows Office COM köprüsü ile).
   - Paketli `tur.traineddata` ve `eng.traineddata` modelleriyle çevrimdışı Tesseract 5 (`tur+eng`) OCR ve eğrilik düzeltme.

6. **Sıkıştırma, Düzleştirme, PDF/A, PDF/X ve Ön Kontrol (`odak-optimize-preflight`)**
   - Görsel örnekleme düşürme, kullanılmayan font/akış temizliği, `/ObjStm` sıkıştırma ve geri alınabilir düzleştirme (flatten).
   - `moxcms` ICC renk motoruyla `RGB → CMYK` dönüşümü; `PDF/A-1b/2b/2u/3b` ve `PDF/X-1a/3/4` üretimi.
   - Türkçe Ön Kontrol (Preflight), otomatik düzeltme ve tek dosyalı çevrimdışı HTML raporu.

7. **Etkileşimli Formlar ve Veri Yönetimi (`odak-forms`)**
   - Metin alanı, onay kutusu, radyo düğmesi, açılır liste ve liste kutusu oluşturma ve statik form otomatik algılama.
   - Adım sınırlı korumalı çevrimdışı JavaScript hesaplama motoru, Türkçe sayı/tarih/T.C. Kimlik doğrulaması ve koşullu görünürlük.
   - UTF-8 güvenli `FDF`, `XFDF`, `XML`, `CSV` içe/dışa aktarma ve çoklu formu tek `.xlsx` veya `.csv` tabloda birleştirme.

8. **Çevrimdışı Sesli Okuma (TTS) ve PDF/UA Erişilebilirlik (`odak-accessibility`, `odak-platform-win`)**
   - Windows yerel `SAPI5` / `OneCore` (Linux'ta `espeak-ng` / `spd-say`) sesleriyle Türkçe ve İngilizce cümle bazlı okuma ve senkronize metin vurgulama.
   - `/StructTreeRoot` yapı etiketi ağacı düzenleyicisi, otomatik etiketleme, ISO 14289-1 (PDF/UA-1) uyumluluk denetleyicisi ve çevrimdışı HTML rapor dışa aktarma.

---

## Bilerek Kapsam Dışı Bırakılanlar

İstenen kapsam uyarınca uygulama aşağıdakileri **içermez**:
- Şifreleme, parola koruması, izin kısıtlamaları, kalıcı karartma/redaksiyon veya üstveri temizleme araçları.
- Elektronik/kriptografik dijital imza oluşturma veya imza alanı desteği (`/FT /Sig` hariç tutulur).
- Toplu otomasyon iş akışları (Action Wizard), yapay zeka asistanı, yapay zeka özetleme veya çeviri.
- Bulut senkronizasyonu, kullanıcı hesapları, lisanslama veya telemetri.

---

## Paketlenmiş Çevrimdışı Varlıklar (`resources/`)

| Klasör | İçerik | Amaç |
|---|---|---|
| `resources/fonts/` | 12 adet Liberation TrueType (`.ttf`) | Tam Türkçe glif desteği ve gömülü alt-kümeleme |
| `resources/icc/` | `sRGB.icc`, `CMYK_Coated.icc` | Çevrimdışı PDF/A ve PDF/X CMYK renk dönüşümü |
| `resources/tessdata/` | `tur.traineddata`, `eng.traineddata` | Çevrimdışı Türkçe + İngilizce Tesseract 5 OCR |

---

## Geliştirme ve Doğrulama Komutları

```bash
# Tüm ön yüz ve Rust testlerini kilitli bağımlılıklarla (--locked) çalıştır
npm run verify:all

# Ayrı ayrı çalıştırma
npm run typecheck
npm test -- --run
npm run build
cargo check --workspace --all-targets --locked
cargo test --workspace --locked
```

---

## Windows Paketleme (MSI, NSIS `.exe` ve Taşınabilir ZIP)

Windows x64 üzerinde tek komutla tüm dağıtım paketlerini üretmek için:

```powershell
# Standart kurulum (yerleşik saf Rust 'hayro' çizim motoru ile)
./scripts/package-windows.ps1

# İsteğe bağlı pdfium.dll dosyasını dahil ederek
./scripts/package-windows.ps1 -PdfiumDllPath "C:\yol\pdfium.dll"
```

Üretilen dosyalar `dist-release/` klasöründe oluşturulur:
- `OdakPDF_*.msi` — Türkçe WiX MSI kurucusu
- `OdakPDF_*_setup.exe` — Türkçe NSIS kullanıcı kurucusu (yönetici izni gerektirmez)
- `OdakPDF-Portable-win-x64.zip` — Kurulumsuz taşınabilir paket
- `SHA256SUMS.txt` — Tüm paketlerin SHA-256 doğrulama özetleri

Etiket (`v*`) gönderildiğinde veya manuel tetiklendiğinde [windows-release.yml](.github/workflows/windows-release.yml) iş akışı aynı çıktıları otomatik olarak üretir.
