[CmdletBinding()]
param(
    [switch]$SkipFrontend,
    [switch]$SkipCargo,
    [switch]$Sign,
    [string]$PfxPath = $env:PFX_PATH,
    [string]$PfxPassword = $env:PFX_PASSWORD,
    [string]$CertSha1 = $env:PFX_SHA1,
    [string]$TimestampUrl = 'http://timestamp.digicert.com',
    [string]$OutputDir
)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$msixRoot = Join-Path $PSScriptRoot 'msix'
$stagingDir = Join-Path $msixRoot 'staging'
$verifyDir = Join-Path $msixRoot 'staging-verify'
if (-not $OutputDir) {
    $OutputDir = Join-Path $msixRoot 'output'
}

function Find-SdkTool {
    param(
        [Parameter(Mandatory)][string]$ToolName,
        [string]$FallbackPath
    )
    $kitsBin = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Windows Kits\10\bin'
    if (Test-Path -LiteralPath $kitsBin) {
        $match = Get-ChildItem -Path "$kitsBin\10.*\x64\$ToolName" -ErrorAction SilentlyContinue |
            Sort-Object { [version]$_.Directory.Parent.Name } -Descending |
            Select-Object -First 1
        if ($match) {
            return $match.FullName
        }
    }
    if ($FallbackPath -and (Test-Path -LiteralPath $FallbackPath)) {
        return $FallbackPath
    }
    throw "Windows SDK x64 tool not found: $ToolName. Install Windows 10/11 SDK."
}

function Resolve-PnpmCommand {
    param([Parameter(Mandatory)][string]$RepoRoot)
    $cmd = Get-Command pnpm.cmd -ErrorAction SilentlyContinue
    if ($cmd) {
        return $cmd.Source
    }
    $cmd = Get-Command pnpm -ErrorAction SilentlyContinue
    if ($cmd) {
        return $cmd.Source
    }
    $devWrapper = Join-Path $RepoRoot '.development\bin\pnpm.cmd'
    if (Test-Path -LiteralPath $devWrapper) {
        $wrapperText = Get-Content -Raw -LiteralPath $devWrapper
        if ($wrapperText -match '"([^"]+node\.exe)"') {
            $nodeDir = Split-Path -Parent $matches[1]
            if (Test-Path -LiteralPath $nodeDir) {
                $env:PATH = "$nodeDir;$env:PATH"
            }
        }
        return $devWrapper
    }
    throw 'pnpm not found on PATH and no .development\bin\pnpm.cmd wrapper found.'
}

