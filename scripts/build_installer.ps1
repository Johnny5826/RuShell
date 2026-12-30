[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'The Windows installer must be built on Windows.' }
$root = Split-Path -Parent $PSScriptRoot
$oldPath = $env:Path
$oldTarget = $env:CARGO_TARGET_DIR
$oldPayload = $env:FS_SETUP_PAYLOAD_DIR
$oldTimeout = $env:CARGO_HTTP_TIMEOUT
Push-Location -LiteralPath $root
try {
    $env:Path = "$env:USERPROFILE\.cargo\bin;C:\tools\w64devkit\w64devkit\bin;E:\Git\bin;" + $env:Path
    if (-not $env:CARGO_HTTP_TIMEOUT) { $env:CARGO_HTTP_TIMEOUT = '600' }
    if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = Join-Path $root 'crates\fs-app\target' }
    $target = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($env:CARGO_TARGET_DIR)
    # Cargo resolves the project-relative default in .cargo/config.toml for both binaries.
    # An explicit GPUI_SHADERS_DIR takes precedence, just as in gpui_renderer_d3d11.
    $shaders = if ($env:GPUI_SHADERS_DIR) { $env:GPUI_SHADERS_DIR } else { Join-Path $root 'third_party\gpui-shaders' }
    foreach ($module in 'quad','opaque_quad','shadow','path_tile','underline','monochrome_sprite','subpixel_sprite','polychrome_sprite') {
        foreach ($stage in 'vs','ps') {
            $file = Join-Path $shaders "$($module)_$stage.cso"
            if (-not (Test-Path -LiteralPath $file -PathType Leaf) -or (Get-Item -LiteralPath $file).Length -eq 0) {
                throw "Missing or empty shader $file. See third_party/gpui-shaders/README.md."
            }
        }
    }
    if (-not (Test-Path -LiteralPath 'assets\images\logo.ico' -PathType Leaf)) {
        & (Join-Path $PSScriptRoot 'make_icon.ps1')
    }
    & cargo build --release -p fs-app --locked
    if ($LASTEXITCODE -ne 0) { throw "fs-app build failed ($LASTEXITCODE)" }

    $client = Get-Item -LiteralPath (Join-Path $target 'release\fs-app.exe')
    if ($client.VersionInfo.ProductName -cne 'RuShell') {
        throw 'Rebuild the RuShell client before staging the installer.'
    }
    $dist = Join-Path $root 'dist'
    $clientVersion = $client.VersionInfo.ProductVersion
    if ($clientVersion -notmatch '^\d+\.\d+\.\d+$') { throw 'Missing client version resource.' }
    $payload = Join-Path $dist "payload-$clientVersion"
    foreach ($path in $dist, $payload, (Join-Path $root 'assets')) {
        if ((Test-Path -LiteralPath $path) -and
            ((Get-Item -LiteralPath $path -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Refusing redirected directory $path"
        }
    }
    if (Get-ChildItem -LiteralPath (Join-Path $root 'assets') -Recurse -Force -Attributes ReparsePoint) {
        throw 'Assets contain a reparse point.'
    }
    if (Test-Path -LiteralPath $payload) {
        $actual = (Resolve-Path -LiteralPath $payload).ProviderPath
        if ($actual -ne [IO.Path]::GetFullPath((Join-Path $root "dist\payload-$clientVersion"))) {
            throw "Unexpected staging location $actual"
        }
        if (Get-ChildItem -LiteralPath $actual -Recurse -Force -Attributes ReparsePoint) {
            throw 'Staging directory contains a reparse point.'
        }
        Remove-Item -LiteralPath $actual -Recurse -Force
    }
    [void][IO.Directory]::CreateDirectory($payload)
    Copy-Item -LiteralPath $client.FullName -Destination (Join-Path $payload 'RuShell.exe')
    Copy-Item -LiteralPath (Join-Path $root 'README.md') -Destination $payload
    Copy-Item -LiteralPath (Join-Path $root 'assets') -Destination $payload -Recurse
    # The brand generator also writes a compatibility copy. RuShell loads gear.png.
    $gear = Join-Path $payload 'assets\icons\gear.png'
    $aliasIcon = Join-Path $payload 'assets\icons\settings.png'
    if ((Test-Path -LiteralPath $gear -PathType Leaf) -and
        (Test-Path -LiteralPath $aliasIcon -PathType Leaf) -and
        (Get-FileHash -LiteralPath $gear).Hash -eq (Get-FileHash -LiteralPath $aliasIcon).Hash) {
        Remove-Item -LiteralPath $aliasIcon
    }
    $env:FS_SETUP_PAYLOAD_DIR = $payload
    & cargo build --release -p fs-setup --locked
    if ($LASTEXITCODE -ne 0) { throw "fs-setup build failed ($LASTEXITCODE)" }

    $binary = Get-Item -LiteralPath (Join-Path $target 'release\fs-setup.exe')
    $version = $binary.VersionInfo.ProductVersion
    if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Missing installer version resource.' }
    if ($binary.VersionInfo.ProductName -cne 'RuShell' -or $version -ne $client.VersionInfo.ProductVersion) {
        throw 'Installer and client product name or version mismatch.'
    }
    $output = Join-Path $dist "RuShell-Setup-$version.exe"
    Copy-Item -LiteralPath $binary.FullName -Destination $output -Force
    Write-Output "Setup  $output"
    Write-Output "Bytes  $((Get-Item -LiteralPath $output).Length)"
    Write-Output "SHA256 $((Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash)"
} finally {
    $env:Path = $oldPath
    $env:CARGO_TARGET_DIR = $oldTarget
    $env:FS_SETUP_PAYLOAD_DIR = $oldPayload
    $env:CARGO_HTTP_TIMEOUT = $oldTimeout
    Pop-Location
}
