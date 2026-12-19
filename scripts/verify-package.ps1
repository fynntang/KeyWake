#requires -Version 7.3
using namespace System.Collections.Generic
using namespace System.Reflection.PortableExecutable

# Run after build.ps1 and creation of the portable ZIP.
# All archives are read as streams. No extraction and no executable is run.
[CmdletBinding()]
param(
    [ValidateSet('x86_64-pc-windows-msvc','aarch64-pc-windows-msvc',IgnoreCase=$false)][string]$Target = 'x86_64-pc-windows-msvc',
    [string]$Plan,
    [ValidatePattern('^[a-zA-Z0-9_-]+(?:\.[a-zA-Z0-9_-]+)*$')][string]$BundleName = 'KeyWake-Local',
    [string]$ReviewDirectory,
    [ValidatePattern('^https://(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+(?!local\b|localhost\b)[a-z]{2,63}(?:/[a-z0-9_-][a-z0-9._-]*)*/?\z')]
    [string]$ReleaseBase
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent $PSScriptRoot
$bundle = Join-Path $root "target/$BundleName"
$config = & "$PSScriptRoot/read-build-plan.ps1" $Plan $Target $ReleaseBase
$machine = if ($Target -eq 'aarch64-pc-windows-msvc') { [Machine]::Arm64 } else { [Machine]::Amd64 }
$release = if ($ReleaseBase) { "$root/target/alpha-build/$Target/release" }
    elseif ($Target -eq 'aarch64-pc-windows-msvc') { "$root/target/$Target/release" } else { "$root/target/release" }
$outer = "$bundle-$Target.zip"
$ids = 'scratchpad', 'todo', 'markdown', 'clipboard', 'polyglot', 'structured-data'
$files = [Dictionary[string,object]]::new([StringComparer]::Ordinal)
$packages = "$bundle/market/packages"
$prefix = ''
if ($ReleaseBase) {
    $outer = "$bundle-assets/KeyWake-Portable-$Target.zip"
    $packages = "$bundle-packages"
    $prefix = $ReleaseBase.TrimEnd('/') + '/'
}

function Assert-TargetImage([string]$Path) {
    $stream = [IO.File]::OpenRead($Path)
    try {
        $reader = [PEReader]::new($stream)
        try {
            $pe = $reader.PEHeaders
            if (-not $pe.IsExe -or $pe.IsDll -or $pe.CoffHeader.Machine -ne $machine -or
                $pe.PEHeader.Magic -ne [PEMagic]::PE32Plus) {
                throw "Expected $Target PE executable in $Path"
            }
            if ($ReleaseBase) {
                $imports = $pe.PEHeader.ImportTableDirectory
                $table = $reader.GetSectionData($imports.RelativeVirtualAddress).GetReader()
                for ($offset = 12; $offset -lt $imports.Size; $offset += 20) {
                    $table.Offset = $offset
                    $rva = $table.ReadInt32()
                    if (!$rva) { break }
                    $dll = $reader.GetSectionData($rva).GetReader()
                    $name = $dll.ReadUTF8([Math]::Min(256,$dll.Length)).Split([char]0)[0]
                    if ($name -match '^(VCRUNTIME|MSVCP[0-9]|WebView2Loader)') {
                        throw "Unbundled runtime dependency in $Path ($name)"
                    }
                }
            }
        } finally { $reader.Dispose() }
    } finally { $stream.Dispose() }
}

function Assert-Archive([string]$Path, [Dictionary[string,object]]$Expected) {
    $zip = [IO.Compression.ZipFile]::OpenRead($Path)
    try {
        $seen = [HashSet[string]]::new([StringComparer]::Ordinal)
        foreach ($entry in $zip.Entries) {
            $name = $entry.FullName
            $kind = ($entry.ExternalAttributes -shr 16) -band 0xf000
            if (-not $Expected.ContainsKey($name) -or -not $seen.Add($name) -or
                $kind -notin 0, 0x8000 -or ($entry.ExternalAttributes -band 0x410)) {
                throw "Unexpected, duplicate or non-file entry in $Path / $name"
            }
            $file = $Expected[$name]
            if ($entry.Length -ne $file.Bytes) { throw "Size mismatch in $Path / $name" }
            $stream = $entry.Open()
            try {
                $digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream))
                if ($digest -cne $file.Hash) { throw "SHA256 mismatch in $Path / $name" }
            } finally { $stream.Dispose() }
        }
        if ($seen.Count -ne $Expected.Count) { throw "Missing entries in $Path" }
    } finally { $zip.Dispose() }
}

