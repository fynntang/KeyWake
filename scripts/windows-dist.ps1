#Requires -Version 7.3
param(
 [Parameter(Mandatory)][ValidateSet('x86_64-pc-windows-msvc','aarch64-pc-windows-msvc',IgnoreCase=$false)][string]$Target,
 [Parameter(Mandatory)][string]$Plan,
 [string]$BundleName,
 [Parameter(Mandatory)][string]$Output
)
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
$version=(Select-String -Path "$root/launcher/Cargo.toml" -Pattern '^version = "([^"]+)"').Matches.Groups[1].Value
$tag=if ($null -ne $env:KEYWAKE_RELEASE_TAG) { $env:KEYWAKE_RELEASE_TAG } else { "v$version" }
if ($tag -cnotmatch '^v0\.0\.0-alpha\.[0-9]{14}\z') { throw 'Invalid release tag' }
$name=if ($BundleName) { $BundleName } else { "KeyWake-$tag-$Target" }
$bundle="$root/target/$name"
$options=@{BundleName=$name;Target=$Target;Plan=(Resolve-Path $Plan).Path;ReleaseBase="https://github.com/fynntang/KeyWake/releases/download/$tag"}
$config=& "$PSScriptRoot/read-build-plan.ps1" $options.Plan $Target $options.ReleaseBase
$out=(New-Item -ItemType Directory -Path $Output -ErrorAction Stop).FullName
& "$PSScriptRoot/build.ps1" @options
if ($config.BuildHost) {
    $assets=(New-Item -ItemType Directory "$bundle-assets").FullName
    [IO.Compression.ZipFile]::CreateFromDirectory($bundle,"$assets/KeyWake-Portable-$Target.zip")
}
& "$PSScriptRoot/verify-package.ps1" @options
if ($config.BuildHost) {
    & "$PSScriptRoot/installer/build.ps1" -Bundle $bundle -Version $version -Target $Target -Output "$assets/KeyWake-Setup-$Target.msi"
    Copy-Item "$assets/*" -Destination $out
}
Copy-Item "$bundle/market/index.json" -Destination $out
Get-ChildItem "$bundle-packages" -File -Filter '*.zip' | Copy-Item -Destination $out
