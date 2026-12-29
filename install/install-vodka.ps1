[CmdletBinding()]
param(
    [string]$VodkaPath = "",

    [string]$DllPath = "",
    [string]$PdbPath = "",
    [string]$ScriptPath = "",
    [string]$VoiceScriptPath = ""
)

$ErrorActionPreference = "Stop"

function Get-Sha256([string]$Path) {
    $resolved = (Resolve-Path -LiteralPath $Path -ErrorAction Stop).Path
    $stream = [System.IO.File]::OpenRead($resolved)
    try {
        $sha = [System.Security.Cryptography.SHA256]::Create()
        try {
            ([System.BitConverter]::ToString($sha.ComputeHash($stream))).Replace("-", "")
        } finally {
            $sha.Dispose()
        }
    } finally {
        $stream.Dispose()
    }
}

function Resolve-VodkaRoot([string]$Path) {
    $resolved = Resolve-Path -LiteralPath $Path -ErrorAction Stop
    if (Test-Path -LiteralPath $resolved.Path -PathType Leaf) {
        return Split-Path -Parent $resolved.Path
    }
    return $resolved.Path
}

function Find-FirstFile([string[]]$Candidates, [string]$Label, [bool]$Required = $true) {
    foreach ($candidate in $Candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate -PathType Leaf)) {
            return (Resolve-Path -LiteralPath $candidate).Path
        }
    }
    if ($Required) {
        throw "$Label was not found. Checked: $($Candidates -join ', ')"
    }
    return ""
}

$vodkaRoot = ""
if ($VodkaPath) {
    $vodkaRoot = Resolve-VodkaRoot $VodkaPath
} else {
    Add-Type -AssemblyName System.Windows.Forms
    $picker = New-Object System.Windows.Forms.FolderBrowserDialog
    $picker.Description = "Select the VODKA folder (containing vodka.exe or vodka-continued.exe)."
    $picker.ShowNewFolderButton = $false
    try {
        if ($picker.ShowDialog() -ne [System.Windows.Forms.DialogResult]::OK) {
            Write-Host "Installation cancelled. No files were changed."
            exit 0
        }
        $VodkaPath = $picker.SelectedPath
    } finally {
        $picker.Dispose()
    }
    $vodkaRoot = Resolve-VodkaRoot $VodkaPath
}
$vodkaExecutables = @("vodka.exe", "vodka-continued.exe")
if (-not ($vodkaExecutables | Where-Object {
    Test-Path -LiteralPath (Join-Path $vodkaRoot $_) -PathType Leaf
})) {
    throw "vodka.exe or vodka-continued.exe was not found in $vodkaRoot"
}

$running = @(Get-Process -Name vodka, vodka-launcher, vodka-continued, vodka-continued-launcher, game_scarlett_master -ErrorAction SilentlyContinue)
if ($running.Count -gt 0) {
    $names = ($running | ForEach-Object { "{0} (PID {1})" -f $_.ProcessName, $_.Id }) -join ", "
    throw "Close VODKA and the game before installing. Running process(es): $names"
}

$repoRoot = Split-Path -Parent $PSScriptRoot
$dll = Find-FirstFile @(
    $DllPath,
    (Join-Path $PSScriptRoot "mandy-love.dll"),
    (Join-Path $repoRoot "bin\MandyLovePlusPlus\mandy-love.dll"),
    (Join-Path $repoRoot "target\release\protagonist_swap.dll")
) "Mandy's Character Studio DLL"

$pdb = Find-FirstFile @(
    $PdbPath,
    (Join-Path (Split-Path -Parent $dll) "mandy-love.pdb"),
    (Join-Path (Split-Path -Parent $dll) "protagonist_swap.pdb"),
    (Join-Path $repoRoot "bin\MandyLovePlusPlus\mandy-love.pdb")
) "Mandy's Character Studio PDB" $false

