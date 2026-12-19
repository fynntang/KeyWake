#requires -Version 7.3
# Run after cargo build --release --locked -p hello. No plugin is launched.
$ErrorActionPreference = 'Stop'
$folder = Join-Path (Split-Path -Parent $PSScriptRoot) ("target/review-check-" + [guid]::NewGuid().ToString('N'))
$file = & "$PSScriptRoot/new-review-sample.ps1" -ReviewDirectory $folder -Owner alice
$records = @(& "$PSScriptRoot/verify-review.ps1" -ReviewDirectory $folder)
if ($records.Count -ne 1 -or $records[0].Listing.owner -cne 'alice' -or !$records[0].Preview) { throw 'Fixture rejected' }
$original = Get-Content -LiteralPath $file -Raw -Encoding UTF8
function Assert-Rejected([string]$Label, [scriptblock]$Edit) {
    $item = $original | ConvertFrom-Json -AsHashtable
    & $Edit $item $item.packages[0]
    $item | ConvertTo-Json -Depth 12 | Set-Content -LiteralPath $file -Encoding utf8NoBOM
    try {
        & "$PSScriptRoot/verify-review.ps1" -ReviewDirectory $folder | Out-Null
    } catch {
        Write-Output "Rejected $Label ($($_.Exception.Message))"
        return
    }
    throw "Unexpected acceptance: $Label"
}
foreach ($field in 'sha256','executable_sha256','manifest_sha256') {
    Assert-Rejected "wrong $field" { param($item,$pkg) $pkg[$field] = '0' * 64 }
    Assert-Rejected "missing $field" { param($item,$pkg) $pkg.Remove($field) }
}
Assert-Rejected 'external URL' { param($item,$pkg) $pkg.url='https://example.org/test.zip' }
Assert-Rejected 'relative escape' { param($item,$pkg) $pkg.url='../test.zip' }
Assert-Rejected 'wrong byte count' { param($item,$pkg) $pkg.bytes++ }
Assert-Rejected 'reserved privilege' { param($item,$pkg) $item.bundled_bytes=1 }
Assert-Rejected 'wrong version' {
    param($item,$pkg)
    $old = Join-Path $folder $pkg.url
    $pkg.url = $pkg.url.Replace("/$($item.version)/",'/9.9.9/')
    $item.version='9.9.9'
    $dest = Join-Path $folder $pkg.url
    [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($dest)) | Out-Null
    [IO.File]::Copy($old,$dest)
}
foreach ($invalid in 'aarch64-pc-windows-msvc','windows-x86_64') {
    Assert-Rejected "wrong CPU or unsupported alias $invalid" {
        param($item,$pkg)
        $old = Join-Path $folder $pkg.url
        $pkg.url=$pkg.url.Replace($pkg.target,$invalid)
        $pkg.target=$invalid
        $item.platforms=@($pkg.target)
        [IO.File]::Copy($old,(Join-Path $folder $pkg.url))
    }
}
Write-Output 'Review checks passed.'
