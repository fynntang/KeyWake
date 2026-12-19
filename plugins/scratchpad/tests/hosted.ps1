#requires -Version 7.3
# Run in an interactive Windows session with a built plugin directory.
# The host never shows its form. Input goes only to its own scratchpad process.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$PluginDir)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (-not $IsWindows) { throw 'This integration test requires Windows.' }
$plugin = (Resolve-Path -LiteralPath $PluginDir).Path
$exe = (Get-Item -LiteralPath (Join-Path $plugin 'scratchpad.exe')).FullName
$manifest = Get-Content -LiteralPath (Join-Path $plugin 'plugin.json') -Raw | ConvertFrom-Json
if ($manifest.id -cne 'scratchpad' -or $manifest.protocol -ne 1) { throw 'Wrong plugin manifest.' }
$zh = Get-Content -LiteralPath (Join-Path $plugin 'locales/zh.json') -Raw | ConvertFrom-Json
$en = Get-Content -LiteralPath (Join-Path $plugin 'locales/en.json') -Raw | ConvertFrom-Json

Add-Type -AssemblyName System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;

public static class ScratchpadProbe {
    delegate bool Visit(IntPtr hwnd, IntPtr arg);
    [DllImport("user32")] static extern bool EnumThreadWindows(int tid, Visit visit, IntPtr arg);
    [DllImport("user32")] static extern IntPtr GetWindow(IntPtr hwnd, uint relation);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
    [DllImport("user32", CharSet=CharSet.Unicode)]
    static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int capacity);
    [DllImport("user32", CharSet=CharSet.Unicode)]
    static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint msg, IntPtr w, IntPtr l,
        uint flags, uint timeout, out IntPtr result);
    [DllImport("user32", CharSet=CharSet.Unicode)]
    static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);

    static bool Matches(IntPtr hwnd, Process child, IntPtr owner) {
        return !child.HasExited && GetWindowThreadProcessId(hwnd, out int pid) != 0
            && pid == child.Id && GetWindow(hwnd, 4 /* GW_OWNER */) == owner;
    }

    public static IntPtr Find(Process child, IntPtr owner) {
        IntPtr target = IntPtr.Zero;
        foreach (ProcessThread thread in child.Threads) {
            EnumThreadWindows(thread.Id, (hwnd, _) => {
                if (Matches(hwnd, child, owner)) target = hwnd;
                return target == IntPtr.Zero;
            }, IntPtr.Zero);
            if (target != IntPtr.Zero) return target;
        }
        throw new Exception("Ready without a window owned by the test host.");
    }

    public static string Title(IntPtr hwnd) {
        var text = new StringBuilder(256);
        GetWindowText(hwnd, text, text.Capacity);
        return text.ToString();
    }

    static void Send(Process child, IntPtr hwnd, IntPtr owner, uint message, int value) {
        if (!Matches(hwnd, child, owner)) throw new Exception("Wrong process or window owner.");
        if (SendMessageTimeout(hwnd, message, (IntPtr)value, (IntPtr)1, 2, 1500, out _) == IntPtr.Zero)
            throw new Exception("Scratchpad stopped responding.");
    }
    public static void Type(Process child, IntPtr hwnd, IntPtr owner, string input) {
        foreach (char c in input) Send(child, hwnd, owner, 0x102 /* WM_CHAR */, c);
    }
    public static void Enter(Process child, IntPtr hwnd, IntPtr owner) {
        // GPUI dispatches Enter from its message queue, filtering control
        // characters out of WM_CHAR. Target only the test editor.
        if (!Matches(hwnd, child, owner)
            || !PostMessage(hwnd, 0x100 /* WM_KEYDOWN */, (IntPtr)13, (IntPtr)0x001c0001)
            || !PostMessage(hwnd, 0x101 /* WM_KEYUP */, (IntPtr)13, (IntPtr)unchecked((int)0xc01c0001)))
            throw new Exception("Could not send Enter to the test window.");
    }
    public static void CloseDetached(Process child, IntPtr hwnd) {
        Send(child, hwnd, IntPtr.Zero, 0x10 /* WM_CLOSE */, 0);
    }
}
'@

