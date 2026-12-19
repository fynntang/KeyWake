# Plans come from the trusted release workflow. Reused ZIPs stay on their original release.
param([string]$Path, [string]$Target, [string]$ReleaseBase)
$ErrorActionPreference = 'Stop'
$result = @{
    BuildHost = $true
    Reuse = @{}
    Sizes = @{}
}
if (!$Path) { return $result }
if (!$ReleaseBase) { throw 'Incremental builds require -ReleaseBase' }
$plan = Get-Content -LiteralPath $Path -Raw -Encoding utf8 | ConvertFrom-Json -AsHashtable
$digest = '^(?!0{64}\z)[0-9a-f]{64}\z'
if ($plan.version -ne 1 -or $plan.target -cne $Target -or $plan.reuse -isnot [Collections.IDictionary] -or
    $plan.build_host -isnot [bool] -or $plan.host_input -cnotmatch $digest -or
    $plan.inputs -isnot [Collections.IDictionary]) { throw 'Wrong build plan format or target' }
$result.BuildHost = $plan.build_host
$ids = (Get-Content -LiteralPath "$PSScriptRoot/../marketplaces/index.json" -Raw -Encoding utf8 | ConvertFrom-Json).plugins.id
if ($plan.inputs.Count -ne $ids.Count) { throw 'Incomplete build plan' }
foreach ($id in $ids) {
    if ($plan.inputs[$id] -cnotmatch $digest) { throw "Missing build input: $id" }
}
foreach ($id in $plan.reuse.Keys) {
    $package = $plan.reuse[$id]
    if ($id -cnotin $ids -or
        $package.target -cne $Target -or $package.bytes -isnot [long] -or $package.bytes -le 0 -or $package.bytes -gt 64MB -or
        $package.sha256 -cnotmatch $digest -or $package.executable_sha256 -cnotmatch $digest -or
        $package.manifest_sha256 -cne (Get-FileHash -LiteralPath "$PSScriptRoot/../plugins/$id/plugin.json").Hash.ToLowerInvariant()) {
        throw "Invalid reuse record or changed manifest: $id"
    }
    $file = "KeyWake-Plugin-$id-$Target.zip"
    $base = 'https://github.com/fynntang/KeyWake/releases/download'
    $pattern = '^' + [regex]::Escape($base) + '/v[0-9]+\.[0-9]+\.[0-9]+(?:-alpha\.[0-9]{14})?/' + [regex]::Escape($file) + '\z'
    if ($package.url -cnotmatch $pattern) { throw "Invalid prior release URL for $id" }
    $result.Reuse[$id] = $package
    $size = $plan.bundled_bytes[$id]
    if ($size -isnot [long] -or $size -le 0 -or $size -gt 64MB) { throw "Invalid reused size: $id" }
    $result.Sizes[$id] = $size
}
return $result
