[CmdletBinding()]
param(
    [switch]$SkipBuild,
    [switch]$SkipInteractive
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$RepoRoot = Split-Path -Parent $PSScriptRoot
$Exe = Join-Path $RepoRoot 'target/release/pku-tui.exe'

function Invoke-Cargo {
    param([string[]]$CargoArgs)
    Write-Host "cargo $($CargoArgs -join ' ') --locked"
    & cargo @CargoArgs --locked
    if ($LASTEXITCODE -ne 0) {
        throw "cargo failed: $($CargoArgs -join ' ')"
    }
}

Push-Location $RepoRoot
try {
    if (-not $SkipBuild) {
        Invoke-Cargo @('check', '-p', 'pku-tui')
        Invoke-Cargo @('check', '-p', 'pku-tui', '--no-default-features')
        Invoke-Cargo @('test', '-p', 'pku-tui')
        Invoke-Cargo @('test', '-p', 'pku-tui', '--no-default-features')
        Invoke-Cargo @('build', '--release', '-p', 'pku-tui')
    }

    if (-not (Test-Path $Exe)) {
        throw "missing release binary: $Exe"
    }
    foreach ($flag in @('--help', '--version')) {
        & $Exe $flag
        if ($LASTEXITCODE -ne 0) {
            throw "$flag failed with exit code $LASTEXITCODE"
        }
    }
    if (-not $SkipInteractive) {
        $script = Join-Path $PSScriptRoot 'smoke_conpty.py'
        if (Get-Command python -ErrorAction SilentlyContinue) {
            & python -I -X utf8 $script $Exe
        } else {
            & py -3 -I -X utf8 $script $Exe
        }
        if ($LASTEXITCODE -ne 0) {
            throw "ConPTY tests failed with exit code $LASTEXITCODE"
        }
    }
}
finally {
    Pop-Location
}