Push-Location $repoRoot
try {
    $makepri = Find-SdkTool -ToolName 'makepri.exe'
    $makeappx = Find-SdkTool -ToolName 'makeappx.exe'
    $signtool = $null
    if ($Sign) {
        $ackSignTool = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Windows Kits\10\App Certification Kit\signtool.exe'
        $signtool = Find-SdkTool -ToolName 'signtool.exe' -FallbackPath $ackSignTool
        if (-not $PfxPath -and -not $CertSha1) {
            throw 'Signing requested (-Sign), but neither PfxPath/PFX_PATH nor CertSha1/PFX_SHA1 was provided.'
        }
        if ($PfxPath -and -not (Test-Path -LiteralPath $PfxPath)) {
            throw "Signing certificate file not found: $PfxPath"
        }
    }

    $tauriConf = Get-Content -Raw -LiteralPath 'src-tauri\tauri.conf.json' | ConvertFrom-Json
    $pkgJson = Get-Content -Raw -LiteralPath 'package.json' | ConvertFrom-Json
    $cargoToml = Get-Content -Raw -LiteralPath 'src-tauri\Cargo.toml'
    $version = $tauriConf.version
    if ($version -cnotmatch '^[1-9]\d\.(0|[1-9]\d*)\.(0|[1-9]\d*)$' -or
        ([version]$version).Minor -gt 65535 -or ([version]$version).Build -gt 65535) {
        throw "Invalid application version in tauri.conf.json: $version"
    }
    if ($pkgJson.version -ne $version) {
        throw "Version mismatch: package.json ($($pkgJson.version)) != tauri.conf.json ($version)"
    }
    if ($cargoToml -notmatch "(?m)^version\s*=\s*""$([regex]::Escape($version))""\s*$") {
        throw "Version mismatch: src-tauri\Cargo.toml does not match $version"
    }

    $msixVersion = "$version.0"
    Write-Output "Building Tomato Radar MSIX ($msixVersion, x64)..."

    if (-not $SkipFrontend) {
        $pnpm = Resolve-PnpmCommand -RepoRoot $repoRoot
        & $pnpm build
        if ($LASTEXITCODE) { throw 'Frontend build failed.' }
    } elseif (-not (Test-Path -LiteralPath 'dist\index.html')) {
        throw 'dist\index.html missing; cannot use -SkipFrontend without a prior frontend build.'
    }

    $exePath = $null
    if (-not $SkipCargo) {
        $buildArgs = @(
            'build', '--locked', '--release',
            '-p', 'tomato-radar',
            '--bin', 'TomatoRadar',
            '--no-default-features',
            '--features', 'msix',
            '--message-format=json-render-diagnostics'
        )
        $cargoOutput = & cargo @buildArgs
        if ($LASTEXITCODE) { throw 'Cargo MSIX build failed.' }
        foreach ($line in $cargoOutput) {
            if ($line -match '^\{') {
                $msg = $line | ConvertFrom-Json
                if ($msg.reason -eq 'compiler-artifact' -and $msg.target.name -eq 'TomatoRadar' -and $msg.executable) {
                    $exePath = $msg.executable
                }
            }
        }
    } else {
        $candidate = Join-Path $repoRoot 'target\release\TomatoRadar.exe'
        if (Test-Path -LiteralPath $candidate) {
            $exePath = $candidate
        }
    }

    if (-not $exePath -or -not (Test-Path -LiteralPath $exePath)) {
        throw 'MSIX executable TomatoRadar.exe not found.'
    }

    $binary = [IO.File]::ReadAllBytes($exePath)
    $peHeaderOffset = [BitConverter]::ToInt32($binary, 60)
    $machine = [BitConverter]::ToUInt16($binary, $peHeaderOffset + 4)
    if ($machine -ne 0x8664) {
        throw "Expected x64 binary (0x8664), got 0x$($machine.ToString('X4'))."
    }

    if (Test-Path -LiteralPath $stagingDir) {
        Remove-Item -LiteralPath $stagingDir -Recurse -Force
    }
    if (Test-Path -LiteralPath $verifyDir) {
        Remove-Item -LiteralPath $verifyDir -Recurse -Force
    }
    New-Item -ItemType Directory -Path $stagingDir -Force | Out-Null
    New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null

    Copy-Item -LiteralPath $exePath -Destination (Join-Path $stagingDir 'TomatoRadar.exe')
    Copy-Item -LiteralPath 'LICENSE' -Destination (Join-Path $stagingDir 'LICENSE.txt')
    Copy-Item -LiteralPath (Join-Path $msixRoot 'Assets') -Destination (Join-Path $stagingDir 'Assets') -Recurse
    Copy-Item -LiteralPath (Join-Path $msixRoot 'Strings') -Destination (Join-Path $stagingDir 'Strings') -Recurse

    $manifestTemplate = [IO.File]::ReadAllText((Join-Path $msixRoot 'AppxManifest.xml'), [Text.UTF8Encoding]::new($false))
    $updatedManifest = [regex]::Replace(
        $manifestTemplate,
        '(<Identity\b[^>]*\bVersion=")\d+\.\d+\.\d+\.\d+(")',
        ('${1}' + $msixVersion + '${2}'),
        1
    )
    if ($updatedManifest -eq $manifestTemplate -and $manifestTemplate -notmatch [regex]::Escape("Version=""$msixVersion""")) {
        throw 'Failed to update Identity Version in AppxManifest.xml'
    }
    $stagedManifest = Join-Path $stagingDir 'AppxManifest.xml'
    [IO.File]::WriteAllText($stagedManifest, $updatedManifest, [Text.UTF8Encoding]::new($false))

    $priConfig = Join-Path $msixRoot 'priconfig.xml'
    $priFile = Join-Path $stagingDir 'resources.pri'
    & $makepri createconfig /cf $priConfig /dq en-US /o
    if ($LASTEXITCODE) { throw 'makepri createconfig failed.' }
    $priXml = [xml]([IO.File]::ReadAllText($priConfig, [Text.UTF8Encoding]::new($false)))
    $packagingNode = $priXml.resources.SelectSingleNode('packaging')
    if ($packagingNode) {
        [void]$priXml.resources.RemoveChild($packagingNode)
        $priXml.Save($priConfig)
    }
    & $makepri new /pr $stagingDir /cf $priConfig /mn $stagedManifest /of $priFile /o
    if ($LASTEXITCODE) { throw 'makepri new failed.' }

    Remove-Item -LiteralPath $priConfig -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath (Join-Path $stagingDir 'Strings') -Recurse -Force

    $msixPath = Join-Path $OutputDir "TomatoRadar_${msixVersion}_x64.msix"
    & $makeappx pack /d $stagingDir /p $msixPath /h SHA256 /o
    if ($LASTEXITCODE) { throw 'makeappx pack failed.' }

    & $makeappx unpack /p $msixPath /d $verifyDir /o | Out-Null
    if ($LASTEXITCODE) { throw 'makeappx unpack verification failed.' }
    try {
        foreach ($file in 'AppxManifest.xml', 'TomatoRadar.exe', 'resources.pri', 'LICENSE.txt') {
            $srcHash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $stagingDir $file)).Hash
            $dstHash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $verifyDir $file)).Hash
            if ($srcHash -ne $dstHash) {
                throw "Package verification mismatch for $file"
            }
        }
    }
    finally {
        Remove-Item -LiteralPath $verifyDir -Recurse -Force -ErrorAction SilentlyContinue
    }

    if ($Sign) {
        $signArgs = @('sign', '/fd', 'SHA256')
        if ($PfxPath) {
            $signArgs += @('/f', $PfxPath)
            if ($PfxPassword) {
                $signArgs += @('/p', $PfxPassword)
            }
        } else {
            $signArgs += @('/sha1', $CertSha1)
        }
        $signArgs += @('/tr', $TimestampUrl, '/td', 'SHA256', $msixPath)
        & $signtool @signArgs
        if ($LASTEXITCODE) { throw 'signtool sign failed.' }
    }

    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $msixPath).Hash
    $sizeMb = [Math]::Round((Get-Item -LiteralPath $msixPath).Length / 1MB, 2)
    $signLabel = if ($Sign) { 'Signed' } else { 'Unsigned' }
    Write-Output "$signLabel MSIX ready: $msixPath ($sizeMb MB, SHA-256: $hash)"
}
finally {
    Pop-Location
}
