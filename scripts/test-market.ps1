#requires -Version 7.3
# pwsh -NoProfile -File scripts/test-market.ps1 -Stage official   # or final for KeyWake-ChoiceReview
# pwsh -NoProfile -File scripts/test-market.ps1 -Hosted
# pwsh -NoProfile -File scripts/test-market.ps1 -SearchInput
# A desktop separates windows and focus. The clipboard belongs to the window
# station, so both fixed tests must continue to avoid clipboard operations.
[CmdletBinding(DefaultParameterSetName = 'Market')]
param(
    [Parameter(ParameterSetName = 'Market')]
    [ValidateSet('official', 'final', IgnoreCase = $false)][string]$Stage = 'official',
    [Parameter(ParameterSetName = 'Market')][switch]$Published,
    [Parameter(ParameterSetName = 'Market')][ValidatePattern('^KeyWake-[A-Za-z0-9_-]+$')][string]$BundleName = 'KeyWake-Local',
    [Parameter(Mandatory, ParameterSetName = 'Hosted')][switch]$Hosted,
    [Parameter(Mandatory, ParameterSetName = 'Input')][switch]$SearchInput,
    [Parameter(Mandatory, ParameterSetName = 'Plugin')]
    [ValidateSet('todo','markdown','clipboard','polyglot','structured-data',IgnoreCase=$false)][string]$Plugin
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (-not $IsWindows) { throw 'This test requires Windows.' }

if (-not ('KeyWakeMarketDesktop' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

public static class KeyWakeMarketDesktop {
    [StructLayout(LayoutKind.Sequential)]
    struct Security {
        public int size;
        public IntPtr descriptor;
        public int inherit;
    }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct Startup {
        public int size;
        public string reserved, desktop, title;
        public uint x, y, width, height, cols, rows, fill, flags;
        public ushort show, reservedSize;
        public IntPtr reservedData, input, output, error;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct Child {
        public IntPtr process, thread;
        public uint pid, tid;
    }

    [DllImport("user32", CharSet = CharSet.Unicode, SetLastError = true, ExactSpelling = true)]
    static extern IntPtr CreateDesktopW(string name, IntPtr device, IntPtr mode, uint flags,
        uint access, ref Security security);
    [DllImport("user32", SetLastError = true)]
    static extern bool CloseDesktop(IntPtr desktop);
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true, ExactSpelling = true)]
    static extern SafeFileHandle CreateFileW(string path, uint access, uint share,
        ref Security security, uint creation, uint attributes, IntPtr template);
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true, ExactSpelling = true)]
    static extern bool CreateProcessW(string exe, StringBuilder cmd, IntPtr processSecurity,
        IntPtr threadSecurity, bool inherit, uint flags, IntPtr env, string cwd,
        ref Startup startup, out Child child);
    [DllImport("kernel32", SetLastError = true)]
    static extern uint WaitForSingleObject(IntPtr handle, uint milliseconds);
    [DllImport("kernel32", SetLastError = true)]
    static extern bool GetExitCodeProcess(IntPtr process, out uint code);
    [DllImport("kernel32")]
    static extern bool CloseHandle(IntPtr handle);

    public static uint Run(string root, string executable, string log, bool hosted, string plugin, bool searchInput) {
        string args = hosted
            ? @"-NoProfile -NonInteractive -File plugins\scratchpad\tests\hosted.ps1 -PluginDir target\" + Environment.GetEnvironmentVariable("KEYWAKE_PRIVATE_DESKTOP")
            : "test --release --offline --locked --workspace --features window-tests --bin KeyWake --message-format short -- launcher_smoke --ignored --nocapture --test-threads=1";
        if (searchInput) args = args.Replace("launcher_smoke", "search_input_smoke");
        if (!String.IsNullOrEmpty(plugin)) {
            if (plugin!="todo" && plugin!="markdown" && plugin!="clipboard" && plugin!="polyglot" && plugin!="structured-data") throw new ArgumentException();
            args = "test --release --offline --locked --workspace --features window-tests --bin " + plugin +
                   " --message-format short -- " + plugin.Replace('-','_') + "_smoke --ignored --nocapture --test-threads=1";
        }
        string name = Environment.GetEnvironmentVariable("KEYWAKE_PRIVATE_DESKTOP");
        // Pass the desktop both by name and as an inheritable handle. Rust
        // Command children without an explicit lpDesktop inherit the handle.
        var sa = new Security { size = Marshal.SizeOf<Security>(), inherit = 1 };
        const uint desktopAccess = 0x01 | 0x02 | 0x04 | 0x40 | 0x80; // read, window, menu, enumerate, write
        var desktop = CreateDesktopW(name, IntPtr.Zero, IntPtr.Zero, 0, desktopAccess, ref sa);
        if (desktop == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error());
        try {
            using var input = CreateFileW("NUL", 0x80000000, 3, ref sa, 3, 0x80, IntPtr.Zero);
            if (input.IsInvalid) throw new Win32Exception(Marshal.GetLastWin32Error());
            using var output = new FileStream(log, FileMode.Create, FileAccess.Write,
                FileShare.Read | FileShare.Inheritable);
            var startup = new Startup {
                size = Marshal.SizeOf<Startup>(), desktop = name, flags = 0x100, // STARTF_USESTDHANDLES
                input = input.DangerousGetHandle(), output = output.SafeFileHandle.DangerousGetHandle(),
                error = output.SafeFileHandle.DangerousGetHandle()
            };
            var cmd = new StringBuilder("\"" + executable + "\" " + args);
            const uint noConsole = 0x08000000;
            if (!CreateProcessW(executable, cmd, IntPtr.Zero, IntPtr.Zero, true, noConsole,
                    IntPtr.Zero, root, ref startup, out Child child))
                throw new Win32Exception(Marshal.GetLastWin32Error());
            CloseHandle(child.thread);
            try {
                if (WaitForSingleObject(child.process, uint.MaxValue) != 0 ||
                    !GetExitCodeProcess(child.process, out uint code))
                    throw new Win32Exception(Marshal.GetLastWin32Error());
                return code;
            } finally {
                CloseHandle(child.process);
            }
        } finally {
            if (!CloseDesktop(desktop)) throw new Win32Exception(Marshal.GetLastWin32Error());
        }
    }
}
'@
}

