#Requires -Version 7.3
param(
 [Parameter(Mandatory)][ValidateSet('windows-x86_64','windows-aarch64')][string]$Target,
 [Parameter(Mandatory)][string]$Plan,
 [Parameter(Mandatory)][string]$Output
)
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
$version=(Select-String -Path "$root/launcher/Cargo.toml" -Pattern '^version = "([^"]+)"').Matches.Groups[1].Value
$arch=if ($Target -eq 'windows-x86_64') {'x64'} else {'arm64'}
$name="KeyWake-v$version-$Target"
$bundle="$root/target/$name"
$options=@{BundleName=$name;Target=$Target;Plan=(Resolve-Path $Plan).Path;ReleaseBase="https://github.com/fynntang/KeyWake/releases/download/v$version"}
$out=(New-Item -ItemType Directory -Path $Output -ErrorAction Stop).FullName
& "$PSScriptRoot/build.ps1" @options
$assets=(New-Item -ItemType Directory "$bundle-assets").FullName
[IO.Compression.ZipFile]::CreateFromDirectory($bundle,"$assets/KeyWake-Portable-windows-$arch.zip")
& "$PSScriptRoot/verify-package.ps1" @options
& "$PSScriptRoot/installer/build.ps1" -Bundle $bundle -Version $version -Target $Target -Output "$assets/KeyWake-Setup-windows-$arch.msi"
Copy-Item "$assets/*","$bundle/market/index.json" -Destination $out
Get-ChildItem "$bundle-packages" -File -Filter '*.zip' | Copy-Item -Destination $out