function Wait-Scratchpad([scriptblock]$Condition, [string]$What, [int]$Limit = 10000) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while (-not (& $Condition)) {
        if ($timer.ElapsedMilliseconds -gt $Limit) { throw "Timed out waiting for $What." }
        [Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 8
    }
}

function Send-Frame($Message) {
    $json = @{version=1; message=$Message} | ConvertTo-Json -Depth 5 -Compress
    $child.StandardInput.WriteLine($json)
    $child.StandardInput.Flush()
}

function Assert-Frame($Expected) {
    $read = $child.StandardOutput.ReadLineAsync()
    Wait-Scratchpad { $read.IsCompleted } "event '$Expected'"
    $line = $read.GetAwaiter().GetResult()
    if ($null -eq $line) { throw "Unexpected EOF, expected '$Expected'." }
    $frame = $line | ConvertFrom-Json
    if ($frame.version -ne 1 -or $frame.message -cne $Expected) {
        throw "Expected '$Expected', received '$line'."
    }
}

function Read-PageJson([string]$Path) {
    # Polling must not lock out atomic replacement on Windows.
    $share = [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete
    $stream = [IO.File]::Open($Path, 'Open', 'Read', $share)
    try {
        $reader = [IO.StreamReader]::new($stream)
        try {
            ConvertFrom-Json -InputObject $reader.ReadToEnd() -NoEnumerate
        } finally { $reader.Dispose() }
    } finally { $stream.Dispose() }
}

function Assert-Page([string]$Data, [string]$Text, [string]$Results, [long]$Previous = 0, [switch]$Autosave) {
    $path = Join-Path $Data 'scratchpad/draft.json'
    $history = Join-Path $Data 'scratchpad/history.json'
    $label = ConvertTo-Json -InputObject $Text -Compress
    if ($Autosave) {
        # Check both files while the editor is still open. The timer is 200 ms,
        # with extra time allowed for scheduling and the two atomic writes.
        $elapsed = [Diagnostics.Stopwatch]::StartNew()
        Start-Sleep -Milliseconds 200
        Wait-Scratchpad {
            (Test-Path -LiteralPath $path) -and (Test-Path -LiteralPath $history) -and
            (Read-PageJson $path).text -ceq $Text -and (Read-PageJson $history)[0].text -ceq $Text
        } "draft and history autosave of $label" 3000
        if ($child.HasExited) { throw "Unexpected exit before autosave of $label." }
    }
    $draft = Read-PageJson $path
    if ($draft.revision -isnot [long] -or $draft.revision -le $Previous -or $draft.text -cne $Text) {
        throw "Draft mismatch for $label. Got '$($draft.text)' at revision $($draft.revision)."
    }
    $entries = Read-PageJson $history
    if ($entries.Count -ne 1 -or $entries[0].text -cne $Text -or
        (ConvertTo-Json -InputObject $entries[0].results -Compress) -cne $Results) {
        throw "Expected one history entry for $label with results $Results. Got $(ConvertTo-Json -InputObject $entries -Compress)."
    }
    if ([string]::IsNullOrEmpty($draft.page) -or $entries[0].page -cne $draft.page -or
        ($pages.ContainsKey($Data) -and $pages[$Data] -cne $draft.page)) {
        throw "Draft and history must retain one page ID for $label."
    }
    $pages[$Data] = $draft.page
    if ($Autosave) {
        Write-Host "PASS  While open ($($elapsed.ElapsedMilliseconds) ms), revision $($draft.revision), one history entry for $label"
    }
    return $draft.revision
}

function Get-PageFingerprint([string]$Data) {
    foreach ($name in 'draft.json', 'history.json') {
        $path = Join-Path $Data "scratchpad/$name"
        (Get-Item -LiteralPath $path).LastWriteTimeUtc.Ticks
        (Get-FileHash -LiteralPath $path).Hash
    }
}

function Invoke-Scratchpad([string]$Data, [string]$Mode, [string]$Text, $Expected, [scriptblock]$WhileOpen) {
    $info = [Diagnostics.ProcessStartInfo]::new($exe)
    $info.WorkingDirectory = $plugin
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.WindowStyle = 'Hidden'
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
    $info.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
    $info.Environment['KEYWAKE_DATA_DIR'] = $Data
    $info.Environment['KEYWAKE_PLUGIN_DATA_DIR'] = Join-Path $Data 'scratchpad'
    $info.Environment['KEYWAKE_LANG'] = 'zh'
    $info.Environment['KEYWAKE_THEME'] = 'light'
    [void]$info.Environment.Remove('KEYWAKE_LOCALES_DIR')
    if ($Mode -eq 'preview') {
        $info.ArgumentList.Add('--keywake-preview-v1')
    } else {
        $info.ArgumentList.Add('--keywake-v1')
        $info.ArgumentList.Add($owner.ToString())
        $info.ArgumentList.Add('calculator')
    }
    $child = [Diagnostics.Process]::Start($info)
    try {
        if ($Mode -eq 'preview') {
            Send-Frame $Text
            Assert-Frame $Expected
        } else {
            Assert-Frame 'ready'
            $hwnd = [ScratchpadProbe]::Find($child, $owner)
            if ($Mode -ne 'preload') {
                Send-Frame 'focus'
                Assert-Frame 'running'
                Send-Frame @{configure=@{language='en'; theme='dark'}}
                Wait-Scratchpad { [ScratchpadProbe]::Title($hwnd) -ceq $en.title } 'English title'
                Send-Frame @{configure=@{language='zh'; theme='light'}}
                Wait-Scratchpad { [ScratchpadProbe]::Title($hwnd) -ceq $zh.title } 'Chinese title'
                # Allow GPUI to install the first input handler. Unless testing
                # autosave, request shutdown immediately after the final character.
                Start-Sleep -Milliseconds 180
                if ($Mode -eq 'close') {
                    [ScratchpadProbe]::Type($child, $hwnd, $owner, $Text.Substring(0,1))
                    Send-Frame @{background=@{quit_if_clean=$true}}
                    Assert-Frame 'background'
                    Send-Frame 'focus'
                    Assert-Frame 'running'
                    Start-Sleep -Milliseconds 100
                    $Text = $Text.Substring(1)
                }
                [ScratchpadProbe]::Type($child, $hwnd, $owner, $Text)
                if ($WhileOpen) { & $WhileOpen }
            }
            if ($Mode -eq 'detach') {
                Send-Frame 'detach'
                Assert-Frame 'detached'
                $child.StandardInput.Close()
                Start-Sleep -Milliseconds 200
                [ScratchpadProbe]::Type($child, $hwnd, [IntPtr]::Zero, '2')
                [ScratchpadProbe]::CloseDetached($child, $hwnd)
            } else {
                if ($Mode -ne 'eof') { Send-Frame 'close' }
                $child.StandardInput.Close()
                Assert-Frame 'closed'
            }
        }
        Wait-Scratchpad { $child.HasExited } "process exit ($Mode)" 2000
        if ($child.ExitCode -ne 0) { throw "Scratchpad exited with $($child.ExitCode)." }
        if ($child.StandardOutput.ReadToEnd()) { throw 'Unexpected protocol output.' }
    } finally {
        # Clean up only a failed test process, never an existing user session.
        if (-not $child.HasExited) { $child.Kill(); $child.WaitForExit() }
        $child.Dispose()
    }
}

$root = [IO.Directory]::CreateTempSubdirectory('keywake-hosted-').FullName
$pages = @{}
Write-Output "Isolated test data in $root"
$form = [Windows.Forms.Form]::new()
try {
    $form.ShowInTaskbar = $false
    $form.StartPosition = 'Manual'
    $form.SetBounds(-16000, -16000, 800, 540)
    $owner = $form.Handle
    $data = Join-Path $root 'clean'
    Invoke-Scratchpad $data preload
    Invoke-Scratchpad $data preview '(32+8)/2' '20'
    Invoke-Scratchpad $data preview '1/0' $zh.division_by_zero
    Invoke-Scratchpad $data preview 'a+1' $null
    foreach ($name in 'draft.json', 'history.json') {
        if (Test-Path -LiteralPath (Join-Path $data "scratchpad/$name")) {
            throw "A clean preload or preview unexpectedly created $name."
        }
    }
    Write-Output 'PASS  Clean preload and arithmetic-only preview'
    foreach ($case in @(
        @{ mode='digit'; text='1'; results='["1"]' }
        @{ mode='note'; text='随手备注'; results='[null]' }
        @{ mode='close'; text='100*'; results='[null]' }
        @{ mode='eof'; text='数量=100*'; results='[null]' }
        @{ mode='math'; text='金额=det({1,2;3,4})+num("0xA")+sin(90°)'; results='["9"]' }
        @{ mode='detach'; text='100*'; results='["200"]' }
    )) {
        $data = Join-Path $root $case.mode
        Invoke-Scratchpad $data $case.mode $case.text
        $expected = if ($case.mode -eq 'detach') { '100*2' } else { $case.text }
        $revision = Assert-Page $data $expected $case.results
        Write-Output "PASS  $($case.mode) saved '$expected' at revision $revision, one history entry with $($case.results)"
    }
    # Reopen the same detached page on the same local day.
    $before = Get-PageFingerprint $data
    Invoke-Scratchpad $data preload
    Invoke-Scratchpad $data preview '12+3' '15'
    if (Compare-Object $before (Get-PageFingerprint $data)) {
        throw 'An unedited preload or preview rewrote the draft or history.'
    }
    Write-Output 'PASS  Preload and preview left draft and history unchanged'
    Invoke-Scratchpad $data reopen '9'
    [void](Assert-Page $data '100*29' '["2900"]' $revision)
    Write-Output 'PASS  Reopened at end of 100*2, appended 9, same-day history count stayed at one'

    $data = Join-Path $root 'trailing-close'
    Invoke-Scratchpad $data trailing '1' -WhileOpen {
        [ScratchpadProbe]::Enter($child, $hwnd, $owner)
        [ScratchpadProbe]::Enter($child, $hwnd, $owner)
        # Allow the queued keystrokes to dispatch, still within the debounce interval.
        Start-Sleep -Milliseconds 70
    }
    [void](Assert-Page $data "1`n`n" '["1",null,null]')
    Write-Output 'PASS  Close after two queued Enter presses saved both final empty lines'

    $data = Join-Path $root 'note-auto'
    Invoke-Scratchpad $data autosave '纯备注' -WhileOpen {
        [void](Assert-Page $data '纯备注' '[null]' -Autosave)
    }
    [void](Assert-Page $data '纯备注' '[null]')

    $data = Join-Path $root 'autosave'
    Invoke-Scratchpad $data autosave '1' -WhileOpen {
        $r = Assert-Page $data '1' '["1"]' -Autosave
        [ScratchpadProbe]::Type($child, $hwnd, $owner, '00*')
        $r = Assert-Page $data '100*' '[null]' $r -Autosave
        [ScratchpadProbe]::Enter($child, $hwnd, $owner)
        [ScratchpadProbe]::Enter($child, $hwnd, $owner)
        [void](Assert-Page $data "100*`n`n" '[null,null,null]' $r -Autosave)
    }
    $revision = Assert-Page $data "100*`n`n" '[null,null,null]'
    Invoke-Scratchpad $data reopen '7'
    [void](Assert-Page $data "100*`n`n7" '[null,null,"7"]' $revision)
    Write-Output 'PASS  Both trailing line breaks survived close and reopen, typed on row 3, one local-day history entry'
} finally {
    $form.Dispose()
}
