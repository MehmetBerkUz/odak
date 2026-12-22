use std::process::Child;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::error::PlatformError;

/// Sistemde yüklü yerel sesli okuma (TTS) sesi bilgisi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TtsVoice {
    pub id: String,
    pub name: String,
    pub lang: String,
    pub gender: String,
    pub backend: String,
}

/// Çevrimdışı metin seslendirme isteği.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TtsSpeakRequest {
    pub text: String,
    pub voice_id: Option<String>,
    pub lang: String,
    pub rate: f32,
    pub volume: u8,
}

/// Eşzamanlı oynatmayı güvenle yöneten ve anında iptal edebilen yerel TTS denetleyicisi.
#[derive(Clone, Default)]
pub struct TtsController {
    active_child: Arc<Mutex<Option<Child>>>,
    generation: Arc<AtomicU64>,
}

impl TtsController {
    pub fn new() -> Self {
        Self {
            active_child: Arc::new(Mutex::new(None)),
            generation: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Etkin sesli okuma sürecini durdurur ve bekleyen oynatmaları iptal eder.
    pub fn stop(&self) -> Result<(), PlatformError> {
        self.generation.fetch_add(1, Ordering::SeqCst);
        let mut guard = self
            .active_child
            .lock()
            .map_err(|_| PlatformError::TtsFailed("TTS kilit durumu bozuldu.".into()))?;
        if let Some(mut child) = guard.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        Ok(())
    }

    /// Verilen metni yerel sistem TTS motoru ile bloklayıcı olarak seslendirir.
    /// İptal (`stop()`) çağrıldığında hata üretmeden temiz şekilde `Ok(())` döner.
    pub fn speak_blocking(&self, req: &TtsSpeakRequest) -> Result<(), PlatformError> {
        let trimmed = req.text.trim();
        if trimmed.is_empty() {
            return Ok(());
        }

        // Önce varsa eski aktif oynatmayı durdur
        self.stop()?;
        let my_gen = self.generation.load(Ordering::SeqCst);

        let child = spawn_tts_process(req)?;
        {
            let mut guard = self
                .active_child
                .lock()
                .map_err(|_| PlatformError::TtsFailed("TTS kilit durumu bozuldu.".into()))?;
            if self.generation.load(Ordering::SeqCst) != my_gen {
                let mut c = child;
                let _ = c.kill();
                let _ = c.wait();
                return Ok(());
            }
            *guard = Some(child);
        }

        // Sürecin tamamlanmasını veya stop() ile sonlandırılmasını bekle
        loop {
            if self.generation.load(Ordering::SeqCst) != my_gen {
                return Ok(());
            }
            let exited = {
                let mut guard = self
                    .active_child
                    .lock()
                    .map_err(|_| PlatformError::TtsFailed("TTS kilit durumu bozuldu.".into()))?;
                if let Some(child) = guard.as_mut() {
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            let _ = guard.take();
                            Some(Ok(status))
                        }
                        Ok(None) => None,
                        Err(e) => {
                            let _ = guard.take();
                            Some(Err(e))
                        }
                    }
                } else {
                    return Ok(());
                }
            };

            if let Some(res) = exited {
                if self.generation.load(Ordering::SeqCst) != my_gen {
                    return Ok(());
                }
                match res {
                    Ok(status) if status.success() => return Ok(()),
                    Ok(status) => {
                        return Err(PlatformError::TtsFailed(format!(
                            "TTS süreci beklenmeyen çıkış koduyla sonlandı: {status}"
                        )));
                    }
                    Err(e) => return Err(PlatformError::Io(e)),
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(45));
        }
    }
}

/// Sistemde yüklü yerel Türkçe ve İngilizce (ve diğer) TTS seslerini listeler.
pub fn list_local_voices() -> Result<Vec<TtsVoice>, PlatformError> {
    list_voices_impl()
}

#[cfg(target_os = "windows")]
#[derive(Debug, Deserialize)]
struct RawWinVoice {
    id: String,
    name: String,
    lang: String,
    gender: String,
    backend: String,
}

#[cfg(target_os = "windows")]
fn list_voices_impl() -> Result<Vec<TtsVoice>, PlatformError> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$result = @()
$seen = @{}

try {
  Add-Type -AssemblyName System.Speech
  $synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
  foreach ($v in $synth.GetInstalledVoices()) {
    if ($v.Enabled) {
      $info = $v.VoiceInfo
      $key = $info.Name.ToLowerInvariant()
      if (-not $seen.ContainsKey($key)) {
        $seen[$key] = $true
        $result += [PSCustomObject]@{
          id = "sapi5:" + $info.Name
          name = [string]$info.Name
          lang = [string]$info.Culture.Name
          gender = [string]$info.Gender
          backend = "Windows SAPI5"
        }
      }
    }
  }
  $synth.Dispose()
} catch {}

try {
  $oneCoreRoot = "HKLM:\SOFTWARE\Microsoft\Speech_OneCore\Voices\Tokens"
  if (Test-Path $oneCoreRoot) {
    Get-ChildItem $oneCoreRoot | ForEach-Object {
      $tok = $_
      $attrs = Join-Path $tok.PSPath "Attributes"
      $name = [string]($tok.GetValue("") )
      if (-not $name) { $name = $tok.PSChildName }
      $lang = ""
      $gender = "NotSet"
      if (Test-Path $attrs) {
        $ap = Get-ItemProperty $attrs
        if ($ap.Name) { $name = [string]$ap.Name }
        if ($ap.Language) {
          $lcid = [Convert]::ToInt32($ap.Language, 16)
          try { $lang = (New-Object System.Globalization.CultureInfo($lcid)).Name } catch { $lang = [string]$ap.Language }
        }
        if ($ap.Gender) { $gender = [string]$ap.Gender }
      }
      $key = $name.ToLowerInvariant()
      if (-not $seen.ContainsKey($key)) {
        $seen[$key] = $true
        $result += [PSCustomObject]@{
          id = "onecore:" + $tok.PSChildName
          name = $name
          lang = $lang
          gender = $gender
          backend = "Windows OneCore"
        }
      }
    }
  }
} catch {}

ConvertTo-Json -InputObject $result -Compress
"#;

