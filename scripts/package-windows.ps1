# OdakPDF — Windows Üretim Paketleme Betiği (MSI / NSIS / Taşınabilir ZIP)
# %100 çevrimdışı yerel dağıtım paketi oluşturur; çalışma zamanında hiçbir indirme yapmaz.
param(
    [switch]$SkipTests,
    [string]$PdfiumDllPath = "",
    [string]$OutputDir = "dist-release"
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

$RepoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $RepoRoot

try {
    Write-Host "=== OdakPDF Windows Paketleme Başlıyor ===" -ForegroundColor Cyan

    # 1. Çevrimdışı paketlenmiş varlıkların doğrulanması
    $FontFiles = @(Get-ChildItem -Path "resources/fonts" -Filter "*.ttf" -File -ErrorAction SilentlyContinue)
    if ($FontFiles.Count -lt 12) {
        throw "Eksik yazı tipi varlığı: resources/fonts altında en az 12 Liberation TTF dosyası bekleniyor (bulunan: $($FontFiles.Count))."
    }
    $RequiredAssets = @(
        "resources/icc/sRGB.icc",
        "resources/icc/CMYK_Coated.icc",
        "resources/tessdata/tur.traineddata",
        "resources/tessdata/eng.traineddata",
        "resources/MANIFEST.txt",
        "src-tauri/icons/icon.ico"
    )
    foreach ($asset in $RequiredAssets) {
        if (-not (Test-Path $asset -PathType Leaf)) {
            throw "Gerekli çevrimdışı varlık eksik: $asset"
        }
    }
    Write-Host "[OK] Tüm çevrimdışı varlıklar doğrulandı (12 TTF, 2 ICC, tur+eng tessdata)." -ForegroundColor Green

    # 2. İsteğe bağlı pdfium.dll kontrolü
    $ResolvedPdfium = ""
    if ($PdfiumDllPath -and (Test-Path $PdfiumDllPath -PathType Leaf)) {
        $ResolvedPdfium = (Resolve-Path $PdfiumDllPath).Path
    } elseif (Test-Path "resources/pdfium.dll" -PathType Leaf) {
        $ResolvedPdfium = (Resolve-Path "resources/pdfium.dll").Path
    }
    if ($ResolvedPdfium) {
        Write-Host "[OK] PDFium dinamik kütüphanesi bulundu: $ResolvedPdfium" -ForegroundColor Green
    } else {
        Write-Host "[BİLGİ] Harici pdfium.dll verilmedi; yerleşik saf Rust 'hayro' çizim motoru otomatik kullanılacaktır." -ForegroundColor Yellow
    }

    # 3. İsteğe bağlı test doğrulama adımı
    if (-not $SkipTests) {
        Write-Host "-> TypeScript, Vitest ve Rust (--locked) testleri çalıştırılıyor..." -ForegroundColor Cyan
        npm run typecheck
        if ($LASTEXITCODE -ne 0) { throw "npm run typecheck başarısız." }
        npm test -- --run
        if ($LASTEXITCODE -ne 0) { throw "npm test başarısız." }
        cargo test --workspace --locked
        if ($LASTEXITCODE -ne 0) { throw "cargo test --workspace --locked başarısız." }
    }

    # 4. Release derlemesi (Tauri CLI varsa MSI + NSIS kurucu üretir)
    $TauriOk = $false
    $CargoTauriCmd = Get-Command "cargo-tauri" -ErrorAction SilentlyContinue
    if ($null -ne $CargoTauriCmd) {
        Write-Host "-> Tauri CLI ile Windows MSI ve NSIS (.exe) kurucuları derleniyor..." -ForegroundColor Cyan
        cargo tauri build -- --locked
        if ($LASTEXITCODE -eq 0) {
            $TauriOk = $true
        } else {
            throw "cargo tauri build başarısız."
        }
    } else {
        Write-Host "[BİLGİ] cargo-tauri bulunamadı; doğrudan Release binary derleniyor..." -ForegroundColor Yellow
        npm run build
        if ($LASTEXITCODE -ne 0) { throw "npm run build başarısız." }
        cargo build --release -p odak-pdf-tauri --locked
        if ($LASTEXITCODE -ne 0) { throw "cargo build --release başarısız." }
    }

    # 5. Çıktı dizini ve Taşınabilir ZIP (Portable) paketi hazırlığı
    if (Test-Path $OutputDir) {
        Remove-Item -Path $OutputDir -Recurse -Force
    }
    New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null

    $PortableDir = Join-Path $OutputDir "OdakPDF-Portable-win-x64"
    New-Item -ItemType Directory -Path $PortableDir -Force | Out-Null

    $ReleaseDir = if (Test-Path "target/release/odak-pdf-tauri.exe" -PathType Leaf) {
        "target/release"
    } elseif (Test-Path "target/x86_64-pc-windows-msvc/release/odak-pdf-tauri.exe" -PathType Leaf) {
        "target/x86_64-pc-windows-msvc/release"
    } else {
        throw "Derlenmiş yürütülebilir dosya bulunamadı: target/release/odak-pdf-tauri.exe"
    }
    $ReleaseExe = Join-Path $ReleaseDir "odak-pdf-tauri.exe"
    Copy-Item -Path $ReleaseExe -Destination (Join-Path $PortableDir "OdakPDF.exe") -Force
    Copy-Item -Path "resources" -Destination (Join-Path $PortableDir "resources") -Recurse -Force
    if ($ResolvedPdfium) {
        Copy-Item -Path $ResolvedPdfium -Destination (Join-Path $PortableDir "pdfium.dll") -Force
    }

    @"
OdakPDF v0.1.0 — Taşınabilir Windows x64 Sürümü
================================================
Bu paket %100 çevrimdışı ve yerel çalışır.
- İnternet bağlantısı, kullanıcı hesabı, lisans anahtarı veya bulut sunucusu gerektirmez.
- Çalıştırmak için 'OdakPDF.exe' dosyasına çift tıklayın.
- Paketli varlıklar 'resources\' klasöründe yer alır:
  * resources\fonts\    (Türkçe destekli Liberation TrueType yazı tipleri)
  * resources\icc\      (sRGB ve CMYK_Coated ICC renk profilleri)
  * resources\tessdata\ (Çevrimdışı Türkçe + İngilizce Tesseract 5 OCR modelleri)
- Sistemde Microsoft Edge WebView2 Çalışma Zamanı (Windows 10/11'de yerleşik) gerekir.
- Çevrimdışı OCR için sistemde Tesseract 5 kuruluysa otomatik kullanılır; isteğe bağlı 'pdfium.dll' bu klasöre konulduğunda PDFium çizim motoru devreye girer.
"@ | Set-Content -Path (Join-Path $PortableDir "OKU_BENI.txt") -Encoding UTF8

    $PortableZip = Join-Path $OutputDir "OdakPDF-Portable-win-x64.zip"
    Compress-Archive -Path "$PortableDir\*" -DestinationPath $PortableZip -CompressionLevel Optimal -Force

    if ($TauriOk) {
        $BundleRoot = Join-Path $ReleaseDir "bundle"
        Get-ChildItem -Path (Join-Path $BundleRoot "msi") -Filter "*.msi" -ErrorAction SilentlyContinue |
            ForEach-Object { Copy-Item $_.FullName -Destination $OutputDir -Force }
        Get-ChildItem -Path (Join-Path $BundleRoot "nsis") -Filter "*.exe" -ErrorAction SilentlyContinue |
            ForEach-Object { Copy-Item $_.FullName -Destination $OutputDir -Force }
    }

    # 6. SHA-256 doğrulama özetleri
    $CheckFiles = @(Get-ChildItem -Path $OutputDir -File | Where-Object { $_.Extension -in @(".msi", ".exe", ".zip") })
    $SumsPath = Join-Path $OutputDir "SHA256SUMS.txt"
    $SumLines = @()
    foreach ($f in $CheckFiles) {
        $hash = (Get-FileHash -Path $f.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        $SumLines += "$hash  $($f.Name)"
    }
    $SumLines | Set-Content -Path $SumsPath -Encoding UTF8

    Write-Host "=== Paketleme Tamamlandı ===" -ForegroundColor Green
    Get-ChildItem -Path $OutputDir -File | Format-Table Name, Length
} finally {
    Pop-Location
}
