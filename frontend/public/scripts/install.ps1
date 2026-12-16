#Requires -Version 5.1
<#
.SYNOPSIS
  SpeedDeck CLI one-key runner / installer for Windows (no admin privileges required).
  Downloads official release archive from Cloudflare Pages mirror or GitHub Releases,
  verifies SHA256 before execution, caches in %LOCALAPPDATA%\SpeedDeck\bin,
  and forwards all CLI arguments.
#>
[CmdletBinding()]
param(
    [switch]$InstallOnly,
    [switch]$Update,
    [switch]$Uninstall,
    [string]$Version = "latest",
    [string]$Mirror = "",
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$PassArgs
)

$ErrorActionPreference = "Stop"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$Repo = "ZikQ-Shmily/SpeedDeck"
$DefaultBaseUrl = "__SPEEDDECK_ORIGIN__"
$BaseUrl = if ($Mirror) { $Mirror } elseif ($env:SPEEDDECK_BASE_URL) { $env:SPEEDDECK_BASE_URL } elseif ($DefaultBaseUrl.StartsWith("http")) { $DefaultBaseUrl } else { "" }
$BaseUrl = $BaseUrl.TrimEnd("/")

$InstallDir = if ($env:SPEEDDECK_INSTALL_DIR) { $env:SPEEDDECK_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA "SpeedDeck\bin" }
$BinPath = Join-Path $InstallDir "speeddeck.exe"
$VersionFile = Join-Path $InstallDir ".version"

