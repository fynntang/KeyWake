#requires -Version 7.3
# Validate committed records without extracting, executing or downloading anything.
[CmdletBinding()]
param([string]$ReviewDirectory)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (!$ReviewDirectory) {
    $ReviewDirectory = Join-Path (Split-Path -Parent $PSScriptRoot) 'marketplaces/reviewed'
    if (!(Test-Path -LiteralPath $ReviewDirectory)) { return }
}
$dir = Get-Item -LiteralPath $ReviewDirectory
if (!$dir.PSIsContainer -or ($dir.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Invalid review directory' }

function Read-BoundedEntry($Entry, [long]$Limit) {
    if (!$Entry -or !$Entry.Length -or $Entry.Length -gt $Limit) { throw 'Missing or oversized ZIP entry' }
    $bytes = [byte[]]::new($Entry.Length)
    $stream = $Entry.Open()
    try {
        $stream.ReadExactly($bytes,0,$bytes.Length)
        if ($stream.ReadByte() -ne -1) { throw 'ZIP entry exceeds declared size' }
    } finally { $stream.Dispose() }
    return ,$bytes
}

function Assert-Target([byte[]]$Bytes, [string]$Target) {
    $arch = $Target.Split('-')[1]
    if ($Target.StartsWith('windows-')) {
        $reader = [Reflection.PortableExecutable.PEReader]::new([IO.MemoryStream]::new($Bytes))
        try {
            $pe = $reader.PEHeaders
            $machine = @{x86_64=0x8664; aarch64=0xaa64; x86=0x14c}[$arch]
            if ($pe.IsExe -and !$pe.IsDll -and [int]$pe.CoffHeader.Machine -eq $machine -and
                ($pe.PEHeader.Magic -eq 'PE32') -eq ($arch -eq 'x86')) { return }
        } finally { $reader.Dispose() }
    } elseif ($Target.StartsWith('linux-')) {
        if ([BitConverter]::ToString($Bytes,0,6) -ceq '7F-45-4C-46-02-01' -and
            [BitConverter]::ToUInt16($Bytes,18) -eq @{x86_64=62; aarch64=183}[$arch]) { return }
    } elseif ([BitConverter]::ToString($Bytes,0,4) -ceq 'CF-FA-ED-FE' -and
        [BitConverter]::ToUInt32($Bytes,4) -eq @{x86_64=0x1000007; aarch64=0x100000c}[$arch]) { return }
    throw "Program format does not match $Target"
}

function Test-ReviewedPackage($Listing, $Package, [string]$Identity) {
    $target = $Package.target
    $relative = "packages/$Identity/$($Listing.version)/$target.zip"
    $fields = 'target','url','bytes','sha256','executable_sha256','manifest_sha256'
    if ($target -cnotmatch '\A(windows-(x86|x86_64|aarch64)|(linux|macos)-(x86_64|aarch64))\z' -or
        $Package.url -isnot [string] -or $Package.url -cne $relative -or $Package.psbase.Keys.Count -ne $fields.Count -or
        @($Package.psbase.Keys | Where-Object { $_ -cnotin $fields }).Count) { throw "Invalid package fields: $relative" }
    foreach ($field in 'sha256','executable_sha256','manifest_sha256') {
        if ($Package[$field] -isnot [string] -or $Package[$field] -cnotmatch '\A[a-f0-9]{64}\z') { throw "Invalid $field for $relative" }
    }
    $path = $dir.FullName
    foreach ($part in $relative.Split('/')) {
        $path = Join-Path $path $part
        $file = Get-Item -LiteralPath $path
        if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Link forbidden: $relative" }
    }
    if ($Package.bytes -isnot [long] -or $file.Length -ne $Package.bytes -or $file.Length -gt 64MB -or
        (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $Package.sha256) { throw "ZIP size or SHA256 mismatch: $relative" }
    $zip = [IO.Compression.ZipFile]::OpenRead($path)
    try {
        if ($zip.Entries.Count -gt 512) { throw "Too many files: $relative" }
        $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
        $budget = 128MB
        foreach ($entry in $zip.Entries) {
            $name = $entry.FullName
            $budget -= $entry.Length
            $parts = $name.Split('/')
            if ($budget -lt 0 -or $name.Length -gt 512 -or $parts.Length -gt 16 -or
                !$seen.Add($name) -or ($entry.ExternalAttributes -band 0x410) -or
                (($entry.ExternalAttributes -shr 16) -band 0xf000) -notin 0,0x8000) { throw "Unsafe ZIP entry: $name" }
            foreach ($part in $parts) {
                if (!$part -or $part -match '[\\:*?"<>|\p{Cc}]|[ .]$|^(con|prn|aux|nul|com\d|lpt\d)(\.|$)') { throw "Unsafe ZIP path: $name" }
            }
        }
        $raw = Read-BoundedEntry $zip.GetEntry('plugin.json') 256KB
        if ([Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($raw)) -ne $Package.manifest_sha256) {
            throw "Manifest SHA256 mismatch: $relative"
        }
        $spec = [Text.UTF8Encoding]::new($false,$true).GetString($raw) | ConvertFrom-Json -AsHashtable
        if ($spec.protocol -ne 1 -or $spec.id -cne $Listing.id -or $spec.executable -cne $Listing.id -or
            $spec.system -isnot [bool] -or $spec.system -or ($spec.Contains('platforms') -and $target -cnotin $spec.platforms)) {
            throw "Unexpected manifest identity, platform or privileges: $relative"
        }
        foreach ($field in 'version','author','feedback','name','description','releases') {
            if ((ConvertTo-Json -InputObject $spec[$field] -Compress -Depth 12) -cne
                (ConvertTo-Json -InputObject $Listing[$field] -Compress -Depth 12)) { throw "Manifest mismatch: $field in $relative" }
        }
        $exe = $spec.id
        if ($target.StartsWith('windows-')) { $exe += '.exe' }
        $program = Read-BoundedEntry $zip.GetEntry($exe) 128MB
        if ([Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($program)) -ne $Package.executable_sha256) {
            throw "Executable SHA256 mismatch: $relative"
        }
        Assert-Target $program $target
        if ($Listing.icon.EndsWith('.png')) {
            if ($spec.icon -cne 'assets/icon.png') { throw "Manifest icon mismatch: $relative" }
            return ,(Read-BoundedEntry $zip.GetEntry('assets/icon.png') 1MB)
        }
    } finally { $zip.Dispose() }
}

$records = @(Get-ChildItem -LiteralPath $dir.FullName -Filter '*.json' -File | Sort-Object Name)
if ($records.Count -gt 250) { throw 'More than 250 reviewed records' }
foreach ($record in $records) {
    if ($record.Length -gt 512KB -or ($record.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Invalid review record' }
    $item = Get-Content -LiteralPath $record.FullName -Raw -Encoding UTF8 | ConvertFrom-Json -AsHashtable
    $identity = "$($item.owner)/$($item.repo)/$($item.id)"
    foreach ($segment in $item.owner,$item.repo,$item.id) {
        if ($segment -isnot [string] -or $segment -cnotmatch '\A[a-z0-9][a-z0-9._-]{0,79}\z' -or
            $segment -match '\.$|^(con|prn|aux|nul|com\d|lpt\d)(\.|$)') { throw "Invalid segment in $identity" }
    }
    $fields = 'owner','repo','id','version','author','name','description','keywords','feedback','releases','icon','homepage','platforms','packages'
    foreach ($key in $item.psbase.Keys) { if ($key -cnotin $fields) { throw "Unexpected listing field $key" } }
    if ($record.Name -cne ($identity.Replace('/','.')+'.json') -or $item.owner.StartsWith('dev-') -or
        $identity.StartsWith('fynntang/keywake/') -or $item.id -cnotmatch '\A[a-z][a-z0-9_-]{0,63}\z' -or
        $item.version -isnot [string] -or $item.version -cnotmatch '\A[0-9][0-9a-zA-Z._+-]{0,47}(?<!\.)\z' -or
        !$item.author -or $item.feedback.page -cnotmatch '^https://' -or $item.homepage -cnotmatch '^https://' -or
        $item.icon -isnot [string] -or
        ($item.icon -cne "assets/$identity.png" -and $item.icon -cnotmatch '\A[a-z0-9_-]{1,48}\z') -or
        $item.packages -isnot [array] -or !$item.packages.Count -or $item.platforms -isnot [array] -or
        $item.packages.Count -ne $item.platforms.Count) { throw "Invalid or reserved listing: $identity" }
    $targets = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    $preview = $null
    foreach ($package in $item.packages) {
        if ($package.target -isnot [string] -or !$targets.Add($package.target) -or $package.target -cnotin $item.platforms) {
            throw "Duplicate or undeclared target: $identity"
        }
        if ($package.Contains("download_url")) {
            $base = "https://github.com/$($item.owner)/$($item.repo)/releases/download/v$($item.version)/"
            $link = $package.download_url
            if ($link -isnot [string] -or !$link.StartsWith($base,[StringComparison]::OrdinalIgnoreCase) -or
                $link.Substring($base.Length) -cnotmatch '\A[a-zA-Z0-9][a-zA-Z0-9._-]{0,190}\.zip\z') { throw "Invalid upstream artifact: $identity" }
            $package.Remove('download_url')
        }
        $image = Test-ReviewedPackage $item $package $identity
        if (!$preview) { $preview = $image }
    }
    [pscustomobject]@{ Root=$dir.FullName; Listing=$item; Preview=$preview }
}
