# Installs (or uninstalls) the Hoplet CLI on Windows (PowerShell 5.1 and 7+).
#
#   irm https://github.com/hoplet-org/hoplet/releases/latest/download/install-cli.ps1 | iex
#
# Environment variables:
#   HOPLET_VERSION        Version to install (e.g. 0.0.1 or v0.0.1; default: latest)
#   HOPLET_INSTALL_DIR    Install directory (default: %LOCALAPPDATA%\Programs\Hoplet)
#   HOPLET_REPO           GitHub repository (default: hoplet-org/hoplet)
#   HOPLET_DOWNLOAD_BASE  Override release download base URL (for testing/mirrors)
#
# Wrapped in a scriptblock so nothing runs if a piped download is truncated,
# and uses `throw` rather than `exit` so `irm | iex` never closes your window.

& {
    param(
        [string]$Version,
        [string]$InstallDir,
        [string]$DownloadBase,
        [switch]$Uninstall,
        [switch]$Help
    )

    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'

    if ($Help) {
        @'
Hoplet CLI installer for Windows (x64 and arm64; PowerShell 5.1 and 7+).

Usage:
  irm https://github.com/hoplet-org/hoplet/releases/latest/download/install-cli.ps1 | iex
  .\install-cli.ps1 [-Version <ver>] [-InstallDir <path>] [-Uninstall] [-Help]

Environment variables:
  HOPLET_VERSION        Version to install (e.g. 0.0.1 or v0.0.1; default: latest)
  HOPLET_INSTALL_DIR    Install directory (default: %LOCALAPPDATA%\Programs\Hoplet)
  HOPLET_REPO           GitHub repository (default: hoplet-org/hoplet)
  HOPLET_DOWNLOAD_BASE  Override base URL for archive and SHA256SUMS
'@ | Write-Host
        return
    }

    function Get-HopletArch {
        # Detect real OS architecture even when running inside an emulated x64 shell on ARM64 Windows.
        if ($env:PROCESSOR_ARCHITEW6432 -match '^(?i)ARM64$') {
            return 'arm64'
        }
        if ($env:PROCESSOR_ARCHITECTURE -match '^(?i)ARM64$') {
            return 'arm64'
        }

        $isWin = $true
        if ($PSVersionTable.PSVersion.Major -ge 6) {
            $isWin = $IsWindows
        }

        if ($isWin) {
            try {
                $cs = Get-CimInstance -ClassName Win32_ComputerSystem -ErrorAction Stop
                if ($cs.SystemType -match 'ARM64') {
                    return 'arm64'
                }
            } catch {
                # Fall through to RuntimeInformation / env vars.
            }
            try {
                $proc = Get-CimInstance -ClassName Win32_Processor -ErrorAction Stop | Select-Object -First 1
                if ($null -ne $proc -and $proc.Architecture -eq 12) {
                    return 'arm64'
                }
            } catch {
                # Fall through to RuntimeInformation / env vars.
            }
        }

        try {
            $osArch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
            if ($osArch -eq 'Arm64') { return 'arm64' }
            if ($osArch -eq 'X64') { return 'x64' }
            throw "Unsupported architecture: $osArch (supported: x64, arm64)"
        } catch [System.Management.Automation.RuntimeException] {
            throw
        } catch {
            # RuntimeInformation may be unavailable on older .NET Framework versions.
        }

        $fallback = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
        if ($fallback -match '^(?i)(AMD64|X64)$') { return 'x64' }
        if ($fallback -match '^(?i)ARM64$') { return 'arm64' }

        throw "Unsupported architecture: $fallback (supported: x64, arm64)"
    }

    function Get-HopletExpectedHash {
        param(
            [string]$SumsPath,
            [string]$ArchiveName
        )
        foreach ($line in Get-Content -LiteralPath $SumsPath) {
            if ($line -match '^\s*([0-9a-fA-F]{64})\s+(?:\*(?:\./)?|\./)?(.+?)\s*$') {
                if ($Matches[2] -eq $ArchiveName) {
                    return $Matches[1].ToLowerInvariant()
                }
            }
        }
        throw "No checksum entry for $ArchiveName in SHA256SUMS"
    }

    function Invoke-HopletDownload {
        param(
            [string]$Uri,
            [string]$OutFile,
            [bool]$IsLatest
        )
        $params = @{
            Uri     = $Uri
            OutFile = $OutFile
        }
        if ($PSVersionTable.PSVersion.Major -lt 6) {
            $params['UseBasicParsing'] = $true
        }
        try {
            Invoke-WebRequest @params | Out-Null
        } catch {
            $status = $null
            if ($_.Exception.Response -and $_.Exception.Response.StatusCode) {
                $status = [int]$_.Exception.Response.StatusCode
            }
            if ($status -eq 404 -and $IsLatest) {
                throw 'No published Hoplet release exists yet. To build from source, see https://github.com/hoplet-org/hoplet/blob/main/docs/content/docs/installation.mdx'
            }
            if ($status -eq 404) {
                throw "File not found (HTTP 404): $Uri"
            }
            throw "Failed to download $Uri : $($_.Exception.Message)"
        }
    }

    function Test-PathContainsDir {
        param(
            [string]$PathValue,
            [string]$Dir
        )
        if ([string]::IsNullOrWhiteSpace($PathValue)) {
            return $false
        }
        $normalized = $Dir.TrimEnd('\', '/')
        foreach ($entry in ($PathValue -split [IO.Path]::PathSeparator)) {
            $e = $entry.Trim().TrimEnd('\', '/')
            if ($e -and [string]::Equals($e, $normalized, [System.StringComparison]::OrdinalIgnoreCase)) {
                return $true
            }
        }
        return $false
    }

    if ([string]::IsNullOrWhiteSpace($Version)) { $Version = $env:HOPLET_VERSION }
    if ([string]::IsNullOrWhiteSpace($InstallDir)) { $InstallDir = $env:HOPLET_INSTALL_DIR }
    if ([string]::IsNullOrWhiteSpace($DownloadBase)) { $DownloadBase = $env:HOPLET_DOWNLOAD_BASE }
    $repo = if (-not [string]::IsNullOrWhiteSpace($env:HOPLET_REPO)) { $env:HOPLET_REPO } else { 'hoplet-org/hoplet' }

    if ([string]::IsNullOrWhiteSpace($InstallDir)) {
        if ([string]::IsNullOrWhiteSpace($env:LOCALAPPDATA)) {
            throw 'LOCALAPPDATA is not set; pass -InstallDir or set HOPLET_INSTALL_DIR'
        }
        $InstallDir = Join-Path (Join-Path $env:LOCALAPPDATA 'Programs') 'Hoplet'
    }
    $InstallDir = $InstallDir.TrimEnd('\', '/')

    $destExe = Join-Path $InstallDir 'hoplet.exe'

    if ($Uninstall) {
        if (Test-Path -LiteralPath $destExe) {
            try {
                Remove-Item -LiteralPath $destExe -Force
                Write-Host "==> removed $destExe"
            } catch {
                throw "Could not remove $destExe (is hoplet.exe currently running?): $($_.Exception.Message)"
            }
        } else {
            Write-Host "==> hoplet is not installed at $destExe"
        }
        return
    }

    # Ensure TLS 1.2 is enabled on Windows PowerShell 5.1.
    if ($PSVersionTable.PSVersion.Major -lt 6) {
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    }

    if (-not (Get-Command -Name Get-FileHash -ErrorAction SilentlyContinue)) {
        throw 'Get-FileHash is required to verify the download'
    }

    $arch = Get-HopletArch
    $archive = "hoplet-cli-windows-$arch.zip"
    $isLatest = $false

    if (-not [string]::IsNullOrWhiteSpace($DownloadBase)) {
        $base = $DownloadBase.TrimEnd('/')
        $label = 'custom mirror'
    } elseif (-not [string]::IsNullOrWhiteSpace($Version)) {
        $ver = $Version.TrimStart('v')
        $tag = "v$ver"
        $base = "https://github.com/$repo/releases/download/$tag"
        $label = $tag
    } else {
        $base = "https://github.com/$repo/releases/latest/download"
        $label = 'latest'
        $isLatest = $true
    }

    $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ("hoplet-cli-" + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $tmpDir -Force | Out-Null
    $stageExe = $null

    try {
        $sumsPath = Join-Path $tmpDir 'SHA256SUMS'
        $zipPath = Join-Path $tmpDir $archive
        $extractDir = Join-Path $tmpDir 'extract'

        Write-Host "==> downloading $archive ($label)"
        Invoke-HopletDownload -Uri "$base/SHA256SUMS" -OutFile $sumsPath -IsLatest $isLatest
        Invoke-HopletDownload -Uri "$base/$archive" -OutFile $zipPath -IsLatest $false

        $expected = Get-HopletExpectedHash -SumsPath $sumsPath -ArchiveName $archive
        $actual = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($actual -ne $expected) {
            throw "SHA-256 verification failed for $archive (expected $expected, got $actual)"
        }

        Expand-Archive -LiteralPath $zipPath -DestinationPath $extractDir -Force
        $extractedExe = Join-Path $extractDir 'hoplet.exe'
        if (-not (Test-Path -LiteralPath $extractedExe)) {
            throw "Archive $archive did not contain hoplet.exe at root"
        }

        New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
        $stageExe = Join-Path $InstallDir ("hoplet.exe.new." + $PID)
        Copy-Item -LiteralPath $extractedExe -Destination $stageExe -Force

        # Clean up any stale backup from a previous in-use upgrade.
        Get-ChildItem -LiteralPath $InstallDir -Filter 'hoplet.exe.old.*' -ErrorAction SilentlyContinue |
            ForEach-Object { Remove-Item -LiteralPath $_.FullName -Force -ErrorAction SilentlyContinue }

        # Windows forbids overwriting a running .exe, but allows renaming it in place.
        $backupExe = $null
        try {
            if (Test-Path -LiteralPath $destExe) {
                $backupExe = Join-Path $InstallDir ("hoplet.exe.old." + [Guid]::NewGuid().ToString('N').Substring(0, 8))
                Move-Item -LiteralPath $destExe -Destination $backupExe -Force
            }
            Move-Item -LiteralPath $stageExe -Destination $destExe -Force
            $stageExe = $null
        } catch {
            if ($backupExe -and (Test-Path -LiteralPath $backupExe) -and -not (Test-Path -LiteralPath $destExe)) {
                Move-Item -LiteralPath $backupExe -Destination $destExe -Force -ErrorAction SilentlyContinue
            }
            throw "Could not replace $destExe. Close any running hoplet.exe process (for example, 'hoplet mcp') and try again. Details: $($_.Exception.Message)"
        }

        if ($backupExe) {
            Remove-Item -LiteralPath $backupExe -Force -ErrorAction SilentlyContinue
        }

        Write-Host "==> installed hoplet to $destExe"

        # Add install directory to the user PATH once, preserving existing entries.
        $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
        if (-not (Test-PathContainsDir -PathValue $userPath -Dir $InstallDir)) {
            $newUserPath = if ([string]::IsNullOrWhiteSpace($userPath)) {
                $InstallDir
            } else {
                $userPath.TrimEnd(';') + ';' + $InstallDir
            }
            [Environment]::SetEnvironmentVariable('Path', $newUserPath, 'User')
            Write-Host "==> added $InstallDir to your user PATH"
        }

        # Add install directory to the current session PATH once.
        if (-not (Test-PathContainsDir -PathValue $env:Path -Dir $InstallDir)) {
            $env:Path = if ([string]::IsNullOrWhiteSpace($env:Path)) {
                $InstallDir
            } else {
                $InstallDir + [IO.Path]::PathSeparator + $env:Path
            }
        }

        $existing = Get-Command -Name hoplet -ErrorAction SilentlyContinue
        if ($existing -and $existing.Source -and -not [string]::Equals($existing.Source, $destExe, [System.StringComparison]::OrdinalIgnoreCase)) {
            Write-Warning "another hoplet binary is earlier on PATH: $($existing.Source)"
        }

        Write-Host ''
        Write-Host 'Next steps:'
        Write-Host '  hoplet login https://your-server'
        Write-Host '  hoplet mcp'
    } finally {
        if ($stageExe -and (Test-Path -LiteralPath $stageExe)) {
            Remove-Item -LiteralPath $stageExe -Force -ErrorAction SilentlyContinue
        }
        if (Test-Path -LiteralPath $tmpDir) {
            Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
} @args
