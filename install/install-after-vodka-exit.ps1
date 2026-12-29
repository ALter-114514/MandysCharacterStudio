[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$InstallerPath,

    [Parameter(Mandatory = $true)]
    [string]$VodkaPath,

    [string]$DllPath = "",
    [string]$PdbPath = "",
    [string]$ScriptPath = "",
    [string]$VoiceScriptPath = "",

    [int]$TimeoutMinutes = 60
)

$ErrorActionPreference = "Stop"
$deadline = (Get-Date).AddMinutes($TimeoutMinutes)
$statusPath = Join-Path (Split-Path -Parent $InstallerPath) "install-after-vodka-exit.status"
"waiting for VODKA to exit $(Get-Date -Format o)" |
    Set-Content -LiteralPath $statusPath -Encoding UTF8

while ((Get-Date) -lt $deadline) {
    $running = @(Get-Process -Name vodka, vodka-launcher, vodka-continued, vodka-continued-launcher, game_scarlett_master -ErrorAction SilentlyContinue)
    if ($running.Count -eq 0) {
        try {
            $vodkaRoot = (Resolve-Path -LiteralPath $VodkaPath -ErrorAction Stop).Path
            if (Test-Path -LiteralPath $vodkaRoot -PathType Leaf) {
                $vodkaRoot = Split-Path -Parent $vodkaRoot
            }
            $cacheBackup = Join-Path $vodkaRoot (
                "mod-backups\MandysCharacterStudio-cache-clear-before-" +
                (Get-Date -Format "yyyyMMdd-HHmmss")
            )
            $viseDir = Join-Path $env:LOCALAPPDATA "VISE"
            $cacheFiles = @(
                (Join-Path $vodkaRoot "mods\mandy-model-cache.ini"),
                (Join-Path $vodkaRoot "mods\protagonist-swap.log"),
                (Join-Path $vodkaRoot "mods\protagonist-swap-panic.log"),
                (Join-Path $viseDir "custom_menu_cmd.json"),
                (Join-Path $viseDir "custom_menu.json")
            )
            if (Test-Path -LiteralPath $viseDir -PathType Container) {
                $cacheFiles += @(
                    Get-ChildItem -LiteralPath $viseDir -Filter "custom_menu_cmd.*.tmp" -File -ErrorAction SilentlyContinue |
                        ForEach-Object FullName
                )
            }
            $existingCache = @($cacheFiles | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf })
            if ($existingCache.Count -gt 0) {
                New-Item -ItemType Directory -Path $cacheBackup -Force | Out-Null
                foreach ($cacheFile in $existingCache) {
                    $prefix = if ($cacheFile.StartsWith($viseDir, [System.StringComparison]::OrdinalIgnoreCase)) {
                        "vise"
                    } else {
                        "mods"
                    }
                    $leaf = Split-Path -Leaf $cacheFile
                    Move-Item -LiteralPath $cacheFile -Destination (Join-Path $cacheBackup "$prefix-$leaf") -Force
                }
            }
            $installArgs = @{ VodkaPath = $VodkaPath }
            if ($DllPath) { $installArgs.DllPath = $DllPath }
            if ($PdbPath) { $installArgs.PdbPath = $PdbPath }
            if ($ScriptPath) { $installArgs.ScriptPath = $ScriptPath }
            if ($VoiceScriptPath) { $installArgs.VoiceScriptPath = $VoiceScriptPath }
            & $InstallerPath @installArgs
            $cacheNote = if ($existingCache.Count -gt 0) {
                "; old cache archived in $cacheBackup"
            } else {
                ""
            }
            "installed $(Get-Date -Format o)$cacheNote" |
                Set-Content -LiteralPath $statusPath -Encoding UTF8
        } catch {
            "failed $(Get-Date -Format o): $($_.Exception.Message)" |
                Set-Content -LiteralPath $statusPath -Encoding UTF8
        }
        exit
    }
    Start-Sleep -Seconds 2
}

"timed out waiting for VODKA to exit $(Get-Date -Format o)" |
    Set-Content -LiteralPath $statusPath -Encoding UTF8
