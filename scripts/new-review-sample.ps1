#requires -Version 7.3
# Isolated fixture only. Never synthesize trusted hashes for submitted packages.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$ReviewDirectory,
    [ValidatePattern('^[a-z][a-z0-9-]{0,35}$')][string]$Owner = 'sample'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$sample = "$root/examples/hello"
$exe = "$root/target/release/hello.exe"
$spec = Get-Content -LiteralPath "$sample/plugin.json" -Raw -Encoding UTF8 | ConvertFrom-Json -AsHashtable
$spec.author = $Owner
$spec.feedback.page = "https://github.com/$Owner/tools/issues"
$spec.commands.en += 'hello'
$manifest = [Text.Encoding]::UTF8.GetBytes(($spec | ConvertTo-Json -Depth 12))
$target = 'x86_64-pc-windows-msvc'
$url = "packages/$Owner/tools/hello/$($spec.version)/$target.zip"
$dir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($ReviewDirectory)
if ($dir -eq [IO.Path]::GetFullPath("$root/marketplaces/reviewed")) { throw 'Use a temporary fixture folder' }
$archive = Join-Path $dir $url
$file = Join-Path $dir "$Owner.tools.hello.json"
if (Test-Path -LiteralPath $file) { throw "Already exists: $file" }
$exeHash = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
$bitmap = [Drawing.Bitmap]::new(256,256)
$canvas = [Drawing.Graphics]::FromImage($bitmap)
$color = if ($Owner -ceq 'alice') { [Drawing.Color]::FromArgb(36,109,217) } else { [Drawing.Color]::FromArgb(220,103,29) }
$brush = [Drawing.SolidBrush]::new($color)
$png = [IO.MemoryStream]::new()
try {
    $canvas.SmoothingMode = 'AntiAlias'
    $canvas.FillEllipse($brush,16,16,224,224)
    $canvas.FillRectangle([Drawing.Brushes]::White,68,116,120,24)
    if ($Owner -ceq 'alice') { $canvas.FillRectangle([Drawing.Brushes]::White,116,68,24,120) }
    $bitmap.Save($png,[Drawing.Imaging.ImageFormat]::Png)
} finally { $brush.Dispose(); $canvas.Dispose(); $bitmap.Dispose(); $png.Dispose() }
[IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($archive)) | Out-Null
$zip = [IO.Compression.ZipFile]::Open($archive,'Create')
try {
    foreach ($entry in @{'plugin.json'=$manifest; 'assets/icon.png'=$png.ToArray()}.GetEnumerator()) {
        $out = $zip.CreateEntry($entry.Key).Open()
        try { $out.Write($entry.Value) } finally { $out.Dispose() }
    }
    foreach ($name in 'locales/zh.json','locales/en.json') {
        [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,"$sample/$name",$name) | Out-Null
    }
    [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$exe,'hello.exe') | Out-Null
} finally { $zip.Dispose() }
[ordered]@{
    owner=$Owner; repo='tools'; id='hello'; version=$spec.version; author=$Owner
    name=$spec.name; description=$spec.description; keywords=@('hello','计数')
    feedback=$spec.feedback; releases=$spec.releases; icon="assets/$Owner/tools/hello.png"
    homepage='https://github.com/fynntang/KeyWake/tree/main/examples/hello'
    platforms=@($target)
    packages=@([ordered]@{
        target=$target; url=$url; bytes=(Get-Item -LiteralPath $archive).Length
        sha256=(Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
        executable_sha256=$exeHash
        manifest_sha256=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($manifest)).ToLowerInvariant()
    })
} | ConvertTo-Json -Depth 12 | Set-Content -LiteralPath $file -Encoding utf8NoBOM
Write-Output $file
