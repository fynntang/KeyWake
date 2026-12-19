[CmdletBinding()]
param(
    [ValidateSet('x86_64-pc-windows-msvc','aarch64-pc-windows-msvc',IgnoreCase=$false)][string]$Target = 'x86_64-pc-windows-msvc',
    [string]$Plan,
    [string]$ReviewDirectory,
    [ValidatePattern('^[a-zA-Z0-9_-]+(?:\.[a-zA-Z0-9_-]+)*$')]
    [string]$BundleName = 'KeyWake-Local',
    [ValidatePattern('^https://(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+(?!local\b|localhost\b)[a-z]{2,63}(?:/[a-z0-9_-][a-z0-9._-]*)*/?\z')]
    [string]$ReleaseBase
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$config = & "$PSScriptRoot/read-build-plan.ps1" $Plan $Target $ReleaseBase
$previousDigests = $env:KEYWAKE_SYSTEM_SHA
$previousIndex = $env:KEYWAKE_INDEX_SHA
if ($ReviewDirectory) { $ReviewDirectory = (Resolve-Path -LiteralPath $ReviewDirectory).ProviderPath }
$previousPanel = $env:KEYWAKE_PANEL_SHA
$previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
$previousTarget = $env:CARGO_TARGET_DIR
Push-Location -LiteralPath $root
try {
    $env:CARGO_TARGET_DIR = Join-Path $root 'target'
    $bundle = Join-Path $env:CARGO_TARGET_DIR $BundleName
    $packages = "$bundle/market/packages"
    $prefix = ''
    $cargoArgs = @('build', '--release', '--locked')
    if ($ReleaseBase) {
        $packages = "$bundle-packages"
        if (Test-Path -LiteralPath $packages) { throw "Refusing to overwrite $packages" }
        $prefix = $ReleaseBase.TrimEnd('/') + '/'
        $env:CARGO_TARGET_DIR = Join-Path $root 'target/alpha-build'
        $env:CARGO_ENCODED_RUSTFLAGS = ("--remap-path-prefix=$env:USERPROFILE=/builder","--remap-path-prefix=$PWD=/keywake","--remap-path-prefix=$($env:USERPROFILE.Replace('\','/'))=/builder",'-Ctarget-feature=+crt-static') -join [char]31
    }
    if ($ReleaseBase -or $Target -eq 'aarch64-pc-windows-msvc') {
        $cargoArgs += '--target', $Target
        $release = Join-Path $env:CARGO_TARGET_DIR "$Target/release"
    } else {
        $release = Join-Path $env:CARGO_TARGET_DIR 'release'
    }
    $index=Get-Content -Raw -LiteralPath 'marketplaces/index.json' -Encoding UTF8 | ConvertFrom-Json
    $sources = @(Get-Item -LiteralPath 'plugins/scratchpad','plugins/todo','plugins/markdown','plugins/clipboard','plugins/polyglot','plugins/structured-data')
    if ((Test-Path -LiteralPath $bundle) -or (Test-Path -LiteralPath "$bundle-$Target.zip")) {
        throw "Use a fresh -BundleName. Refusing to overwrite $bundle or its ZIP"
    }
    if ($index.plugins.Count -ne $sources.Count -or (Compare-Object $sources.Name $index.plugins.id -CaseSensitive)) {
        throw 'Expected exactly the six system plugin listings'
    }
    $reviewed = @(& "$PSScriptRoot/verify-review.ps1" -ReviewDirectory $ReviewDirectory)

    $plugins = @()
    foreach ($source in $sources) {
        $file = Join-Path $source.FullName 'plugin.json'
        $manifest = Get-Content -LiteralPath $file -Raw -Encoding UTF8 | ConvertFrom-Json
        $id = $source.Name
        if ($manifest.id -cne $id -or $manifest.executable -cne $id -or $manifest.system -ne $true) {
            throw "Check id, executable and system in $file"
        }
        if (!$config.Reuse.Contains($id)) { $plugins += '-p', "$id@$($manifest.version)" }
    }

    if ($plugins.Count) {
        & cargo @cargoArgs @plugins
        if ($LASTEXITCODE -ne 0) { throw "Cargo build failed ($LASTEXITCODE)." }
    }

    New-Item -ItemType Directory -Path $bundle | Out-Null
    $market = Join-Path $bundle 'market'
    New-Item -ItemType Directory -Path $market -Force | Out-Null
    New-Item -ItemType Directory -Path "$market/assets" -Force | Out-Null
    New-Item -ItemType Directory -Path $packages | Out-Null
    $digests = @()
    foreach ($item in $index.plugins) {
        $id = $item.id
        if ($id -cnotin $sources.Name -or $item.icon -cne "assets/$id.png") { throw 'Unexpected bundled plugin' }
        $dir = "$root/plugins/$id"
        $exe = "$release/$id.exe"
        $manifest=Get-Content -LiteralPath "$dir/plugin.json" -Encoding UTF8 -Raw | ConvertFrom-Json
        if ($manifest.version -ne $item.version -or $manifest.author -ne $item.author -or $manifest.feedback.page -ne $item.feedback.page) { throw "Update marketplaces/index.json for $id" }
        Copy-Item -LiteralPath "$dir/assets/icon.png" -Destination "$market/assets/$id.png"
        $item.platforms = @($Target)
        if ($config.Reuse.Contains($id)) {
            $item.packages = @($config.Reuse[$id])
            $digests += "$id=$($config.Reuse[$id].sha256)"
            if ($config.Sizes.Contains($id)) {
                $item | Add-Member -NotePropertyName bundled_bytes -NotePropertyValue $config.Sizes[$id] -Force
            }
            continue
        }
        $asset = if ($ReleaseBase) { "KeyWake-Plugin-$id-$Target.zip" } else { "$id.zip" }
        $archive = Join-Path $packages $asset
        $bytes = [long]0
        $zip = [IO.Compression.ZipFile]::Open($archive, 'Create')
        try {
            foreach ($file in @("$id.exe","plugin.json","assets/icon.png","locales/zh.json","locales/en.json")) {
                $path = if ($file -ceq "$id.exe") { $exe } else { Join-Path $dir $file }
                $inputFile = Get-Item -LiteralPath $path
                $bytes += $inputFile.Length
                [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$inputFile.FullName,$file) | Out-Null
            }
        } finally { $zip.Dispose() }
        $hash=(Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
        $digests += "$id=$hash"
        $item.packages = @([ordered]@{
            target=$Target; url="packages/$asset"; sha256=$hash
            executable_sha256=(Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
            manifest_sha256=(Get-FileHash -LiteralPath "$dir/plugin.json" -Algorithm SHA256).Hash.ToLowerInvariant()
            bytes=(Get-Item -LiteralPath $archive).Length
        })
        $item | Add-Member -NotePropertyName bundled_bytes -NotePropertyValue ([long]$bytes) -Force
    }
    foreach ($record in $reviewed) {
        if ($record.Preview) {
            $icon = Join-Path $market $record.Listing.icon
            [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($icon)) | Out-Null
            [IO.File]::WriteAllBytes($icon,$record.Preview)
        }
        foreach ($package in $record.Listing.packages) {
            $relative = $package.url.Substring('packages/'.Length)
            if ($prefix -match '^https://github\.com/') { $relative = $relative.Replace('/','--') }
            $dest = Join-Path $packages $relative
            [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($dest)) | Out-Null
            [IO.File]::Copy((Join-Path $record.Root $package.url), $dest)
            if ((Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash -ne $package.sha256) { throw 'Package changed after review check' }
        }
        $index.plugins += $record.Listing
    }
    foreach ($item in $index.plugins) {
        foreach ($package in $item.packages) {
            if ($package.url.StartsWith('https://')) { continue }
            $package.url = $prefix + $(if ($prefix -match '^https://github\.com/') { $package.url.Substring('packages/'.Length).Replace('/','--') } else { $package.url })
            if ($package.url.Length -gt 2048) { throw 'Package URL exceeds runtime limit' }
        }
    }
    $index | ConvertTo-Json -Depth 12 | Set-Content -LiteralPath "$market/index.json" -Encoding utf8NoBOM
    if ($index.plugins.Count -gt 256 -or (Get-Item "$market/index.json").Length -gt 512KB) { throw 'Index exceeds runtime limits' }
    if (!$config.BuildHost) { return }
    Copy-Item -LiteralPath 'LICENSE' -Destination $bundle
    $instructions = (Get-Content -LiteralPath 'docs/usage.md' -Raw -Encoding UTF8).Split('## 从源码构建')[0]
    Set-Content -LiteralPath (Join-Path $bundle '使用说明.txt') -Value $instructions -Encoding UTF8
    $env:KEYWAKE_INDEX_SHA = (Get-FileHash -LiteralPath "$market/index.json" -Algorithm SHA256).Hash.ToLowerInvariant()
    $env:KEYWAKE_SYSTEM_SHA = $digests -join ','
    $panel = $index.plugins | Where-Object { $_.id -ceq 'clipboard' -and $_.owner -ceq 'fynntang' -and $_.repo -ceq 'keywake' }
    $env:KEYWAKE_PANEL_SHA = $panel.packages[0].executable_sha256.ToUpperInvariant()
    & cargo @cargoArgs -p keywake
    if ($LASTEXITCODE -ne 0) { throw 'Launcher build failed.' }
    Copy-Item -LiteralPath (Join-Path $release 'KeyWake.exe') -Destination $bundle
    Write-Output (Join-Path $bundle 'KeyWake.exe')
} finally {
    $env:KEYWAKE_SYSTEM_SHA = $previousDigests
    $env:KEYWAKE_INDEX_SHA = $previousIndex
    $env:KEYWAKE_PANEL_SHA = $previousPanel
    $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags
    $env:CARGO_TARGET_DIR = $previousTarget
    Pop-Location
}
