$ErrorActionPreference = "Stop"

$RustRoot = Split-Path -Parent $PSScriptRoot
$RepoRoot = Split-Path -Parent $RustRoot
$ReleaseRoot = Join-Path $RustRoot "release"
$StageDir = Join-Path $ReleaseRoot "LanguageDiff"
$ZipPath = Join-Path $ReleaseRoot "LanguageDiff.zip"

$dt = Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages" -Filter "dlltool.exe" -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
if ($dt) {
    $env:PATH = "$env:USERPROFILE\.cargo\bin;$($dt.DirectoryName);$env:PATH"
} else {
    $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
}

Remove-Item Env:\RUSTFLAGS -ErrorAction SilentlyContinue
$Remaps = @(
    "--remap-path-prefix=$RepoRoot=/src",
    "--remap-path-prefix=$($RepoRoot.ToLower())=/src",
    "--remap-path-prefix=$env:USERPROFILE=/user",
    "--remap-path-prefix=$($env:USERPROFILE.ToLower())=/user"
)
if ($env:CARGO_HOME) {
    $Remaps += "--remap-path-prefix=$($env:CARGO_HOME)=/cargo"
    $Remaps += "--remap-path-prefix=$($env:CARGO_HOME.ToLower())=/cargo"
}
$env:CARGO_ENCODED_RUSTFLAGS = $Remaps -join ([string][char]0x1f)

Write-Host "Building LanguageDiff (release)..."
cargo build --release --manifest-path (Join-Path $RustRoot "Cargo.toml")
if ($LASTEXITCODE -ne 0) {
    throw "cargo build --release failed with exit code $LASTEXITCODE"
}

$ExeSrc = Join-Path $RustRoot "target\release\LanguageDiff.exe"
if (!(Test-Path $ExeSrc)) { throw "Missing $ExeSrc" }

# Audit binary bytes for local paths or username
$ExeBytes = [System.IO.File]::ReadAllBytes($ExeSrc)
$ExeAscii = [System.Text.Encoding]::GetEncoding(28591).GetString($ExeBytes)
foreach ($needle in @($env:USERNAME, "C:\Users\", "Claude Code")) {
    if ($needle -and $ExeAscii.IndexOf($needle, [System.StringComparison]::OrdinalIgnoreCase) -ge 0) {
        throw "Privacy audit failed: found '$needle' in $ExeSrc"
    }
}
Write-Host "Binary privacy audit passed (0 personal path matches)."

if (Test-Path $ReleaseRoot) {
    Remove-Item -Recurse -Force $ReleaseRoot
}
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "models") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "app\data") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "rust\data") | Out-Null

# Binary
Copy-Item $ExeSrc (Join-Path $StageDir "LanguageDiff.exe")

# Locate .venv (either in repo root or parent directory)
$VenvRoot = @((Join-Path $RepoRoot ".venv"), (Join-Path (Split-Path -Parent $RepoRoot) ".venv")) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (!$VenvRoot) { throw "Could not find .venv in repo root or parent folder" }

# ONNX Runtime DLLs from .venv
$OrtDir = Join-Path $VenvRoot "Lib\site-packages\onnxruntime\capi"
foreach ($dll in @("onnxruntime.dll", "onnxruntime_providers_shared.dll")) {
    $src = Join-Path $OrtDir $dll
    if (!(Test-Path $src)) { throw "Missing ONNX Runtime DLL: $src" }
    Copy-Item $src (Join-Path $StageDir $dll)
}

# PP-OCRv5 models from .venv
$ModelsSrc = Join-Path $VenvRoot "Lib\site-packages\rapidocr\models"
$ModelFiles = @(
    "ch_PP-OCRv5_det_mobile.onnx",
    "latin_PP-OCRv5_rec_mobile.onnx",
    "korean_PP-OCRv5_rec_mobile.onnx",
    "ch_PP-OCRv5_rec_mobile.onnx",
    "eslav_PP-OCRv5_rec_mobile.onnx"
)
# readers retrained on League chat (training\ship, kept local) replace the stock ones of the same name
$TrainedSrc = Join-Path $RepoRoot "training\ship"
foreach ($mf in $ModelFiles) {
    $src = Join-Path $ModelsSrc $mf
    $trained = Join-Path $TrainedSrc $mf
    if (Test-Path $trained) { Write-Host "Using retrained reader: $mf"; $src = $trained }
    if (!(Test-Path $src)) { throw "Missing OCR model: $src" }
    Copy-Item $src (Join-Path $StageDir "models\$mf")
}

# Shared app/data and rust/data assets
Copy-Item -Recurse -Force (Join-Path $RepoRoot "app\data\*") (Join-Path $StageDir "app\data")
Copy-Item -Recurse -Force (Join-Path $RustRoot "data\*") (Join-Path $StageDir "rust\data")

# Copy packaging\READ_ME_FIRST.txt and LICENSE into StageDir (matches packaging/build.ps1)
$ReadmeSrc = Join-Path $RepoRoot "packaging\READ_ME_FIRST.txt"
$LicenseSrc = Join-Path $RepoRoot "LICENSE"
if (Test-Path $ReadmeSrc) { Copy-Item $ReadmeSrc (Join-Path $StageDir "READ_ME_FIRST.txt") }
if (Test-Path $LicenseSrc) { Copy-Item $LicenseSrc (Join-Path $StageDir "LICENSE") }

Write-Host "Compressing $ZipPath..."
Compress-Archive -Path $StageDir -DestinationPath $ZipPath -CompressionLevel Optimal -Force

$ZipInfo = Get-Item $ZipPath
$ZipMB = [Math]::Round($ZipInfo.Length / 1MB, 2)
Write-Host ("Packaged LanguageDiff.zip: {0} MB ({1} bytes)" -f $ZipMB, $ZipInfo.Length)
if ($ZipMB -ge 185) {
    throw "Zip size ${ZipMB} MB exceeds 185 MB budget!"
}

Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::OpenRead($ZipPath)
try {
    $forbidden = @()
    foreach ($e in $zip.Entries) {
        $n = $e.FullName
        if ($n -match '\.py$' -or $n -match '(^|[\\/])(config\.json|usage\.json|phrasebook\.json|logs[\\/]|testset[\\/])') {
            $forbidden += $n
        }
    }
    if ($forbidden.Count -gt 0) {
        throw ("Forbidden files found in release zip: " + ($forbidden -join ", "))
    }
    Write-Host ("Zip audit passed ({0} entries, 0 forbidden files)." -f $zip.Entries.Count)
} finally {
    $zip.Dispose()
}