function Add-ToUserPath {
    param([string]$Dir)
    $currentUserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $entries = @()
    if ($currentUserPath) {
        $entries = $currentUserPath.Split(";") | Where-Object { $_ -and $_.Trim() -ne "" }
    }
    $exists = $entries | Where-Object { $_.TrimEnd("\") -ieq $Dir.TrimEnd("\") }
    if (-not $exists) {
        $newUserPath = (@($entries) + @($Dir)) -join ";"
        [Environment]::SetEnvironmentVariable("Path", $newUserPath, "User")
    }
    $sessionEntries = ($env:Path -split ";") | Where-Object { $_ -and $_.Trim() -ne "" }
    $inSession = $sessionEntries | Where-Object { $_.TrimEnd("\") -ieq $Dir.TrimEnd("\") }
    if (-not $inSession) {
        $env:Path = "$Dir;$env:Path"
    }
    Write-Host "[SpeedDeck] 已自动将 $Dir 加入用户 PATH，现在可直接运行 speeddeck"
}

function Remove-FromUserPath {
    param([string]$Dir)
    $currentUserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if (-not $currentUserPath) { return }
    $entries = $currentUserPath.Split(";") | Where-Object {
        $_ -and $_.Trim() -ne "" -and ($_.TrimEnd("\") -ine $Dir.TrimEnd("\"))
    }
    [Environment]::SetEnvironmentVariable("Path", ($entries -join ";"), "User")
}

if ($Uninstall) {
    if (Test-Path $BinPath) { Remove-Item -Force $BinPath }
    if (Test-Path $VersionFile) { Remove-Item -Force $VersionFile }
    Remove-FromUserPath -Dir $InstallDir
    Write-Host "[SpeedDeck] 已卸载 SpeedDeck CLI ($BinPath)"
    exit 0
}

function Resolve-ReleaseTag {
    param([string]$Requested)
    if ($Requested -ne "latest") {
        $clean = $Requested.TrimStart("v")
        return "v$clean"
    }
    if ($BaseUrl) {
        try {
            $meta = Invoke-RestMethod -Uri "$BaseUrl/dl/latest" -Headers @{ "User-Agent" = "SpeedDeck-Installer" } -TimeoutSec 15
            if ($meta.tag_name) {
                return [string]$meta.tag_name
            }
        } catch {
            Write-Warning "从分发站点获取版本号失败，回退至 GitHub API..."
        }
    }
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ "User-Agent" = "SpeedDeck-Installer" } -TimeoutSec 15
    if (-not $release.tag_name) {
        throw "无法获取最新 Release 版本号"
    }
    return [string]$release.tag_name
}

function Download-ReleaseAsset {
    param([string]$Tag, [string]$Filename, [string]$OutFile)
    $ghUrl = "https://github.com/$Repo/releases/download/$Tag/$Filename"
    if ($BaseUrl) {
        for ($i = 1; $i -le 3; $i++) {
            try {
                Invoke-WebRequest -Uri "$BaseUrl/dl/$Tag/$Filename" -OutFile $OutFile -UseBasicParsing -TimeoutSec 45
                return
            } catch {
                if ($i -lt 3) { Start-Sleep -Seconds 1 }
            }
        }
        Write-Warning "从分发站点下载 $Filename 失败，回退至 GitHub Releases..."
    }
    Invoke-WebRequest -Uri $ghUrl -OutFile $OutFile -UseBasicParsing -TimeoutSec 60
}

function Install-SpeedDeckCli {
    $arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture
    if ($arch -ne [System.Runtime.InteropServices.Architecture]::X64 -and $env:PROCESSOR_ARCHITECTURE -ne "AMD64") {
        Write-Warning "当前架构为 $arch，将使用 windows_amd64 构建版本"
    }

    $tag = Resolve-ReleaseTag -Requested $Version
    $verNum = $tag.TrimStart("v")
    $asset = "speeddeck_${verNum}_windows_amd64.zip"

    $tmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("speeddeck_" + [Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Path $tmpDir | Out-Null

    try {
        $zipPath = Join-Path $tmpDir $asset
        $sumsPath = Join-Path $tmpDir "SHA256SUMS.txt"

        if ($BaseUrl) {
            Write-Host "[SpeedDeck] 正在从 $BaseUrl 下载 $tag ($asset)..."
        } else {
            Write-Host "[SpeedDeck] 正在下载 $tag ($asset)..."
        }
        Download-ReleaseAsset -Tag $tag -Filename $asset -OutFile $zipPath
        Download-ReleaseAsset -Tag $tag -Filename "SHA256SUMS.txt" -OutFile $sumsPath

        $expected = $null
        foreach ($line in Get-Content $sumsPath) {
            if ($line -match "^([0-9a-fA-F]{64})\s+\*?$([Regex]::Escape($asset))$") {
                $expected = $Matches[1].ToLowerInvariant()
                break
            }
        }
        if (-not $expected) {
            throw "SHA256SUMS.txt 中未找到 $asset 的校验和，拒绝执行"
        }

        $actual = (Get-FileHash -Path $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($actual -ne $expected) {
            throw "SHA256 完整性校验失败！预期: $expected，实际: $actual"
        }
        Write-Host "[SpeedDeck] SHA256 完整性校验通过 ($($actual.Substring(0, 16))...)"

        New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
        Expand-Archive -Path $zipPath -DestinationPath $tmpDir -Force
        $extractedExe = Join-Path $tmpDir "speeddeck.exe"
        if (-not (Test-Path $extractedExe)) {
            throw "压缩包中未找到 speeddeck.exe"
        }
        Move-Item -Path $extractedExe -Destination $BinPath -Force
        Set-Content -Path $VersionFile -Value $tag -Encoding UTF8
        Write-Host "[SpeedDeck] 已缓存至: $BinPath"
    }
    finally {
        if (Test-Path $tmpDir) {
            Remove-Item -Recurse -Force $tmpDir
        }
    }
}

if (-not (Test-Path $BinPath) -or $Update -or $InstallOnly) {
    Install-SpeedDeckCli
    Add-ToUserPath -Dir $InstallDir
}

if ($InstallOnly -or $Update) {
    exit 0
}

& $BinPath @PassArgs
exit $LASTEXITCODE