$root = Split-Path -Parent $PSScriptRoot
$target = [IO.Directory]::CreateDirectory((Join-Path $root 'target')).FullName
if ($Hosted) {
    $executable = Join-Path $PSHOME 'pwsh.exe'
    $log = Join-Path $target 'panels-hosted.log'
    $Stage = 'final'
} else {
    $executable = (Get-Command cargo.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
    $log = if ($Plugin) { Join-Path $target "paths-$Plugin.log" } else { Join-Path $target "official-isolated-$Stage.log" }
}
$hashes = @()
$pin = [NullString]::Value
if ($SearchInput) {
    & rustc --edition 2024 scripts/capture-probe.rs -o "$target/capture-probe.exe"
    if ($LASTEXITCODE) { throw 'Capture IPC fixture failed' }
    $log = Join-Path $target 'isolated-input-test.log'
} elseif (-not $Hosted -and -not $Plugin) {
    & rustc --edition 2024 scripts/find-probe.rs -o "$target/find-probe.exe"
    if ($LASTEXITCODE) { throw "Probe failed" }
    & cargo build --target-dir $target --workspace --features window-tests --release --offline --locked --example panel-fixture --example source-fixture --example permission_probe --example permission
    if ($LASTEXITCODE) {throw "No clipboard fixture"}
    $bundle = if ($Stage -eq 'final') { 'KeyWake-ChoiceReview' } else { $BundleName }
    if ($Published) {
        if ($Stage -ne 'official') { throw 'Only official builds can be tested online' }
        $bundle = 'public-download'
        $version = (Get-Content "$root/launcher/Cargo.toml" | Select-String '^version = "([^"]+)"').Matches.Groups[1].Value
        $file = "$target/$bundle/market/index.json"
        $triple = (& rustc -vV | Select-String '^host: (\S+)$').Matches.Groups[1].Value
        if ($triple -cnotin 'x86_64-pc-windows-msvc','aarch64-pc-windows-msvc') { throw 'Unsupported Windows test host' }
        $release = 'https://github.com/fynntang/KeyWake/releases/download'
        $url = (Get-Content $file -Raw | ConvertFrom-Json).plugins[0].packages[0].url
        # The first public alpha used short asset names.
        if ($url -ceq "$release/v0.0.0-alpha.20261219132301/scratchpad.zip") {
            $version = '0.0.0-alpha.20261219132301'
            $publishedBundle = "KeyWake-v$version"
        } elseif ($url -ceq "$release/v$version/KeyWake-Plugin-scratchpad-$triple.zip") {
            $publishedBundle = "KeyWake-v$version-$triple"
        } else {
            throw 'Unexpected archive'
        }
        if ((Get-FileHash $file).Hash -ne (Get-FileHash "$target/$publishedBundle/market/index.json").Hash) { throw 'Wrong public index' }
    }
    $pin = (Get-FileHash -LiteralPath "$target/$bundle/market/index.json").Hash.ToLowerInvariant()
    if (!$Published) { foreach ($id in 'scratchpad','todo','markdown','clipboard','polyglot','structured-data','screenshot') {
        $hash = (Get-FileHash -LiteralPath "$target/$bundle/market/packages/$id.zip" -Algorithm SHA256).Hash.ToLowerInvariant()
        $hashes += "$id=$hash"
    }}
}
$vars = @{
    KEYWAKE_EMPTY_PHASE = [NullString]::Value
    KEYWAKE_INDEX_SHA = $pin
    KEYWAKE_SYSTEM_SHA = $hashes -join ','
    CARGO_TARGET_DIR = $target
    KEYWAKE_LANG = 'zh'
    KEYWAKE_TEST_EDGES = [NullString]::Value
    KEYWAKE_TEST_MARKET = $Stage
    KEYWAKE_TEST_BUNDLE = $BundleName
    KEYWAKE_PUBLIC_TEST = if ($Published) { '1' } else { [NullString]::Value }
    KEYWAKE_PRIVATE_DESKTOP = 'KeyWake-Tests-' + [guid]::NewGuid().ToString('N')
}
if ($Hosted) {
    # A fresh distribution no longer has an installed scratchpad.
    $fixture=Join-Path $target $vars.KEYWAKE_PRIVATE_DESKTOP
    New-Item -ItemType Directory -Path $fixture | Out-Null
    Copy-Item -LiteralPath "$target/release/scratchpad.exe","$root/plugins/scratchpad/plugin.json","$root/plugins/scratchpad/locales","$root/plugins/scratchpad/assets" -Destination $fixture -Recurse
}
$saved = @{}
try {
    foreach ($key in $vars.Keys) {
        $saved[$key] = [Environment]::GetEnvironmentVariable($key)
        [Environment]::SetEnvironmentVariable($key, $vars[$key])
    }
    Write-Host "KeyWake $Stage  $log"
    $rounds = if (!$Plugin -and !$Hosted -and !$SearchInput -and $Stage -eq 'official') {3} else {1}
    for ($round=1; $round -le $rounds; $round++) {
    if ($rounds -gt 1) {
        $env:KEYWAKE_EMPTY_PHASE="$round"
        $log=Join-Path $target "choice-cold-$round.log"
        Write-Host $log
    }
    $code = [KeyWakeMarketDesktop]::Run($root, $executable, $log, $Hosted.IsPresent, $Plugin, $SearchInput.IsPresent)
    if ($code -ne 0) { throw "Test exited with code $code. See $log" }
    if (-not $Hosted -and -not (Select-String -LiteralPath $log -SimpleMatch 'test result: ok. 1 passed' -Quiet)) {
        throw "Expected smoke test to pass once. See $log"
    }
    }
} finally {
    foreach ($key in $saved.Keys) {
        [Environment]::SetEnvironmentVariable($key, ($saved[$key] ?? [NullString]::Value))
    }
}
