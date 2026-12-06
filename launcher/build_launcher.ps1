# Builds LanguageDiff.exe, the launcher in the repository's main folder, for one release.
#   powershell -ExecutionPolicy Bypass -File launcher\build_launcher.ps1 -Tag 0.1 -Zip <path to LanguageDiff-0.1.zip>
# The zip must be the exact file uploaded to the GitHub release v<Tag>: its SHA-256 is built into the launcher.
# Uses the C# compiler that comes with Windows (.NET Framework 4), so nothing to install.
param([Parameter(Mandatory)][string]$Tag, [Parameter(Mandatory)][string]$Zip, [string]$Out = "", [switch]$Test)
$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = Split-Path -Parent $here
$name = "LanguageDiff-$Tag.zip"
if (-not $Out) { $Out = "$root\LanguageDiff.exe" }
$hash = (Get-FileHash $Zip -Algorithm SHA256).Hash
$size = (Get-Item $Zip).Length
@"
// written by build_launcher.ps1: the release this launcher downloads
static class Release
{
    public const string Version = "$Tag";
    public const string Url = "https://github.com/yoonsa-ng/LanguageDiff/releases/download/v$Tag/$name";
    public const string Page = "https://github.com/yoonsa-ng/LanguageDiff/releases/tag/v$Tag";
    public const string Sha256 = "$hash";
    public const long Size = $size;
}
"@ | Set-Content -Encoding UTF8 "$here\Release.cs"
$csc = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
$fw = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319"
$define = if ($Test) { "/define:TEST" } else { "/define:RELEASE" }
& $csc /nologo $define /target:winexe /optimize+ /out:"$Out" /win32icon:"$root\packaging\icon.ico" `
    /r:System.dll /r:System.Core.dll /r:System.Drawing.dll /r:System.Windows.Forms.dll /r:"$fw\System.Web.Extensions.dll" `
    /r:"$fw\System.IO.Compression.dll" /r:"$fw\System.IO.Compression.FileSystem.dll" `
    "$here\Launcher.cs" "$here\Release.cs"
if ($LASTEXITCODE) { throw "csc failed" }
"built $Out for v$Tag ($hash)"