    let out = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;

    if !out.status.success() {
        return Ok(Vec::new());
    }
    let raw = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if raw.is_empty() || raw == "null" {
        return Ok(Vec::new());
    }

    let parsed: Vec<RawWinVoice> = if raw.starts_with('[') {
        serde_json::from_str(&raw).unwrap_or_default()
    } else {
        serde_json::from_str::<RawWinVoice>(&raw)
            .map(|one| vec![one])
            .unwrap_or_default()
    };

    Ok(parsed
        .into_iter()
        .map(|v| TtsVoice {
            id: v.id,
            name: v.name,
            lang: v.lang,
            gender: v.gender,
            backend: v.backend,
        })
        .collect())
}

#[cfg(target_os = "windows")]
fn spawn_tts_process(req: &TtsSpeakRequest) -> Result<Child, PlatformError> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let sapi_rate = (((req.rate - 1.0) * 10.0).round() as i32).clamp(-10, 10);
    let volume = (req.volume as i32).clamp(0, 100);
    let voice_id = req.voice_id.clone().unwrap_or_default();

    let script = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$text = $env:ODAK_TTS_TEXT
$voiceId = $env:ODAK_TTS_VOICE
$lang = $env:ODAK_TTS_LANG
$rate = [int]$env:ODAK_TTS_RATE
$vol = [int]$env:ODAK_TTS_VOLUME

if ([string]::IsNullOrWhiteSpace($text)) { exit 0 }

$useOneCore = $voiceId.StartsWith("onecore:")
if ($useOneCore) {
  try {
    Add-Type -AssemblyName System.Runtime.WindowsRuntime
    [Windows.Media.SpeechSynthesis.SpeechSynthesizer, Windows.Media.SpeechSynthesis, ContentType = WindowsRuntime] | Out-Null
    $ws = New-Object Windows.Media.SpeechSynthesis.SpeechSynthesizer
    $targetName = $voiceId.Substring(8)
    $match = $null
    foreach ($v in [Windows.Media.SpeechSynthesis.SpeechSynthesizer]::AllVoices) {
      if ($v.Id.EndsWith($targetName) -or $v.DisplayName -eq $targetName) { $match = $v; break }
    }
    if (-not $match -and $lang) {
      $prefix = ($lang -split '-')[0].ToLowerInvariant()
      foreach ($v in [Windows.Media.SpeechSynthesis.SpeechSynthesizer]::AllVoices) {
        if ($v.Language.ToLowerInvariant().StartsWith($prefix)) { $match = $v; break }
      }
    }
    if ($match) { $ws.Voice = $match }
    $ws.Options.SpeakingRate = [double][Math]::Max(0.5, [Math]::Min(3.0, 1.0 + ($rate / 10.0)))
    $ws.Options.AudioVolume = [double]$vol / 100.0
    $asTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
      $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
    })[0].MakeGenericMethod([Windows.Media.SpeechSynthesis.SpeechSynthesisStream])
    $stream = $asTask.Invoke($null, @($ws.SynthesizeTextToStreamAsync($text))).Result
    $tmpWav = [System.IO.Path]::Combine([System.IO.Path]::GetTempPath(), "odak_tts_" + [Guid]::NewGuid().ToString("N") + ".wav")
    $reader = New-Object Windows.Storage.Streams.DataReader($stream)
    $size = [uint32]$stream.Size
    $loadTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
      $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
    })[0].MakeGenericMethod([uint32])
    [void]$loadTask.Invoke($null, @($reader.LoadAsync($size))).Result
    $bytes = New-Object byte[] $size
    $reader.ReadBytes($bytes)
    [System.IO.File]::WriteAllBytes($tmpWav, $bytes)
    $player = New-Object System.Media.SoundPlayer($tmpWav)
    $player.PlaySync()
    $player.Dispose()
    Remove-Item $tmpWav -Force -ErrorAction SilentlyContinue
    exit 0
  } catch {
    # OneCore oynatma başarısız olursa SAPI5'e geri düş
  }
}

