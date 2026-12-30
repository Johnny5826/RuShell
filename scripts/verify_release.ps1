#Requires -Version 7.0

<#
.SYNOPSIS
校验 RuShell 正式版的标签、五个安装包、CycloneDX SBOM 和 SHA256SUMS.txt。
.DESCRIPTION
只读访问 GitHub，流式校验下载内容，不保存或运行安装包。可用 ExpectedCommit 指定独立核实的提交。
构建来源证明需另行对已下载的文件运行 gh attestation verify，见 docs/SECURITY.md。
.EXAMPLE
.\scripts\verify_release.ps1 -Version 0.2.0
.EXAMPLE
.\scripts\verify_release.ps1 -Tag v0.2.0 -ExpectedCommit (git rev-parse HEAD)
#>
[CmdletBinding(DefaultParameterSetName = 'Version')]
param(
    [Parameter(ParameterSetName = 'Version', Position = 0)]
    [ValidatePattern('\A[0-9]+\.[0-9]+\.[0-9]+\z')]
    [string]$Version = '0.2.0',
    [Parameter(ParameterSetName = 'Tag', Mandatory)]
    [ValidatePattern('\A(?-i:v)[0-9]+\.[0-9]+\.[0-9]+\z')]
    [string]$Tag,
    [Parameter(Position = 1)]
    [ValidatePattern('\A[a-fA-F0-9]{40}\z')]
    [string]$ExpectedCommit
)

$ErrorActionPreference = 'Stop'
$repo = 'Johnny5826/RuShell'
$api = "https://api.github.com/repos/$repo"
if ($PSCmdlet.ParameterSetName -eq 'Tag') {
    $Version = $Tag.Substring(1)
} else {
    $Tag = "v$Version"
}
$release = Invoke-RestMethod "$api/releases/tags/$Tag"
if ($release.tag_name -cne $Tag -or $release.draft -or $release.prerelease) {
    throw "Expected a published, stable release for $Tag."
}
$commit = (Invoke-RestMethod "$api/commits/$Tag").sha
if ($commit -notmatch '^[a-f0-9]{40}$' -or ($ExpectedCommit -and $commit -ne $ExpectedCommit)) {
    throw "Unexpected commit for $Tag ($commit)."
}

$payloads = @(
    "RuShell-Setup-$Version-x64.exe"
    "RuShell-Setup-$Version-x86.exe"
    "RuShell-Setup-$Version-arm64.exe"
    "RuShell-$Version-macos-x64.dmg"
    "RuShell-$Version-macos-arm64.dmg"
    "RuShell-$Version-sbom.cdx.json"
)
$manifest = 'SHA256SUMS.txt'
$expected = $payloads + $manifest
if (Compare-Object -CaseSensitive $expected @($release.assets.name)) {
    throw "Unexpected release assets for $Tag."
}
foreach ($asset in $release.assets) {
    $url = "https://github.com/$repo/releases/download/$Tag/$($asset.name)"
    if ($asset.state -cne 'uploaded' -or $asset.size -le 0 -or $asset.browser_download_url -cne $url) {
        throw "Unexpected asset metadata for $($asset.name)."
    }
}

# Stream each download through SHA-256 without saving or running the installers.
$client = [System.Net.Http.HttpClient]::new()
$client.DefaultRequestHeaders.UserAgent.ParseAdd('RuShell-Release-Check/1.0')
try {
    $entry = $release.assets | Where-Object name -CEQ $manifest
    if ($entry.size -gt 4KB) { throw 'Unexpectedly large checksum file.' }
    $client.MaxResponseContentBufferSize = 4KB
    $bytes = $client.GetByteArrayAsync($entry.browser_download_url).GetAwaiter().GetResult()
    if ($bytes.Length -ne $entry.size) { throw 'Invalid checksum file size.' }
    $hashes = @{}
    foreach ($line in ([Text.Encoding]::UTF8.GetString($bytes).TrimEnd([char[]]"`r`n") -split '\r?\n')) {
        if ($line -cnotmatch '^([0-9a-f]{64}) [ *](.+)$' -or $payloads -cnotcontains $Matches[2]) {
            throw 'Malformed checksum entry or unexpected file name.'
        }
        if ($hashes.ContainsKey($Matches[2])) { throw "Duplicate checksum entry: $($Matches[2])" }
        $hashes.Add($Matches[2], $Matches[1])
    }
    if ($hashes.Count -ne $payloads.Count) { throw 'Incomplete checksums.' }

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
    Write-Output "[$Tag]($($release.html_url)) · $commit"
    Write-Output ''
    Write-Output '| 文件 | 字节 | SHA-256 |'
    Write-Output '| --- | ---: | --- |'
    $rows
} finally {
    $client.Dispose()
}
