#Requires -Version 5.1
[CmdletBinding()]
param(
    [string]$OutputDirectory = '',
    [string]$InstallerCompiler = '',
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    $cargo = Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw
    $versionMatch = [regex]::Match($cargo, '(?m)^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"')
    if (-not $versionMatch.Success) {
        throw 'Could not determine package version from Cargo.toml.'
    }
    $version = $versionMatch.Groups[1].Value

    if ($env:GITHUB_REF_TYPE -eq 'tag' -and $env:GITHUB_REF_NAME -ne "v$version") {
        throw "Tag $env:GITHUB_REF_NAME does not match Cargo.toml version $version."
    }
    if ($env:EXPECTED_RELEASE_TAG -and $env:EXPECTED_RELEASE_TAG -ne "v$version") {
        throw "Expected release tag $env:EXPECTED_RELEASE_TAG does not match Cargo.toml version $version."
    }

    if (-not $SkipBuild) {
        $cargoExe = if (Get-Command cargo -ErrorAction SilentlyContinue) { 'cargo' } else { Join-Path $HOME '.cargo\bin\cargo.exe' }
        & $cargoExe build --release --locked
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build --release --locked failed ($LASTEXITCODE)."
        }
    }

    $exe = Join-Path $root 'target\release\shelf.exe'
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
        throw "Release binary not found at $exe. Run cargo build --release --locked first."
    }
    $exeVersion = (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion
    if ($exeVersion -ne $version) {
        throw "Binary ProductVersion ($exeVersion) does not match Cargo.toml ($version): rebuild required."
    }

    # Resolve Inno Setup compiler (ISCC.exe)
    $iscc = $null
    if ($InstallerCompiler) {
        $iscc = $InstallerCompiler
    } elseif ($env:ISCC) {
        $iscc = $env:ISCC
    } else {
        $cmd = Get-Command iscc.exe -ErrorAction SilentlyContinue
        if ($cmd) {
            $iscc = $cmd.Source
        } else {
            $candidates = @(
                (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 7\ISCC.exe'),
                (Join-Path $env:ProgramFiles 'Inno Setup 7\ISCC.exe'),
                (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 7\ISCC.exe'),
                (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
                (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe'),
                (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'),
                (Join-Path $root '.tools\innosetup\ISCC.exe')
            )
            foreach ($cand in $candidates) {
                if ($cand -and (Test-Path -LiteralPath $cand -PathType Leaf)) {
                    $iscc = $cand
                    break
                }
            }
        }
    }

    if (-not $iscc) {
        $innoVersion = '7.1.0'
        $innoSha256 = '0362A383ED217D4C4239B5933866DD96D3EB2102737DA92F80F6057A4B40DF2F'
        $compilerDir = Join-Path $root '.tools\innosetup'
        $iscc = Join-Path $compilerDir 'ISCC.exe'
        if (-not (Test-Path -LiteralPath $iscc -PathType Leaf)) {
            $dlDir = Join-Path $root '.tools\inno-dl'
            New-Item -ItemType Directory -Force -Path $dlDir | Out-Null
            $setupDl = Join-Path $dlDir "innosetup-$innoVersion-x64.exe"
            $tag = 'is-' + $innoVersion.Replace('.', '_')
            if (-not (Test-Path -LiteralPath $setupDl -PathType Leaf)) {
                if ($PSVersionTable.PSVersion.Major -lt 6) {
                    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
                }
                Invoke-WebRequest -UseBasicParsing -Uri "https://github.com/jrsoftware/issrc/releases/download/$tag/innosetup-$innoVersion-x64.exe" -OutFile $setupDl
            }
            $actualHash = (Get-FileHash -LiteralPath $setupDl -Algorithm SHA256).Hash
            if ($actualHash -ine $innoSha256) {
                Remove-Item -LiteralPath $setupDl -Force -ErrorAction SilentlyContinue
                throw "Inno Setup download hash mismatch (expected $innoSha256, got $actualHash)."
            }
            $proc = Start-Process -FilePath $setupDl -ArgumentList @(
                '/PORTABLE=1',
                '/VERYSILENT',
                '/SUPPRESSMSGBOXES',
                '/CURRENTUSER',
                '/NORESTART',
                ("/DIR=`"$compilerDir`"")
            ) -Wait -PassThru
            if ($proc.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $iscc -PathType Leaf)) {
                throw "Inno Setup portable installation failed ($($proc.ExitCode))."
            }
        }
    }

    if (-not (Test-Path -LiteralPath $iscc -PathType Leaf)) {
        throw "Inno Setup compiler not found at $iscc."
    }

    $outDir = if ($OutputDirectory) { [IO.Path]::GetFullPath($OutputDirectory) } else { Join-Path $root 'dist' }
    New-Item -ItemType Directory -Force -Path $outDir | Out-Null

    $portableExe = Join-Path $outDir 'Shelf-windows-x86_64.exe'
    Copy-Item -LiteralPath $exe -Destination $portableExe -Force

    & $iscc '/Qp' "/O$outDir" "/DAppVersion=$version" "/DAppBinary=$portableExe" (Join-Path $root 'installer\windows.iss')
    if ($LASTEXITCODE -ne 0) {
        throw "Inno Setup compilation failed ($LASTEXITCODE)."
    }

    $setupName = "Shelf-v$version-windows-x86_64-setup.exe"
    $setupExe = Join-Path $outDir $setupName
    if (-not (Test-Path -LiteralPath $setupExe -PathType Leaf)) {
        throw "Expected setup installer not created at $setupExe."
    }

    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    $portableHash = (Get-FileHash -LiteralPath $portableExe -Algorithm SHA256).Hash.ToLowerInvariant()
    $setupHash = (Get-FileHash -LiteralPath $setupExe -Algorithm SHA256).Hash.ToLowerInvariant()

    [IO.File]::WriteAllText(
        (Join-Path $outDir 'Shelf-windows-x86_64.exe.sha256'),
        "$portableHash  Shelf-windows-x86_64.exe`n",
        $utf8NoBom
    )
    [IO.File]::WriteAllText(
        (Join-Path $outDir "$setupName.sha256"),
        "$setupHash  $setupName`n",
        $utf8NoBom
    )

    $sumLines = @(
        "$setupHash  $setupName",
        "$portableHash  Shelf-windows-x86_64.exe"
    ) | Sort-Object { ($_ -split '  ')[1] }
    [IO.File]::WriteAllText(
        (Join-Path $outDir 'SHA256SUMS.txt'),
        (($sumLines -join "`n") + "`n"),
        $utf8NoBom
    )

    Write-Host "Packaged Shelf v$version in $outDir"
    Get-ChildItem -LiteralPath $outDir -File | Sort-Object Name | ForEach-Object {
        '{0,12:N0}  {1}' -f $_.Length, $_.Name
    }
} finally {
    Pop-Location
}
