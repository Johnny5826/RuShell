[CmdletBinding()]
param(
    [string]$SourceJar = 'E:\finalshell\finalshell.jar',
    [string]$Destination = ''
)

$ErrorActionPreference = 'Stop'
if ([string]::IsNullOrWhiteSpace($Destination)) { $Destination = Join-Path $PSScriptRoot '..\assets' }
Add-Type -AssemblyName System.IO.Compression.FileSystem
$destination = [IO.Path]::GetFullPath($Destination)
foreach ($name in @('themes', 'fonts', 'images', 'icons')) {
    [IO.Directory]::CreateDirectory((Join-Path $destination $name)) | Out-Null
}

$archive = [IO.Compression.ZipFile]::OpenRead($SourceJar)
try {
    $entries = $archive.Entries | Where-Object { -not [string]::IsNullOrEmpty($_.Name) }
    $groups = @(
        @{ Prefix = 'resources/theme/'; Target = 'themes'; Filter = { param($e) $e.Name.EndsWith('.json', [StringComparison]::OrdinalIgnoreCase) } },
        @{ Prefix = 'resources/font/'; Target = 'fonts'; Filter = { param($e) $e.Name.EndsWith('.ttf', [StringComparison]::OrdinalIgnoreCase) } },
        @{ Prefix = 'resources/images/'; Target = 'images'; Filter = { param($e) $true } },
        @{ Prefix = 'com/icons/'; Target = 'icons'; Filter = { param($e) $e.FullName.Substring(0, $e.FullName.Length - $e.Name.Length).TrimEnd('/') -eq 'com/icons' -and $e.Name.EndsWith('.png', [StringComparison]::OrdinalIgnoreCase) } }
    )
    foreach ($group in $groups) {
        $count = 0
        foreach ($entry in ($entries | Where-Object { $_.FullName.StartsWith($group.Prefix, [StringComparison]::OrdinalIgnoreCase) -and (& $group.Filter $_) })) {
            $relative = $entry.FullName.Substring($group.Prefix.Length).Replace('/', [IO.Path]::DirectorySeparatorChar)
            if ([string]::IsNullOrWhiteSpace($relative) -or $relative.Contains('..')) { continue }
            $target = Join-Path (Join-Path $destination $group.Target) $relative
            $parent = Split-Path -Parent $target
            if ($parent) { [IO.Directory]::CreateDirectory($parent) | Out-Null }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $target, $true)
            $count++
        }
        Write-Host ("{0}: {1} file(s)" -f $group.Target, $count)
    }
}
finally { $archive.Dispose() }