$script = Find-FirstFile @(
    $ScriptPath,
    (Join-Path $PSScriptRoot "mandy_live_preview.luau"),
    (Join-Path $repoRoot "scripts\mandy_live_preview.luau")
) "mandy_live_preview.luau"

$voiceScript = Find-FirstFile @(
    $VoiceScriptPath,
    (Join-Path $PSScriptRoot "protagonist_voice.luau"),
    (Join-Path $repoRoot "scripts\protagonist_voice.luau")
) "protagonist_voice.luau"

$modsDir = Join-Path $vodkaRoot "mods"
$scriptsDir = Join-Path $vodkaRoot "scripts"
$targetDll = Join-Path $modsDir "mandy-love.dll"
$targetPdb = Join-Path $modsDir "mandy-love.pdb"
$targetScript = Join-Path $scriptsDir "mandy_live_preview.luau"
$targetVoiceScript = Join-Path $scriptsDir "protagonist_voice.luau"
$timestamp = Get-Date -Format "yyyyMMdd-HHmmss"
$backupRoot = Join-Path $vodkaRoot "mod-backups\MandysCharacterStudio-before-$timestamp"

$backupTargets = @(
    @{ Source = $targetDll; Relative = "mods\mandy-love.dll" },
    @{ Source = $targetPdb; Relative = "mods\mandy-love.pdb" },
    @{ Source = $targetScript; Relative = "scripts\mandy_live_preview.luau" },
    @{ Source = $targetVoiceScript; Relative = "scripts\protagonist_voice.luau" },
    @{ Source = (Join-Path $modsDir "protagonist-swap.ini"); Relative = "mods\protagonist-swap.ini" },
    @{ Source = (Join-Path $modsDir "mandy-npcs.ini"); Relative = "mods\mandy-npcs.ini" },
    @{ Source = (Join-Path $modsDir "mandy-model-cache.ini"); Relative = "mods\mandy-model-cache.ini" },
    @{ Source = (Join-Path $modsDir "protagonist-swap.log"); Relative = "mods\protagonist-swap.log" }
)

foreach ($item in $backupTargets) {
    if (Test-Path -LiteralPath $item.Source -PathType Leaf) {
        $destination = Join-Path $backupRoot $item.Relative
        New-Item -ItemType Directory -Path (Split-Path -Parent $destination) -Force | Out-Null
        Copy-Item -LiteralPath $item.Source -Destination $destination -Force
    }
}

New-Item -ItemType Directory -Path $modsDir -Force | Out-Null
New-Item -ItemType Directory -Path $scriptsDir -Force | Out-Null
Copy-Item -LiteralPath $dll -Destination $targetDll -Force
if ($pdb) {
    Copy-Item -LiteralPath $pdb -Destination $targetPdb -Force
}
Copy-Item -LiteralPath $script -Destination $targetScript -Force
if ($voiceScript) {
    Copy-Item -LiteralPath $voiceScript -Destination $targetVoiceScript -Force
}

$sourceHash = Get-Sha256 $dll
$targetHash = Get-Sha256 $targetDll
if ($sourceHash -ne $targetHash) {
    throw "Installed DLL hash verification failed."
}
if ((Get-Sha256 $script) -ne (Get-Sha256 $targetScript)) {
    throw "Installed mandy_live_preview.luau hash verification failed."
}
if ($voiceScript -and ((Get-Sha256 $voiceScript) -ne (Get-Sha256 $targetVoiceScript))) {
    throw "Installed protagonist_voice.luau hash verification failed."
}

Write-Host "Mandy's Character Studio installed successfully."
Write-Host "  DLL:        $targetDll"
Write-Host "  Luau:       $targetScript"
if ($voiceScript) {
    Write-Host "  Voice:      $targetVoiceScript"
}
Write-Host "  SHA-256:    $targetHash"
if (Test-Path -LiteralPath $backupRoot) {
    Write-Host "  Backup:     $backupRoot"
}
Write-Host "Existing settings and saves were preserved."
