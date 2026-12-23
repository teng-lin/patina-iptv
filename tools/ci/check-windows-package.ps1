# Synthetic first launch only. Never reuse an installed app or the user's profile.
[CmdletBinding()]
param([string]$InstallerPath, [string]$ScreensArtifact, [switch]$SignedInstaller)
$ErrorActionPreference = 'Stop'
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$renderer = if (Test-Path Env:PATINA_WINDOWS_RENDERER) { $env:PATINA_WINDOWS_RENDERER } else { 'mixed-screens' }
& python -c "import sys; sys.path.insert(0, sys.argv[1]); from mixed.desktop_artifact import validate_release_mode; validate_release_mode('Windows', sys.argv[2], {})" $root $renderer
if ($LASTEXITCODE -ne 0) { throw "Invalid PATINA_WINDOWS_RENDERER: '$renderer'." }
if ([bool]$InstallerPath -ne [bool]$ScreensArtifact) { throw 'Screens smoke requires both installer and artifact paths.' }
if ($ScreensArtifact -and $renderer -ceq 'rust') {
    throw 'Cannot combine PATINA_WINDOWS_RENDERER=rust with -InstallerPath/-ScreensArtifact.'
}
if ($SignedInstaller -and $ScreensArtifact) {
    throw 'Cannot combine -SignedInstaller with -InstallerPath/-ScreensArtifact.'
}
$manifest = $null
$manifestPath = $null
if ($ScreensArtifact) {
    # Only launch the installer produced by the isolated qualification step.
    if ($env:VERSION -notmatch '^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(-alpha\.[1-9][0-9]*|-beta\.[1-9]\d*)?$') {
        throw 'Screens smoke requires the validated workspace VERSION.'
    }
    & python -c "import sys; sys.path.insert(0, sys.argv[1]); from version import android_version_code; android_version_code(sys.argv[2])" (Join-Path $root 'tools/ci') $env:VERSION
    if ($LASTEXITCODE -ne 0) { throw 'Screens smoke VERSION exceeds release allocation.' }
    $cargoVersion = & python -c "import sys,tomllib; print(tomllib.load(open(sys.argv[1],'rb'))['workspace']['package']['version'])" (Join-Path $root 'Cargo.toml')
    if ($LASTEXITCODE -ne 0 -or $env:VERSION -cne $cargoVersion) { throw 'Screens smoke VERSION differs from Cargo.toml.' }
    $expectedInstaller = [IO.Path]::GetFullPath((Join-Path $root "target/windows-screens-qualification/installer/Patina-$env:VERSION-windows-x86_64-setup.exe"))
    $expectedArtifact = [IO.Path]::GetFullPath((Join-Path $root 'target/mixed-desktop-screens-release/artifact.json'))
    if ([IO.Path]::GetFullPath($InstallerPath) -ne $expectedInstaller -or
        [IO.Path]::GetFullPath($ScreensArtifact) -ne $expectedArtifact) {
        throw 'Screens smoke requires the isolated qualification installer and builder manifest.'
    }
    $candidate = Get-Item -LiteralPath $expectedInstaller
    if ($candidate -isnot [IO.FileInfo] -or ($candidate.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Screens installer must be a regular executable file.'
    }
    $manifest = Get-Content -LiteralPath $expectedArtifact -Raw | ConvertFrom-Json
    if ($manifest.profile -ne 'release' -or $manifest.entry -ne 'mixed/Lab.tsx' -or
        $manifest.binary -ne 'patina.exe' -or $manifest.binary_sha256 -cnotmatch '^[a-f0-9]{64}$' -or
        $manifest.debug_assertions -ne $false -or $manifest.opt_level -notin @('1', '2', '3', 's', 'z') -or
        @($manifest.features).Count -ne 1 -or
        $manifest.features -cnotcontains 'mixed-screens') { throw 'Invalid screens release manifest.' }
    $manifestPath = $expectedArtifact
    $installers = @($candidate)
} else {
    $installers = @(Get-ChildItem -Path "$root/dist/Patina-*-windows-x86_64-setup.exe")
    if ($renderer -ceq 'mixed-screens' -and !$SignedInstaller) {
        $defaultArtifact = [IO.Path]::GetFullPath((Join-Path $root 'target/mixed-desktop-screens-release/artifact.json'))
        if (!(Test-Path -LiteralPath $defaultArtifact -PathType Leaf)) {
            throw "Missing screens release manifest: $defaultArtifact (pass -SignedInstaller only for fresh signed release verification)."
        }
        $artifactItem = Get-Item -LiteralPath $defaultArtifact
        if ($artifactItem -isnot [IO.FileInfo] -or ($artifactItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Screens release manifest must be a regular file.'
        }
        $manifest = Get-Content -LiteralPath $defaultArtifact -Raw | ConvertFrom-Json
        if ($manifest.profile -ne 'release' -or $manifest.entry -ne 'mixed/Lab.tsx' -or
            $manifest.binary -ne 'patina.exe' -or $manifest.binary_sha256 -cnotmatch '^[a-f0-9]{64}$' -or
            $manifest.debug_assertions -ne $false -or $manifest.opt_level -notin @('1', '2', '3', 's', 'z') -or
            @($manifest.features).Count -ne 1 -or
            $manifest.features -cnotcontains 'mixed-screens') { throw 'Invalid screens release manifest.' }
        $manifestPath = $defaultArtifact
    }
}
if ($installers.Count -ne 1) { throw 'Expected exactly one Windows release installer.' }
$registration = 'HKCU:/Software/Microsoft/Windows/CurrentVersion/Uninstall/com.hantekllc.iptvrs_is1'
if (Test-Path -LiteralPath $registration) { throw 'Refusing to smoke-test over an existing Patina installation.' }
$scratch = Join-Path $root "target/windows-install-smoke/$([guid]::NewGuid())"
$installed = Join-Path $scratch 'app'
$profile = Join-Path $scratch 'profile'
New-Item -ItemType Directory -Force $profile | Out-Null
$previousProfile = $env:LOCALAPPDATA
$app = $null
$diagnosticErrors = [Collections.Generic.List[string]]::new()
if (!("PatinaPackageWindow" -as [type])) {
    Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class PatinaPackageWindow {
    private delegate bool Visitor(IntPtr window, IntPtr state);
    [DllImport("user32.dll")] private static extern bool EnumWindows(Visitor visitor, IntPtr state);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll")] public static extern IntPtr GetClassLongPtrW(IntPtr window, int index);
    [DllImport("user32.dll", SetLastError = true)] private static extern bool PostMessageW(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);
    public static bool PostClose(IntPtr window, out int error) {
        bool posted = PostMessageW(window, 0x10, IntPtr.Zero, IntPtr.Zero);
        error = posted ? 0 : Marshal.GetLastWin32Error();
        return posted;
    }
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr window);
    public static IntPtr Find(uint process) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((window, state) => {
            uint owner;
            GetWindowThreadProcessId(window, out owner);
            if (owner == process) {
                var name = new StringBuilder(128);
                GetClassName(window, name, name.Capacity);
                if (name.ToString() == "NshWindow") { found = window; return false; }
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }
}
"@
}
try {
    $setup = Start-Process -FilePath $installers[0].FullName -ArgumentList @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/NOICONS', "/DIR=`"$installed`"") -WindowStyle Hidden -Wait -PassThru
    if ($setup.ExitCode -ne 0) { throw "Installer failed: $($setup.ExitCode)" }
    foreach ($file in @('Patina.exe', 'libmpv-2.dll', 'vcruntime140.dll', 'vcruntime140_1.dll', 'LICENSE', 'notices/THIRD-PARTY.html', 'notices/components.json', 'notices/NOTICE-pyatv.md', 'notices/libmpv/licenses', 'notices/libmpv/components.json', 'notices/libmpv/sources.lock.json', 'notices/libmpv/SOURCE.txt', 'notices/libmpv/NOTICE.txt', 'notices/libmpv/build-config')) {
        if (!(Test-Path -LiteralPath (Join-Path $installed $file))) { throw "Installed file missing: $file" }
    }
    # Windows releases include the opt-in VPN engine (PATINA_VPN=0 builds omit it).
    # A package without it, or whose engine cannot load, must fail here.
    $engine = Join-Path $installed 'iptv_tunnel.dll'
    if ($env:PATINA_VPN -ne '0') {
        foreach ($file in @('iptv_tunnel.dll', 'notices/native-crypto/BoringSSL-LICENSE.txt', 'notices/native-crypto/AWS-LC-LICENSE.txt')) {
            $path = Join-Path $installed $file
            if (!(Test-Path -LiteralPath $path) -or (Get-Item -LiteralPath $path).Length -eq 0) { throw "Installed VPN engine file missing or empty: $file" }
        }
        if (!("PatinaEngineProbe" -as [type])) {
            Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class PatinaEngineProbe {
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] private static extern IntPtr LoadLibraryExW(string name, IntPtr file, uint flags);
    [DllImport("kernel32.dll", CharSet = CharSet.Ansi, SetLastError = true)] private static extern IntPtr GetProcAddress(IntPtr module, string name);
    [DllImport("kernel32.dll")] private static extern bool FreeLibrary(IntPtr module);
    // The flags the app loads it with: the DLL's own directory and System32, never PATH.
    public static string Probe(string path) {
        IntPtr module = LoadLibraryExW(path, IntPtr.Zero, 0x1000 | 0x100);
        if (module == IntPtr.Zero) { return "load failed: " + Marshal.GetLastWin32Error(); }
        try {
            return GetProcAddress(module, "patina_tunnel_v1") == IntPtr.Zero ? "patina_tunnel_v1 is not exported" : "ok";
        } finally { FreeLibrary(module); }
    }
}
"@
        }
        $probe = [PatinaEngineProbe]::Probe($engine)
        if ($probe -ne 'ok') { throw "Installed VPN engine is unusable: $probe" }
    } elseif (Test-Path -LiteralPath $engine) {
        throw 'Unexpected VPN engine in a package built without it.'
    }
    if ((Get-Content -LiteralPath (Join-Path $installed 'patina-package') -Raw) -cne 'exe') {
        throw 'Installed package format marker is missing or incorrect.'
    }
    $runtimePin = Get-Content -LiteralPath "$root/tools/mpv-runtime/runtime.json" -Raw | ConvertFrom-Json
    $runtimeInventory = Get-Content -LiteralPath (Join-Path $installed 'notices/libmpv/components.json') -Raw | ConvertFrom-Json
    $dllHash = (Get-FileHash -LiteralPath (Join-Path $installed 'libmpv-2.dll') -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($dllHash -ne $runtimePin.dll_sha256 -or $dllHash -ne $runtimeInventory.build.dll_sha256) { throw 'Installed libmpv does not match pinned source inventory.' }
    foreach ($pair in @(@('libEGL.dll', 'egl_dll_sha256'), @('libGLESv2.dll', 'gles_dll_sha256'))) {
        $name, $key = $pair[0], $pair[1]
        $expected = $runtimePin.$key
        $installedPath = Join-Path $installed $name
        if ($expected) {
            if (!(Test-Path -LiteralPath $installedPath)) { throw "Installed file missing: $name" }
            $actual = (Get-FileHash -LiteralPath $installedPath -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($actual -ne $expected -or $actual -ne $runtimeInventory.build.$key) { throw "Installed $name does not match pinned source inventory." }
        } elseif (Test-Path -LiteralPath $installedPath) {
            throw "Unexpected unpinned $name in installed package."
        }
    }
    & python "$PSScriptRoot/check-windows-icon.py" (Join-Path $installed 'Patina.exe')
    if ($LASTEXITCODE -ne 0) { throw 'Installed icon is missing.' }
    $installedHash = (Get-FileHash -LiteralPath (Join-Path $installed 'Patina.exe') -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($manifest) {
        if ($installedHash -cne $manifest.binary_sha256) { throw 'Installed executable differs from the verified screens artifact.' }
    }
    $inspectArgs = @("$root/mixed/windows/preflight.py", 'inspect-installed', (Join-Path $installed 'Patina.exe'), '--renderer', $renderer)
    if ($manifestPath) { $inspectArgs += @('--release-artifact', $manifestPath) }
    & python @inspectArgs
    if ($LASTEXITCODE -ne 0) { throw "Installed Patina.exe failed $renderer renderer verification." }
    $env:LOCALAPPDATA = $profile
    $app = Start-Process -FilePath (Join-Path $installed 'Patina.exe') -WorkingDirectory $installed -WindowStyle Hidden -PassThru
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    do {
        Start-Sleep -Milliseconds 250
        $app.Refresh()
        if ($app.HasExited) { throw "Installed app exited during startup: $($app.ExitCode)" }
        $window = [PatinaPackageWindow]::Find($app.Id)
    } while ($window -eq [IntPtr]::Zero -and [DateTime]::UtcNow -lt $deadline)
    if ($window -eq [IntPtr]::Zero) { throw 'Installed app did not create a window.' }
    if ([PatinaPackageWindow]::GetClassLongPtrW($window, -14) -eq [IntPtr]::Zero) { throw 'App window has no icon.' }
    if ($renderer -ceq 'mixed-screens') {
        # HWND creation alone does not establish app-root readiness.
        $log = Join-Path $profile 'Patina/diagnostics/patina.log'
        $phases = @('rust root', 'settings loaded', 'store opened', 'splash hidden')
        $observed = @()
        $startupDeadline = [DateTime]::UtcNow.AddSeconds(45)
        do {
            $app.Refresh()
            if ($app.HasExited) { break }
            if (Test-Path -LiteralPath $log) {
                $contents = Get-Content -LiteralPath $log -Raw
                $observed = @($phases | Where-Object { $contents -like "*iptv startup: $_ +*" })
            }
            if ($observed.Count -eq $phases.Count) { break }
            Start-Sleep -Milliseconds 250
        } while ([DateTime]::UtcNow -lt $startupDeadline)
        [ordered]@{
            renderer = $renderer
            exe_sha256 = $installedHash
            expected_sha256 = if ($manifest) { $manifest.binary_sha256 } else { $null }
            entry = if ($manifest) { $manifest.entry } else { 'mixed/Lab.tsx' }
            observed = $observed
            expected = $phases
            process_exited = $app.HasExited
        } | ConvertTo-Json | Set-Content (Join-Path $scratch 'diagnostic-startup.json')
        if ($app.HasExited -or $observed.Count -ne $phases.Count) { throw 'Installed mixed-screens startup did not reach the required phases.' }
    }
    [uint32]$windowOwner = 0
    $windowThread = [PatinaPackageWindow]::GetWindowThreadProcessId($window, [ref]$windowOwner)
    $closeStarted = [DateTime]::UtcNow.ToString('o')
    $closeClock = [Diagnostics.Stopwatch]::StartNew()
    [int]$postError = 0
    $posted = [PatinaPackageWindow]::PostClose($window, [ref]$postError)
    # Preserve the original short circuit and ten-second wait. Do not retry a
    # failed post or mistake HWND creation for app-root readiness.
    $exited = if ($posted) { $app.WaitForExit(10000) } else { $false }
    $closeClock.Stop()
    $app.Refresh()
    $hasExitedAfterWait = $app.HasExited
    $exitCodeAfterWait = if ($hasExitedAfterWait) { $app.ExitCode } else { $null }
    $windowStillExists = [PatinaPackageWindow]::IsWindow($window)
    $observedAfterWait = [DateTime]::UtcNow.ToString('o')
    [uint32]$ownerAfterWait = 0
    $threadAfterWait = [PatinaPackageWindow]::GetWindowThreadProcessId($window, [ref]$ownerAfterWait)
    try {
        $head = & git -C $root rev-parse HEAD
        if ($LASTEXITCODE -ne 0) { throw 'Could not identify the app checkout.' }
        $nshHead = $null
        $nshDirectory = Join-Path (Split-Path $root -Parent) 'nsh-patina'
        # Release verification installs an artifact without an NSH checkout.
        if (Test-Path -LiteralPath $nshDirectory) {
            $nshHead = & git -C $nshDirectory rev-parse HEAD
            if ($LASTEXITCODE -ne 0) { throw 'Could not identify the available NSH checkout.' }
            $nshHead = $nshHead.Trim()
        }
        $close = [ordered]@{
            head = $head.Trim()
            nsh_pin = (Get-Content "$root/nsh.rev" -Raw).Trim()
            nsh_head = $nshHead
            image_os = $env:ImageOS; image_version = $env:ImageVersion
            exe_sha256 = (Get-FileHash (Join-Path $installed 'Patina.exe') -Algorithm SHA256).Hash.ToLowerInvariant()
            runtime_sha256 = $dllHash; process = $app.Id; window = $window.ToInt64()
            window_owner = $windowOwner; window_thread = $windowThread; close_started_at = $closeStarted
            posted = $posted; post_error = if ($posted) { $null } else { $postError }; wait_exited = $exited
            elapsed_ms = $closeClock.ElapsedMilliseconds; has_exited = $hasExitedAfterWait
            observed_after_wait_at = $observedAfterWait
            window_still_exists = $windowStillExists
            window_owner_after_wait = $ownerAfterWait; window_thread_after_wait = $threadAfterWait
            exit_code = $exitCodeAfterWait
        }
        $close | ConvertTo-Json | Set-Content (Join-Path $scratch 'diagnostic-close.json')
        Write-Host "Installed close observation: $($close | ConvertTo-Json -Compress)"
    } catch {
        $diagnosticErrors.Add("Close observation: $($_.Exception.Message)")
        Write-Warning $diagnosticErrors[$diagnosticErrors.Count - 1]
    }
    if (!$posted) { throw "Installed app did not close cleanly: WM_CLOSE post failed (Win32 error $postError)." }
    if (!$exited) { throw 'Installed app did not close cleanly: WM_CLOSE posted, process did not exit within 10000 ms.' }
    if ($app.ExitCode -ne 0) { throw "Installed app exit code: $($app.ExitCode)" }
    # A sentinel verifies uninstall never removes the application's data directory.
    $data = Join-Path $profile 'Patina'
    New-Item -ItemType Directory -Force $data | Out-Null
    Set-Content -LiteralPath (Join-Path $data 'synthetic-settings.txt') -Value 'synthetic settings'
} finally {
    $env:LOCALAPPDATA = $previousProfile
    try {
        if ($app -and !$app.HasExited) {
            try { $app.Kill() }
            catch { if (!$app.HasExited) { throw } }
            $app.WaitForExit()
        }
    } catch {
        $diagnosticErrors.Add("Process cleanup: $($_.Exception.Message)")
        Write-Warning $diagnosticErrors[$diagnosticErrors.Count - 1]
    }
    $uninstaller = Join-Path $installed 'unins000.exe'
    if (Test-Path -LiteralPath $uninstaller) {
        $remove = Start-Process -FilePath $uninstaller -ArgumentList @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART') -WindowStyle Hidden -Wait -PassThru
        if ($remove.ExitCode -ne 0) { throw "Uninstall failed: $($remove.ExitCode)" }
    }
}
if (Test-Path -LiteralPath (Join-Path $installed 'Patina.exe')) { throw 'Uninstall left the app binary.' }
if (!(Test-Path -LiteralPath (Join-Path $profile 'Patina/synthetic-settings.txt'))) { throw 'Uninstall removed user data.' }
if (Test-Path -LiteralPath $registration) { throw 'Uninstall left its registration.' }
if ($diagnosticErrors.Count) { throw "Installer checks passed, but diagnostic capture failed: $($diagnosticErrors -join '; ')" }
Write-Host 'Windows installer: installation, icon, launch, clean exit and uninstall passed.'
