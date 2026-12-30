#Requires -Version 7.0
[CmdletBinding()]
param(
    [ValidatePattern('^\d+\.\d+\.\d+$')]
    [string]$Version = '0.1.0',
    [ValidatePattern('^[a-fA-F0-9]{40}$')]
    [string]$ExpectedCommit
)

$ErrorActionPreference = 'Stop'
$repo = 'Johnny5826/RuShell'
$api = "https://api.github.com/repos/$repo"
$tag = "v$Version"
$release = Invoke-RestMethod "$api/releases/tags/$tag"
if ($release.tag_name -cne $tag -or $release.draft -or $release.prerelease) {
    throw "Expected a published, stable release for $tag."
}
$commit = (Invoke-RestMethod "$api/commits/$tag").sha
if ($commit -notmatch '^[a-f0-9]{40}$' -or ($ExpectedCommit -and $commit -ne $ExpectedCommit)) {
    throw "Unexpected commit for $tag ($commit)."
}

$packages = @(
    "RuShell-Setup-$Version-x64.exe"
    "RuShell-Setup-$Version-x86.exe"
    "RuShell-Setup-$Version-arm64.exe"
    "RuShell-$Version-macos-x64.dmg"
    "RuShell-$Version-macos-arm64.dmg"
)
$manifest = 'SHA256SUMS.txt'
$expected = $packages + $manifest
if (Compare-Object -CaseSensitive $expected @($release.assets.name)) {
    throw "Unexpected release assets for $tag."
}
foreach ($asset in $release.assets) {
    $url = "https://github.com/$repo/releases/download/$tag/$($asset.name)"
    if ($asset.state -ne 'uploaded' -or $asset.size -le 0 -or $asset.browser_download_url -cne $url) {
        throw "Unexpected asset metadata for $($asset.name)."
    }
}

# Stream each download through SHA-256 without saving or running the installers.
$client = [System.Net.Http.HttpClient]::new()
$client.DefaultRequestHeaders.UserAgent.ParseAdd('RuShell-Release-Check/1.0')
try {
    $entry = $release.assets | Where-Object name -CEQ $manifest
    $bytes = $client.GetByteArrayAsync($entry.browser_download_url).GetAwaiter().GetResult()
    if ($bytes.Length -ne $entry.size) { throw 'Invalid checksum file size.' }
    $hashes = @{}
    foreach ($line in ([Text.Encoding]::UTF8.GetString($bytes).TrimEnd() -split '\r?\n')) {
        if ($line -cnotmatch '^([0-9a-f]{64}) [ *](.+)$' -or $packages -cnotcontains $Matches[2]) {
            throw 'Malformed checksum entry or unexpected file name.'
        }
        $hashes.Add($Matches[2], $Matches[1])
    }
    if ($hashes.Count -ne $packages.Count) { throw 'Incomplete checksums.' }

    $rows = foreach ($asset in $release.assets | Sort-Object name) {
        $name = $asset.name
        $url = $asset.browser_download_url
        if ($name -ceq $manifest) {
            $stream = [IO.MemoryStream]::new($bytes)
        } else {
            if ($name.EndsWith('.dmg') -and $asset.size -le 10MB) { throw "Small disk image: $name" }
            $stream = $client.GetStreamAsync($url).GetAwaiter().GetResult()
        }
        try {
            $hash = (Get-FileHash -Algorithm SHA256 -InputStream $stream).Hash.ToLowerInvariant()
        } finally {
            $stream.Dispose()
        }
        if ($name -cne $manifest -and $hash -cne $hashes[$name]) { throw "SHA-256 mismatch: $name" }
        if ($asset.digest -and $asset.digest -cne "sha256:$hash") { throw "GitHub digest mismatch: $name" }
        "| [$name]($url) | $($asset.size) | $hash |"
    }
    Write-Output "[$tag]($($release.html_url)) · $commit"
    Write-Output ''
    Write-Output '| 文件 | 字节 | SHA-256 |'
    Write-Output '| --- | ---: | --- |'
    $rows
} finally {
    $client.Dispose()
}
