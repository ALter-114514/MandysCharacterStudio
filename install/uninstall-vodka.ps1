[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$VodkaPath,

    [switch]$IncludeConfig
)

$ErrorActionPreference = "Stop"

function Resolve-VodkaRoot([string]$Path) {
    $resolved = Resolve-Path -LiteralPath $Path -ErrorAction Stop
    if (Test-Path -LiteralPath $resolved.Path -PathType Leaf) {
        return Split-Path -Parent $resolved.Path
    }
    return $resolved.Path
}

$vodkaRoot = Resolve-VodkaRoot $VodkaPath
$vodkaExecutables = @("vodka.exe", "vodka-continued.exe")
if (-not ($vodkaExecutables | Where-Object {
    Test-Path -LiteralPath (Join-Path $vodkaRoot $_) -PathType Leaf
})) {
    throw "vodka.exe or vodka-continued.exe was not found in $vodkaRoot"
}

$running = @(Get-Process -Name vodka, vodka-launcher, vodka-continued, vodka-continued-launcher, game_scarlett_master -ErrorAction SilentlyContinue)
if ($running.Count -gt 0) {
    $names = ($running | ForEach-Object { "{0} (PID {1})" -f $_.ProcessName, $_.Id }) -join ", "
    throw "Close VODKA and the game before uninstalling. Running process(es): $names"
}

$modsDir = Join-Path $vodkaRoot "mods"
$scriptsDir = Join-Path $vodkaRoot "scripts"
$timestamp = Get-Date -Format "yyyyMMdd-HHmmss"
$backupRoot = Join-Path $vodkaRoot "mod-backups\removed-MandysCharacterStudio-$timestamp"

$targets = @(
    @{ Source = (Join-Path $modsDir "mandy-love.dll"); Relative = "mods\mandy-love.dll" },
    @{ Source = (Join-Path $modsDir "mandy-love.pdb"); Relative = "mods\mandy-love.pdb" },
    @{ Source = (Join-Path $scriptsDir "mandy_live_preview.luau"); Relative = "scripts\mandy_live_preview.luau" }
)

if ($IncludeConfig) {
    $targets += @(
        @{ Source = (Join-Path $modsDir "protagonist-swap.ini"); Relative = "mods\protagonist-swap.ini" },
        @{ Source = (Join-Path $modsDir "mandy-npcs.ini"); Relative = "mods\mandy-npcs.ini" },
        @{ Source = (Join-Path $modsDir "protagonist-swap.log"); Relative = "mods\protagonist-swap.log" }
    )
}

$moved = 0
foreach ($item in $targets) {
    if (Test-Path -LiteralPath $item.Source -PathType Leaf) {
        $destination = Join-Path $backupRoot $item.Relative
        New-Item -ItemType Directory -Path (Split-Path -Parent $destination) -Force | Out-Null
        Move-Item -LiteralPath $item.Source -Destination $destination -Force
        $moved += 1
    }
}

Write-Host "Mandy's Character Studio uninstalled."
Write-Host "  Moved files: $moved"
if ($moved -gt 0) {
    Write-Host "  Recoverable backup: $backupRoot"
} else {
    Write-Host "  No Mandy's Character Studio runtime files were found."
}
if (-not $IncludeConfig) {
    Write-Host "Configuration, custom slots, logs, and saves were preserved."
}