Add-Type -AssemblyName System.Speech
$synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
$synth.Rate = $rate
$synth.Volume = $vol

if ($voiceId.StartsWith("sapi5:")) {
  $vname = $voiceId.Substring(6)
  try { $synth.SelectVoice($vname) } catch {}
} elseif ($lang) {
  try {
    $culture = New-Object System.Globalization.CultureInfo($lang)
    $synth.SelectVoiceByHints([System.Speech.Synthesis.VoiceGender]::NotSet, [System.Speech.Synthesis.VoiceAge]::NotSet, 0, $culture)
  } catch {}
}

$synth.Speak($text)
$synth.Dispose()
"#;

    let child = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            script,
        ])
        .env("ODAK_TTS_TEXT", &req.text)
        .env("ODAK_TTS_VOICE", voice_id)
        .env("ODAK_TTS_LANG", &req.lang)
        .env("ODAK_TTS_RATE", sapi_rate.to_string())
        .env("ODAK_TTS_VOLUME", volume.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    Ok(child)
}

#[cfg(not(target_os = "windows"))]
fn detect_linux_tts_bin() -> Option<&'static str> {
    use std::process::{Command, Stdio};
    ["espeak-ng", "espeak"].into_iter().find(|&bin| Command::new(bin)
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok()).map(|v| v as _)
}

#[cfg(not(target_os = "windows"))]
fn list_voices_impl() -> Result<Vec<TtsVoice>, PlatformError> {
    use std::process::Command;

    let Some(bin) = detect_linux_tts_bin() else {
        return Ok(Vec::new());
    };
    let out = Command::new(bin).arg("--voices").output()?;
    if !out.status.success() {
        return Ok(Vec::new());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut voices = Vec::new();
    for line in text.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 4 {
            let lang = cols[1].to_string();
            let gender = match cols[2] {
                "M" => "Male",
                "F" => "Female",
                _ => "NotSet",
            }
            .to_string();
            let name = cols[3].to_string();
            let id = cols.get(4).copied().unwrap_or(&lang).to_string();
            // Türkçe ve İngilizce sesleri önceliklendirerek listele
            if lang.starts_with("tr") || lang.starts_with("en") || voices.len() < 12 {
                voices.push(TtsVoice {
                    id: format!("{bin}:{id}"),
                    name,
                    lang,
                    gender,
                    backend: bin.to_string(),
                });
            }
        }
    }
    voices.sort_by(|a, b| {
        let rank = |l: &str| {
            if l.starts_with("tr") {
                0
            } else if l.starts_with("en") {
                1
            } else {
                2
            }
        };
        rank(&a.lang).cmp(&rank(&b.lang)).then_with(|| a.name.cmp(&b.name))
    });
    Ok(voices)
}

#[cfg(not(target_os = "windows"))]
fn spawn_tts_process(req: &TtsSpeakRequest) -> Result<Child, PlatformError> {
    use std::process::{Command, Stdio};

    if let Some(bin) = detect_linux_tts_bin() {
        let wpm = ((req.rate.clamp(0.5, 2.5)) * 160.0).round() as i32;
        let amp = ((req.volume as f32 / 100.0).clamp(0.0, 1.0) * 200.0).round() as i32;
        let voice_arg = if let Some(vid) = &req.voice_id {
            if let Some((_, raw)) = vid.split_once(':') {
                raw.to_string()
            } else {
                vid.clone()
            }
        } else if req.lang.to_ascii_lowercase().starts_with("tr") {
            "tr".to_string()
        } else {
            "en".to_string()
        };

        let child = Command::new(bin)
            .args([
                "-v",
                &voice_arg,
                "-s",
                &wpm.clamp(80, 360).to_string(),
                "-a",
                &amp.clamp(0, 200).to_string(),
                "--",
                &req.text,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        return Ok(child);
    }

    if Command::new("spd-say")
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
    {
        let lang = if req.lang.to_ascii_lowercase().starts_with("tr") {
            "tr"
        } else {
            "en"
        };
        let child = Command::new("spd-say")
            .args(["-w", "-l", lang, "--", &req.text])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        return Ok(child);
    }

    Err(PlatformError::TtsUnavailable(
        "Yerel sesli okuma motoru bulunamadı (Windows'ta yerleşik SAPI5/OneCore, Linux'ta espeak-ng veya speech-dispatcher gerekir).".into(),
    ))
}