function Add-BundleFile([string]$Name, [string]$Source) {
    $path = Join-Path $bundle $Name
    $size = (Get-Item -LiteralPath $path).Length
    $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
    if ($size -le 0 -or ($Source -and $hash -cne (Get-FileHash -LiteralPath $Source -Algorithm SHA256).Hash)) {
        throw "Empty file or stale build in $Name"
    }
    if ($Name.EndsWith('.exe')) { Assert-TargetImage $path }
    $files.Add($Name, [pscustomobject]@{ Bytes = $size; Hash = $hash })
}

function Get-BundlePaths([IO.DirectoryInfo]$Directory, [string]$Base = $bundle) {
    if ($Directory.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Unexpected link: $Directory" }
    foreach ($child in $Directory.GetFileSystemInfos()) {
        if ($child.Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "Unexpected link in $($child.FullName)"
        }
        $name = [IO.Path]::GetRelativePath($Base, $child.FullName).Replace('\','/')
        if ($child -is [IO.DirectoryInfo]) {
            $children = @(Get-BundlePaths $child $Base)
            if (-not $children.Count) { throw "Unexpected empty directory $name" }
            $children
        } else { $name }
    }
}

$actual = @(Get-BundlePaths ([IO.DirectoryInfo]::new($bundle)))
if ($ReleaseBase) { $separate = @(Get-BundlePaths ([IO.DirectoryInfo]::new($packages)) $packages) }
if ($config.BuildHost) {
    Add-BundleFile 'KeyWake.exe' "$release/KeyWake.exe"
    & "$PSScriptRoot/verify-icon.ps1" -Program "$bundle/KeyWake.exe"
    Add-BundleFile 'LICENSE' "$root/LICENSE"
    Add-BundleFile '使用说明.txt'
    $readme = [IO.File]::ReadAllText("$root/docs/usage.md")
    $split = $readme.IndexOf('## 从源码构建', [StringComparison]::Ordinal)
    if ($split -le 0 -or [IO.File]::ReadAllText("$bundle/使用说明.txt") -cne
        ($readme.Substring(0, $split) + [Environment]::NewLine)) {
        throw 'Usage instructions differ from docs/usage.md'
    }
}
# Reconstruct the exact local index from the source and verified ZIP sizes/hashes.
Add-BundleFile 'market/index.json'
$index = [IO.File]::ReadAllText("$root/marketplaces/index.json") | ConvertFrom-Json -AsHashtable
if ($index.version -ne 1 -or $index.plugins.Count -ne $ids.Count) { throw 'Invalid source index' }
foreach ($id in $ids) {
    $manifest = [IO.File]::ReadAllText("$root/plugins/$id/plugin.json") | ConvertFrom-Json -AsHashtable
    $matchesById = @($index.plugins | Where-Object { $_.id -ceq $id })
    if ($matchesById.Count -ne 1) { throw "Missing or duplicate source listing for $id" }
    $item = $matchesById[0]
    if ($manifest.protocol -ne 1 -or $manifest.id -cne $id -or $manifest.executable -cne $id -or
        $manifest.system -isnot [bool] -or -not $manifest.system -or $manifest.icon -cne 'assets/icon.png' -or
        $item.owner -cne 'fynntang' -or $item.repo -cne 'keywake' -or $item.icon -cne "assets/$id.png") {
        throw "Invalid manifest or identity for $id"
    }
    foreach ($field in 'name','version','description','author','feedback','releases') {
        if ((ConvertTo-Json -InputObject $manifest[$field] -Depth 12 -Compress) -cne
            (ConvertTo-Json -InputObject $item[$field] -Depth 12 -Compress)) {
            throw "Source index disagrees with $id on $field"
        }
    }
    Add-BundleFile "market/assets/$id.png" "$root/plugins/$id/assets/icon.png"
    $item.platforms = @($Target)
    if ($config.Reuse.Contains($id)) {
        $item.packages = @($config.Reuse[$id])
        if ($config.Sizes.Contains($id)) { $item['bundled_bytes'] = $config.Sizes[$id] }
        continue
    }
    $inner = [Dictionary[string,object]]::new([StringComparer]::Ordinal)
    $bytes = [long]0
    foreach ($name in "$id.exe", 'plugin.json', 'assets/icon.png', 'locales/zh.json', 'locales/en.json') {
        $source = if ($name -ceq "$id.exe") { "$release/$name" } else { "$root/plugins/$id/$name" }
        if ($name -ceq "$id.exe") { Assert-TargetImage $source }
        $size = (Get-Item -LiteralPath $source).Length
        if ($size -le 0) { throw "Empty package input: $source" }
        $inner.Add($name, [pscustomobject]@{
            Bytes = $size
            Hash = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
        })
        $bytes += $inner[$name].Bytes
    }
    $asset = if ($ReleaseBase) { "KeyWake-Plugin-$id-$Target.zip" } else { "$id.zip" }
    $url = "packages/$asset"
    $archive = Join-Path $packages $asset
    if (!$ReleaseBase) { Add-BundleFile "market/$url" }
    Assert-Archive $archive $inner
    $item.packages = @([ordered]@{
        target = $Target; url = $prefix + $(if ($prefix -match '^https://github\.com/') { $asset } else { $url })
        sha256 = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
        executable_sha256 = $inner["$id.exe"].Hash.ToLowerInvariant()
        manifest_sha256 = $inner['plugin.json'].Hash.ToLowerInvariant()
        bytes = (Get-Item -LiteralPath $archive).Length
    })
    $item['bundled_bytes'] = $bytes
}
$reviewed = @(& "$PSScriptRoot/verify-review.ps1" -ReviewDirectory $ReviewDirectory)
$archiveCount = $ids.Count - $config.Reuse.Count
$panel = $index.plugins | Where-Object { $_.id -ceq 'clipboard' }
foreach ($record in $reviewed) {
    if ($record.Preview) {
        $icon = "market/$($record.Listing.icon)"
        Add-BundleFile $icon
        if ($files[$icon].Hash -cne [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($record.Preview))) {
            throw "Stale reviewed icon in $icon"
        }
    }
    foreach ($package in $record.Listing.packages) {
        if ($ReleaseBase) {
            $relative = $package.url.Substring('packages/'.Length)
            if ($prefix -match '^https://github\.com/') { $relative = $relative.Replace('/','--') }
            $path = Join-Path $packages $relative
            if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $package.sha256) {
                throw "Reviewed ZIP mismatch: $path"
            }
            $package.url = $prefix + $(if ($prefix -match '^https://github\.com/') { $relative } else { $package.url })
        } else {
            Add-BundleFile "market/$($package.url)" (Join-Path $record.Root $package.url)
        }
        $archiveCount++
    }
    $index.plugins += $record.Listing
}
if ($ReleaseBase -and $separate.Count -ne $archiveCount) { throw 'Unexpected standalone archives' }
if ($config.BuildHost) {
    $pinned = $files['market/index.json'].Hash.ToLowerInvariant()
    $launcher = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$bundle/KeyWake.exe"))
    if (!$launcher.Contains($pinned)) {
        throw 'The launcher does not embed the SHA256 fingerprint of this exact index'
    }
    if (!$launcher.Contains($panel.packages[0].executable_sha256.ToUpperInvariant())) {
        throw 'The launcher does not embed the verified clipboard program fingerprint'
    }
}
$shipped = [IO.File]::ReadAllText("$bundle/market/index.json") | ConvertFrom-Json -AsHashtable
if (($shipped | ConvertTo-Json -Compress -Depth 12) -cne ($index | ConvertTo-Json -Compress -Depth 12)) {
    throw 'Market metadata, archive hashes or sizes differ from the verified files'
}
foreach ($name in $actual) {
    if (-not $files.ContainsKey($name)) { throw "Unexpected file in bundle: $name" }
}
if ($actual.Count -ne $files.Count) { throw 'Missing files in bundle' }
if (!$config.BuildHost) {
    Write-Output "OK  $archiveCount verified plugin ZIPs, $($config.Reuse.Count) reused entries, $Target index only (host unchanged)"
    return
}
Assert-Archive $outer $files
Write-Output "OK  $($files.Count) files, 0 preinstalled plugins, $archiveCount verified plugin ZIPs, $($config.Reuse.Count) reused entries, $Target launcher"
Write-Output "$([IO.Path]::GetFileName($outer))  $((Get-Item -LiteralPath $outer).Length) bytes  SHA256 $((Get-FileHash -LiteralPath $outer -Algorithm SHA256).Hash)"
