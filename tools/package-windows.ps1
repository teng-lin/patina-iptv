[CmdletBinding()]
param(
    [switch]$SkipBuild,
    [string]$ScreensArtifactDir,
    [string]$ScreensDepInfo,
    [string]$QualificationDir
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
    $version = (& python -c "import tomllib; print(tomllib.load(open('Cargo.toml','rb'))['workspace']['package']['version'])").Trim()
    if ($LASTEXITCODE -ne 0 -or $version -notmatch '^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(-alpha\.[1-9][0-9]*|-beta\.[1-9]\d*)?$') { throw 'Installer needs a MAJOR.MINOR.PATCH[-alpha.N|-beta.N] workspace version.' }
    & python -c "import sys; sys.path.insert(0, 'tools/ci'); from version import android_version_code; android_version_code(sys.argv[1])" $version
    if ($LASTEXITCODE -ne 0) { throw 'Installer version exceeds release allocation.' }
    if ($env:VERSION -and $env:VERSION -ne $version) { throw 'Release VERSION differs from Cargo.toml.' }
    if (!$env:PATINA_VPN) { $env:PATINA_VPN = '1' }
    $renderer = if (Test-Path Env:PATINA_WINDOWS_RENDERER) { $env:PATINA_WINDOWS_RENDERER } else { 'mixed-screens' }
    & python -c "import sys; from mixed.desktop_artifact import validate_release_mode; validate_release_mode('Windows', sys.argv[1])" $renderer
    if ($LASTEXITCODE -ne 0) { throw "Invalid PATINA_WINDOWS_RENDERER or build environment for '$renderer'." }
    $qualification = [bool]($ScreensArtifactDir -or $ScreensDepInfo -or $QualificationDir)
    if ($qualification -and $renderer -ceq 'rust') {
        throw 'Cannot combine PATINA_WINDOWS_RENDERER=rust with explicit screens qualification paths.'
    }
    $screens = $qualification -or ($renderer -ceq 'mixed-screens')
    $targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
    if (!$qualification) {
        $distDir = Join-Path $root 'dist'
        $expectedInstallerName = "Patina-$version-windows-x86_64-setup.exe"
        $targetInstaller = Join-Path $distDir $expectedInstallerName
        if (Test-Path -LiteralPath $distDir -PathType Container) {
            $otherInstallers = @(Get-ChildItem -LiteralPath $distDir -Filter 'Patina-*-windows-x86_64-setup.exe' -File |
                Where-Object { $_.Name -cne $expectedInstallerName })
            if ($otherInstallers.Count -gt 0) {
                throw "Stale Windows installer for another version exists in dist: $($otherInstallers.Name -join ', ')"
            }
            if (Test-Path -LiteralPath $targetInstaller -PathType Leaf) {
                Remove-Item -LiteralPath $targetInstaller -Force
            }
        }
    }
    if ($screens) {
        if ($qualification) {
            if ($SkipBuild -or !$ScreensArtifactDir -or !$ScreensDepInfo -or !$QualificationDir) {
                throw 'Screens qualification requires all three paths and cannot use SkipBuild.'
            }
            $ScreensArtifactDir = (Resolve-Path -LiteralPath $ScreensArtifactDir).Path
            $ScreensDepInfo = (Resolve-Path -LiteralPath $ScreensDepInfo).Path
            $QualificationDir = [IO.Path]::GetFullPath($QualificationDir)
            if (Test-Path -LiteralPath $QualificationDir) { throw 'Qualification directory must be fresh.' }
            # The explicit artifact path skips build-windows.ps1, so refresh the
            # same checksum-pinned runtime that the native build would fetch.
            & "$PSScriptRoot/fetch-mpv-windows.ps1"
        }
        if (!$qualification) {
            if ($SkipBuild) {
                throw 'Mixed-screens Windows packaging cannot use -SkipBuild; set PATINA_WINDOWS_RENDERER=rust for a prebuilt Rust-native binary.'
            }
            if (Test-Path 'C:/Strawberry/perl/bin/perl.exe') {
                $env:PATH = "C:\Strawberry\perl\bin;C:\Strawberry\c\bin;$env:PATH"
            }
            if (!(Get-Command perl -ErrorAction SilentlyContinue)) {
                throw 'Install Strawberry Perl and put its perl/bin directory on PATH (SQLCipher builds OpenSSL).'
            }
            & "$PSScriptRoot/fetch-mpv-windows.ps1"
            if (!$env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = $targetDir }
            if (!$env:CMAKE_GENERATOR -and (Get-Command ninja -ErrorAction SilentlyContinue)) {
                $env:CMAKE_GENERATOR = 'Ninja'
            }
            if (!$env:NSH_CLI) {
                $env:NSH_CLI = Join-Path (Split-Path $root -Parent) 'nsh-patina/target/release/nsh.exe'
            }
            if (!(Test-Path -LiteralPath $env:NSH_CLI -PathType Leaf)) {
                & python "$PSScriptRoot/ci/nsh-release.py" fetch-cli $env:NSH_CLI --platform Windows-X64
                if ($LASTEXITCODE -ne 0) { throw 'Pinned Windows NSH CLI unavailable.' }
            }
            $nshRev = (Get-Content -LiteralPath (Join-Path $root 'nsh.rev') -Raw).Trim()
            $nshVersion = (& $env:NSH_CLI --version | Out-String).Trim()
            if ($LASTEXITCODE -ne 0 -or $nshVersion -notmatch '^nsh \S+ \(([0-9a-f]{7,40})(?:\s|\))' -or !$nshRev.StartsWith($Matches[1])) {
                throw "NSH CLI does not match nsh.rev ($nshRev): $nshVersion"
            }
            & python "$root/mixed/check-features.py" --target x86_64-pc-windows-msvc --tier mixed-screens --online
            if ($LASTEXITCODE -ne 0) { throw 'Mixed-screens feature graph failed.' }
            & python "$root/mixed/build_desktop.py" --release
            if ($LASTEXITCODE -ne 0) { throw 'Mixed-screens release build failed.' }
            $ScreensArtifactDir = Join-Path $root 'target/mixed-desktop-screens-release'
            $ScreensDepInfo = Join-Path $env:CARGO_TARGET_DIR 'release/iptv-app.d'
        }
        $exe = Join-Path $ScreensArtifactDir 'patina.exe'
        $bundle = Join-Path $ScreensArtifactDir 'bundle.js'
        $artifact = Join-Path $ScreensArtifactDir 'artifact.json'
        foreach ($path in @($exe, $bundle, $artifact, $ScreensDepInfo)) {
            if (!(Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing screens evidence: $path" }
        }
    } else {
        if (!$SkipBuild) {
            & "$PSScriptRoot/build-windows.ps1" -Release
        }
        $exe = Join-Path $targetDir 'release/iptv-app.exe'
    }
    & python "$PSScriptRoot/ci/check-windows-icon.py" $exe
    if ($LASTEXITCODE -ne 0) { throw 'Executable icon verification failed.' }
    $compiler = & "$PSScriptRoot/ci/setup-inno.ps1"
    $stage = Join-Path $root "target/windows-package/$([guid]::NewGuid())/Patina"
    if ($qualification) { $stage = Join-Path $QualificationDir 'Patina' }
    New-Item -ItemType Directory -Force $stage | Out-Null
    [IO.File]::WriteAllText((Join-Path $stage 'patina-package'), 'exe')
    Copy-Item -LiteralPath $exe -Destination (Join-Path $stage 'Patina.exe')
    Copy-Item -LiteralPath (Join-Path $root 'target/mpv/libmpv-2.dll') -Destination $stage
    foreach ($angleDll in @('libEGL.dll', 'libGLESv2.dll')) {
        $src = Join-Path $root "target/mpv/$angleDll"
        if (Test-Path $src) {
            Copy-Item -LiteralPath $src -Destination $stage
        }
    }
    Copy-Item -LiteralPath (Join-Path $root 'crates/iptv-app/icon.ico') -Destination $stage
    # Windows releases include the opt-in VPN engine (off by default). It is its
    # own DLL, loaded by full path beside Patina.exe, so its BoringSSL never
    # joins SQLCipher's OpenSSL image in the app.
    if ($env:PATINA_VPN -eq '1') {
        if (Test-Path 'C:/Strawberry/perl/bin/perl.exe') {
            $env:PATH = "C:\Strawberry\perl\bin;C:\Strawberry\c\bin;$env:PATH"
        }
        # BoringSSL builds with CMake. The cmake crate asks vswhere for the newest Visual
        # Studio ("Visual Studio 18 2026" on the runner), a generator the runner's CMake
        # does not have. Ninja needs no generator name; it runs in the MSVC environment
        # the cc crate finds.
        $ninja = Get-Command ninja -ErrorAction SilentlyContinue
        if (!$ninja) { throw 'Ninja is required to build the VPN engine (BoringSSL).' }
        $overrides = @{
            CARGO_PROFILE_RELEASE_OPT_LEVEL = 's'
            CARGO_PROFILE_RELEASE_STRIP = 'symbols'
            CARGO_PROFILE_RELEASE_LTO = 'false'
            CMAKE_GENERATOR = 'Ninja'
        }
        $previous = @{}
        foreach ($name in $overrides.Keys) {
            $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
        }
        try {
            foreach ($name in $overrides.Keys) {
                [Environment]::SetEnvironmentVariable($name, $overrides[$name], 'Process')
            }
            & cargo build --locked --release -p iptv-tunnel
            if ($LASTEXITCODE -ne 0) { throw 'VPN engine build failed.' }
        } finally {
            foreach ($name in $overrides.Keys) {
                [Environment]::SetEnvironmentVariable($name, $previous[$name], 'Process')
            }
        }
        $targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
        Copy-Item -LiteralPath (Join-Path $targetDir 'release/iptv_tunnel.dll') -Destination $stage
    }
    # App-local VC runtime: installation must not require Visual Studio or elevation.
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    $vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    $runtime = Get-ChildItem -Path "$vs/VC/Redist/MSVC/*/x64/Microsoft.VC143.CRT" -Directory |
        Sort-Object FullName -Descending | Select-Object -First 1
    if (!$runtime) { throw 'Visual C++ x64 redistributable runtime is missing.' }
    foreach ($name in @('vcruntime140.dll', 'vcruntime140_1.dll')) {
        Copy-Item -LiteralPath (Join-Path $runtime.FullName $name) -Destination $stage
    }
    $noticeArgs = @()
    if ($screens) { $noticeArgs += '--screens' }
    & python "$PSScriptRoot/ci/windows-notices.py" $stage @noticeArgs
    if ($LASTEXITCODE -ne 0) { throw 'Windows package notices failed.' }
    $out = Join-Path $root 'dist'
    $preflight = "$root/mixed/windows/preflight.py"
    $vpnArgs = @()
    if ($env:PATINA_VPN -eq '0') { $vpnArgs += '--no-vpn' }
    if ($screens) {
        $evidence = & python $preflight inspect-stage $stage @vpnArgs --screens --release-artifact $artifact --bundle $bundle --dep-info $ScreensDepInfo --tsx-source-dir "$root/mixed" --json
        $status = $LASTEXITCODE
        if ($qualification) { $evidence | Set-Content (Join-Path $QualificationDir 'preflight.json') }
        if ($status -ne 0) { throw 'Mixed-screens stage preflight failed.' }
        # This invocation must return the inspector's expected nonzero status.
        $previousNativeErrorPreference = $PSNativeCommandUseErrorActionPreference
        try {
            $PSNativeCommandUseErrorActionPreference = $false
            $negative = & python $preflight inspect-stage $stage @vpnArgs --bundle $bundle --dep-info $ScreensDepInfo --json
            $status = $LASTEXITCODE
        } finally {
            $PSNativeCommandUseErrorActionPreference = $previousNativeErrorPreference
        }
        if ($qualification) { $negative | Set-Content (Join-Path $QualificationDir 'native-negative.json') }
        $result = $negative | Out-String | ConvertFrom-Json
        if ($status -ne 1 -or $result.ok -ne $false -or
            $result.errors -notcontains 'Rust-native/rollback Patina.exe still embeds TSX bundle bytes') {
            throw 'Native negative control did not reject the embedded screens bundle.'
        }
        if ($qualification) { $out = Join-Path $QualificationDir 'installer' }
    } else {
        & python $preflight inspect-installed (Join-Path $stage 'Patina.exe') --renderer rust --json | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'Rust-native Windows stage unexpectedly embeds TSX UI.' }
    }
    New-Item -ItemType Directory -Force $out | Out-Null
    & $compiler "/DAppVersion=$version" "/DStageDir=$stage" "/DOutputDir=$out" "$PSScriptRoot/ci/windows-installer.iss"
    if ($LASTEXITCODE -ne 0) { throw 'Windows installer compilation failed.' }
    Write-Host "Installer: $out/Patina-$version-windows-x86_64-setup.exe"
} finally { Pop-Location }
