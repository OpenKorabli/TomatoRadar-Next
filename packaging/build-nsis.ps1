[CmdletBinding()]
param(
    [string]$PubKey = $env:TAURI_SIGNING_PUBLIC_KEY,
    [string]$PrivateKey = $env:TAURI_SIGNING_PRIVATE_KEY,
    [string]$PrivateKeyPassword = $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD,
    [string]$Notes = '',
    [switch]$SignAuthenticode,
    [string]$PfxPath = $env:PFX_PATH,
    [string]$PfxPassword = $env:PFX_PASSWORD,
    [string]$CertSha1 = $env:PFX_SHA1,
    [string]$TimestampUrl = 'http://timestamp.digicert.com',
    [string]$OutputDir
)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not $OutputDir) {
    $OutputDir = Join-Path $PSScriptRoot 'nsis\output'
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
$tempDir = Join-Path ([IO.Path]::GetTempPath()) ("tomatoradar-nsis-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
$prevPrivKey = $env:TAURI_SIGNING_PRIVATE_KEY
$prevPrivPass = $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD
$prevSignTool = $env:TOMATORADAR_SIGN_TOOL
$prevSignPfx = $env:TOMATORADAR_SIGN_PFX
$prevSignPass = $env:TOMATORADAR_SIGN_PASS
$prevSignSha1 = $env:TOMATORADAR_SIGN_SHA1
$prevSignTs = $env:TOMATORADAR_SIGN_TS

try {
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

    $resolvedPubKey = ''
    if ($PubKey) {
        if (Test-Path -LiteralPath $PubKey -PathType Leaf) {
            $resolvedPubKey = ([IO.File]::ReadAllText((Resolve-Path -LiteralPath $PubKey), [Text.UTF8Encoding]::new($false))).Trim()
        } else {
            $resolvedPubKey = $PubKey.Trim()
        }
    }
    $hasPubKey = -not [string]::IsNullOrWhiteSpace($resolvedPubKey)
    $hasPrivKey = -not [string]::IsNullOrWhiteSpace($PrivateKey)
    if ($hasPubKey -and -not $hasPrivKey) {
        throw 'Public key provided, but TAURI_SIGNING_PRIVATE_KEY / -PrivateKey is missing.'
    }
    if ($hasPrivKey -and -not $hasPubKey) {
        throw 'Private key provided, but TAURI_SIGNING_PUBLIC_KEY / -PubKey is missing (would produce .sig for an unconfigured binary).'
    }
    $hasUpdaterKeys = $hasPubKey -and $hasPrivKey

    New-Item -ItemType Directory -Path $tempDir -Force | Out-Null

    $bundleOverlay = @{
        targets = @('nsis')
        createUpdaterArtifacts = [bool]$hasUpdaterKeys
    }

    if ($SignAuthenticode) {
        $ackSignTool = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Windows Kits\10\App Certification Kit\signtool.exe'
        $signtool = Find-SdkTool -ToolName 'signtool.exe' -FallbackPath $ackSignTool
        if (-not $PfxPath -and -not $CertSha1) {
            throw 'Authenticode signing requested (-SignAuthenticode), but neither PfxPath/PFX_PATH nor CertSha1/PFX_SHA1 was provided.'
        }
        if ($PfxPath -and -not (Test-Path -LiteralPath $PfxPath -PathType Leaf)) {
            throw "Signing certificate file not found: $PfxPath"
        }

        $env:TOMATORADAR_SIGN_TOOL = $signtool
        $env:TOMATORADAR_SIGN_PFX = $PfxPath
        $env:TOMATORADAR_SIGN_PASS = $PfxPassword
        $env:TOMATORADAR_SIGN_SHA1 = $CertSha1
        $env:TOMATORADAR_SIGN_TS = $TimestampUrl

        $signWrapper = Join-Path $tempDir 'sign-authenticode.ps1'
        $wrapperScript = @'
param([Parameter(Mandatory)][string]$TargetPath)
$ErrorActionPreference = 'Stop'
$signArgs = @('sign', '/fd', 'SHA256')
if ($env:TOMATORADAR_SIGN_PFX) {
    $signArgs += @('/f', $env:TOMATORADAR_SIGN_PFX)
    if ($env:TOMATORADAR_SIGN_PASS) {
        $signArgs += @('/p', $env:TOMATORADAR_SIGN_PASS)
    }
} else {
    $signArgs += @('/sha1', $env:TOMATORADAR_SIGN_SHA1)
}
$signArgs += @('/tr', $env:TOMATORADAR_SIGN_TS, '/td', 'SHA256', $TargetPath)
& $env:TOMATORADAR_SIGN_TOOL @signArgs
if ($LASTEXITCODE) { exit $LASTEXITCODE }
'@
        [IO.File]::WriteAllText($signWrapper, $wrapperScript, [Text.UTF8Encoding]::new($false))
        $bundleOverlay.windows = @{
            signCommand = @{
                cmd = 'powershell'
                args = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $signWrapper, '%1')
            }
        }
    }

    $overlayObj = @{
        bundle = $bundleOverlay
    }

    if ($hasUpdaterKeys) {
        $updaterOverlay = @{}
        foreach ($prop in $tauriConf.plugins.updater.PSObject.Properties) {
            $updaterOverlay[$prop.Name] = $prop.Value
        }
        $updaterOverlay['pubkey'] = $resolvedPubKey
        $overlayObj.plugins = @{
            updater = $updaterOverlay
        }
        $env:TAURI_SIGNING_PRIVATE_KEY = $PrivateKey
        if ($PrivateKeyPassword) {
            $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $PrivateKeyPassword
        }
    } else {
        Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY -ErrorAction SilentlyContinue
        Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue
    }

    $overlayPath = Join-Path $tempDir 'nsis.conf.json'
    $overlayJson = $overlayObj | ConvertTo-Json -Depth 10
    [IO.File]::WriteAllText($overlayPath, $overlayJson + "`n", [Text.UTF8Encoding]::new($false))

    $updaterLabel = if ($hasUpdaterKeys) { 'updater-signed' } else { 'no-updater-key' }
    Write-Output "Building Tomato Radar NSIS ($version, x64, $updaterLabel)..."

    $pnpm = Resolve-PnpmCommand -RepoRoot $repoRoot
    & $pnpm exec tauri build --config $overlayPath --bundles nsis
    if ($LASTEXITCODE) { throw 'Tauri NSIS build failed.' }

    $nsisDir = Join-Path $repoRoot 'target\release\bundle\nsis'
    $installerName = "TomatoRadar_${version}_x64-setup.exe"
    $installerSrc = Join-Path $nsisDir $installerName
    if (-not (Test-Path -LiteralPath $installerSrc -PathType Leaf)) {
        throw "Expected NSIS installer not found: $installerSrc"
    }

    New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null
    $installerOut = Join-Path $OutputDir $installerName
    Copy-Item -LiteralPath $installerSrc -Destination $installerOut -Force

    if ($hasUpdaterKeys) {
        $sigSrc = "$installerSrc.sig"
        if (-not (Test-Path -LiteralPath $sigSrc -PathType Leaf)) {
            throw "Expected Tauri updater signature not found: $sigSrc"
        }
        $sigOut = "$installerOut.sig"
        Copy-Item -LiteralPath $sigSrc -Destination $sigOut -Force
        $signature = ([IO.File]::ReadAllText($sigOut, [Text.UTF8Encoding]::new($false))).Trim()

        $manifest = [ordered]@{
            version = $version
            notes = $Notes.Trim()
            pub_date = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ss.fffZ', [Globalization.CultureInfo]::InvariantCulture)
            platforms = [ordered]@{
                'windows-x86_64' = [ordered]@{
                    url = "https://dl.vulpestela.dev/openkorabli/tomatoradar/releases/$version/$installerName"
                    signature = $signature
                }
            }
        }
        $manifestOut = Join-Path $OutputDir 'latest.json'
        $manifestJson = $manifest | ConvertTo-Json -Depth 6
        [IO.File]::WriteAllText($manifestOut, $manifestJson + "`n", [Text.UTF8Encoding]::new($false))
        Write-Output "Updater artifacts written: $sigOut, $manifestOut"
    }

    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $installerOut).Hash
    $sizeMb = [Math]::Round((Get-Item -LiteralPath $installerOut).Length / 1MB, 2)
    Write-Output "NSIS installer ready: $installerOut ($sizeMb MB, SHA-256: $hash)"
}
finally {
    if ($null -eq $prevPrivKey) { Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY -ErrorAction SilentlyContinue } else { $env:TAURI_SIGNING_PRIVATE_KEY = $prevPrivKey }
    if ($null -eq $prevPrivPass) { Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue } else { $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $prevPrivPass }
    if ($null -eq $prevSignTool) { Remove-Item Env:TOMATORADAR_SIGN_TOOL -ErrorAction SilentlyContinue } else { $env:TOMATORADAR_SIGN_TOOL = $prevSignTool }
    if ($null -eq $prevSignPfx) { Remove-Item Env:TOMATORADAR_SIGN_PFX -ErrorAction SilentlyContinue } else { $env:TOMATORADAR_SIGN_PFX = $prevSignPfx }
    if ($null -eq $prevSignPass) { Remove-Item Env:TOMATORADAR_SIGN_PASS -ErrorAction SilentlyContinue } else { $env:TOMATORADAR_SIGN_PASS = $prevSignPass }
    if ($null -eq $prevSignSha1) { Remove-Item Env:TOMATORADAR_SIGN_SHA1 -ErrorAction SilentlyContinue } else { $env:TOMATORADAR_SIGN_SHA1 = $prevSignSha1 }
    if ($null -eq $prevSignTs) { Remove-Item Env:TOMATORADAR_SIGN_TS -ErrorAction SilentlyContinue } else { $env:TOMATORADAR_SIGN_TS = $prevSignTs }
    if (Test-Path -LiteralPath $tempDir) {
        Remove-Item -LiteralPath $tempDir -Recurse -Force -ErrorAction SilentlyContinue
    }
    Pop-Location
}
