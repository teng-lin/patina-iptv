# Pinned x64 libmpv runtime. Build inputs stay under the ignored target tree.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$destination = Join-Path $root 'target/mpv'
$pin = Get-Content -Raw (Join-Path $PSScriptRoot 'mpv-runtime/runtime.json') | ConvertFrom-Json
if ($pin.schema -ne 1 -or $pin.sha256 -notmatch '^[a-f0-9]{64}$' -or $pin.dll_sha256 -notmatch '^[a-f0-9]{64}$') {
    throw 'Invalid pinned libmpv runtime manifest'
}
$hasEgl = [bool]$pin.egl_dll_sha256
$hasGles = [bool]$pin.gles_dll_sha256
if ($hasEgl -xor $hasGles) {
    throw 'Incomplete ANGLE hashes in pinned runtime manifest (expected both egl_dll_sha256 and gles_dll_sha256)'
}
$archive = python (Join-Path $PSScriptRoot 'ci/native_candidates.py') windows
if ($LASTEXITCODE -ne 0) { throw 'Could not fetch the verified native runtime.' }
$archive = $archive.Trim()
if (Test-Path $destination) {
    Remove-Item -LiteralPath $destination -Recurse -Force
}
Expand-Archive -LiteralPath $archive -DestinationPath $destination -Force
if ((Get-FileHash (Join-Path $destination 'libmpv-2.dll') -Algorithm SHA256).Hash -ne $pin.dll_sha256) {
    throw 'libmpv DLL checksum mismatch'
}
foreach ($pair in @(@('libEGL.dll', 'egl_dll_sha256'), @('libGLESv2.dll', 'gles_dll_sha256'))) {
    $expected = $pin.($pair[1])
    if ($expected) {
        if ($expected -notmatch '^[a-f0-9]{64}$') { throw "Invalid $($pair[1]) in manifest" }
        $path = Join-Path $destination $pair[0]
        if (!(Test-Path $path) -or (Get-FileHash $path -Algorithm SHA256).Hash -ne $expected) {
            throw "$($pair[0]) checksum mismatch"
        }
    }
}
Write-Host "libmpv ready in $destination"
