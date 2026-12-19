#requires -Version 7.0
# This generates source only. The README installs the runtime files in
# dev-plugins/local/<id>/<id>/ beside KeyWake.exe.
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string]$Destination,
    [string]$Id,
    [string]$KeyWakePath = (Join-Path $PSScriptRoot '../../target/KeyWake-Local/KeyWake.exe')
)

$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $KeyWakePath).ProviderPath
$folder = [System.IO.DirectoryInfo]::new($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination))
if (!$Id) {
    $Id = $folder.Name
}
if ($folder.Name -cne $Id -or !$folder.Parent) {
    throw 'The destination folder name must match the plugin ID.'
}

$folder.Parent.Create()
Push-Location -LiteralPath $folder.Parent.FullName
try {
    & $exe plugin new $Id | Out-Host
    if ($LASTEXITCODE -ne 0) {
        throw "KeyWake plugin new failed ($LASTEXITCODE)."
    }
    Write-Output $folder.FullName
} finally {
    Pop-Location
}
