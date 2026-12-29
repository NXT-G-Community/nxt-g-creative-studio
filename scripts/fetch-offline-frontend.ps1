<#
.SYNOPSIS
Extracts the Penpot frontend for Local Offline Studio from the official Docker image.

.DESCRIPTION
Without -Full, source maps and the pictures of old release notes are left out (about 100 MB instead of 250 MB).
Copy the result to the data folder of NXT-G Creative Studio, or set NXT_G_STUDIO_FRONTEND to its path.
The files are part of Penpot (MPL-2.0); LICENSE is copied along and has to stay with them.

.EXAMPLE
powershell -ExecutionPolicy Bypass -File scripts\fetch-offline-frontend.ps1 -Output "$env:LOCALAPPDATA\<app id>\penpot-frontend"
#>
[CmdletBinding()]
param(
    [string]$Output = 'penpot-frontend',
    # The offline server speaks the protocol of exactly this version.
    [string]$Image = 'penpotapp/frontend:2.20.0',
    [string]$Container,
    [switch]$Full
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$version = '2.20.0'

function Invoke-Docker {
    # Windows PowerShell does not stop on the exit code of a program.
    $result = & docker @args
    if ($LASTEXITCODE -ne 0) { throw "docker $($args[0]) failed with exit code $LASTEXITCODE" }
    $result
}

if (-not (Get-Command docker -ErrorAction SilentlyContinue)) { throw 'Docker is required' }
$target = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
$unpacked = "$target.partial"
if (Test-Path -LiteralPath $target) { throw "$target already exists; remove it or choose another folder with -Output" }
if (Test-Path -LiteralPath $unpacked) { throw "$unpacked is left over from an earlier run; remove it first" }

New-Item -ItemType Directory -Force -Path (Split-Path -Parent $target) | Out-Null
$created = $null
try {
    if (-not $Container) {
        # The container is only created to copy from it; it never runs.
        $created = Invoke-Docker create $Image
        $Container = $created
    }
    Invoke-Docker cp "${Container}:/var/www/app" $unpacked | Out-Null

    if (-not (Test-Path -LiteralPath (Join-Path $unpacked 'index.html'))) { throw 'no Penpot frontend was found in the image' }
    $found = (Get-Content -LiteralPath (Join-Path $unpacked 'version.txt') -Raw).Trim()
    if ($found -ne $version) { throw "this is version '$found', but the offline server needs $version" }

    if (-not $Full) {
        Get-ChildItem -LiteralPath $unpacked -Recurse -File -Filter '*.map' | Remove-Item -Force
        Remove-Item -LiteralPath (Join-Path $unpacked 'images\features') -Recurse -Force -ErrorAction SilentlyContinue
    }
    Move-Item -LiteralPath $unpacked -Destination $target
}
finally {
    if ($created) { & docker rm $created | Out-Null }
    if (Test-Path -LiteralPath $unpacked) { Remove-Item -LiteralPath $unpacked -Recurse -Force }
}
$size = (Get-ChildItem -LiteralPath $target -Recurse -File | Measure-Object -Property Length -Sum).Sum
'Penpot {0} frontend: {1} ({2:N0} MB)' -f $version, $target, ($size / 1MB)
