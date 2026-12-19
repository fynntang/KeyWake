#Requires -Version 7.0
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Bundle,
    [Parameter(Mandatory)][string]$Output,
    [Parameter(Mandatory)][ValidatePattern('^0\.0\.0-alpha\.\d{14}$')][string]$Version,
    [ValidateSet('x86_64-pc-windows-msvc','aarch64-pc-windows-msvc',IgnoreCase=$false)][string]$Target = 'x86_64-pc-windows-msvc'
)
$ErrorActionPreference = 'Stop'
$Bundle = (Resolve-Path -LiteralPath $Bundle).Path
$Output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
if ((Test-Path -LiteralPath $Output) -or [IO.Path]::GetExtension($Output) -ne '.msi') { throw "Expected a new MSI path: $Output" }

# MSI compares only the first 8 + 8 + 16 bits. Pack the timestamp in seconds (2020–2155).
$stamp = [datetime]::ParseExact($Version.Split('.')[-1], 'yyyyMMddHHmmss', [cultureinfo]::InvariantCulture)
$seconds = [uint32]($stamp - [datetime]::new(2020,1,1)).TotalSeconds
$msiVersion = '{0}.{1}.{2}' -f ($seconds -shr 24), (($seconds -shr 16) -band 255), ($seconds -band 65535)
if ($Target -eq 'aarch64-pc-windows-msvc') {
    $platform = 'arm64'
    $upgrade = '9672520F-730E-4810-9811-0B29F22F87D2'
    $name = 'KeyWake ARM64'
    $machine = 0xaa64
} else {
    $platform = 'x64'
    $upgrade = '74C6080A-5401-4F2D-936C-33A9E2AF985F'
    $name = 'KeyWake'
    $machine = 0x8664
}
$reader = [IO.BinaryReader]::new([IO.File]::OpenRead("$Bundle/KeyWake.exe"))
try {
    $reader.BaseStream.Position = 0x3c
    $reader.BaseStream.Position = $reader.ReadUInt32()
    if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne $machine) { throw "Wrong launcher for $Target" }
} finally { $reader.Dispose() }

$root = (Resolve-Path "$PSScriptRoot/../..").Path
$cache = [IO.Directory]::CreateDirectory("$root/target/installer").FullName
$zip = "$cache/wix314-binaries.zip"
if (!(Test-Path -LiteralPath $zip)) {
    Invoke-WebRequest 'https://github.com/wixtoolset/wix3/releases/download/wix3141rtm/wix314-binaries.zip' -OutFile $zip
}
if ((Get-FileHash -LiteralPath $zip).Hash -ne '6ac824e1642d6f7277d0ed7ea09411a508f6116ba6fae0aa5f2c7daa2ff43d31') { throw 'WiX SHA-256 mismatch' }
$work = [IO.Directory]::CreateDirectory("$cache/$([guid]::NewGuid())").FullName
$wix = "$work/wix"
Expand-Archive -LiteralPath $zip -DestinationPath $wix
$license = [IO.File]::ReadAllText("$Bundle/LICENSE").Replace('\','\\').Replace('{','\{').Replace('}','\}').Replace("`n","\par`n")
[IO.File]::WriteAllText("$work/license.rtf", '{\rtf1\ansi\fs18 ' + $license + '}', [Text.Encoding]::ASCII)
& "$wix/candle.exe" -nologo -arch $platform "-dBundle=$Bundle" "-dVersion=$Version" "-dMsiVersion=$msiVersion" `
    "-dGuidSuffix=$($machine.ToString('x4'))" "-dName=$name" "-dPlatform=$platform" "-dUpgradeCode=$upgrade" "-dIcon=$root/launcher/assets/keywake.ico" `
    "-dLicense=$work/license.rtf" -out "$work/setup.wixobj" "$PSScriptRoot/KeyWake.wxs"
if ($LASTEXITCODE) { throw 'WiX compiler failed' }
# Per-user only (ICE91). Never remove the shared LocalAppData\Programs parent (ICE64).
& "$wix/light.exe" -nologo -spdb -sice:ICE91 -sice:ICE64 -ext "$wix/WixUIExtension.dll" -cultures:zh-cn -out "$work/setup.msi" "$work/setup.wixobj"
if ($LASTEXITCODE) { throw 'WiX linker failed' }
# Unpack the actual cabinet without running MSI actions. Compare every file to the verified portable bundle.
& "$wix/dark.exe" -nologo -sw1059 -x "$work/payload" "$work/setup.msi" -out "$work/review.wxs"
if ($LASTEXITCODE) { throw 'MSI extraction failed' }
[xml]$review = Get-Content "$work/review.wxs" -Raw
$product = $review.Wix.Product
# WiX 3 dark omits Package/@Platform for Arm64. Read the MSI Template (PID_TEMPLATE) directly.
$installer = New-Object -ComObject WindowsInstaller.Installer
$summary = $installer.SummaryInformation("$work/setup.msi", 0)
$template = $summary.Property(7)
if ($template -ine "$platform;2052") { throw "Expected MSI template $platform;2052, got '$template'" }
if ($product.Version -ne $msiVersion -or
    $product.UpgradeCode -ne "{$upgrade}" -or $product.Package.InstallPrivileges -ne 'limited' -or
    $product.SelectSingleNode('.//*[local-name()="Property" and @Id="ALLUSERS"]') -or
    !$product.SelectSingleNode('.//*[local-name()="Shortcut" and @Directory="ProgramMenuFolder" and @Target="[#LauncherExe]"]')) {
    throw 'Unexpected MSI version, upgrade policy, install scope or shortcut'
}
$files = $product.SelectNodes('.//*[local-name()="File"]')
$expectedFiles = 4 + (Get-Content -Raw -LiteralPath "$Bundle/market/index.json" | ConvertFrom-Json).plugins.Count
if ($files.Count -ne $expectedFiles -or (Get-ChildItem $Bundle -File -Recurse -Force).Count -ne $files.Count) {
    throw "Expected $expectedFiles files in the clean Windows bundle and MSI"
}
foreach ($file in $files) {
    $directory = $file.ParentNode.ParentNode
    $prefix = switch ($directory.Id) {
        INSTALLDIR { '' }
        Market { 'market/' }
        Assets { 'market/assets/' }
        default { throw "Unexpected MSI directory: $($directory.Id)" }
    }
    $source = "$Bundle/$prefix$($file.Name)"
    if ((Get-FileHash -LiteralPath $source).Hash -ne (Get-FileHash -LiteralPath "$work/payload/File/$($file.Id)").Hash) {
        throw "MSI payload mismatch: $source"
    }
}
[IO.File]::Copy("$work/setup.msi",$Output)
Write-Output "$Output ($platform $Version / MSI $msiVersion)"
