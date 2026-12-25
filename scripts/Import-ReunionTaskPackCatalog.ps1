[CmdletBinding(SupportsShouldProcess = $true)]
param(
    [Parameter(Mandatory = $true)]
    [string]$ReunionDirectory,

    [Parameter(Mandatory = $true)]
    [string]$SandboxModDirectory
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Read-IniSection {
    param(
        [Parameter(Mandatory = $true)][string]$Text,
        [Parameter(Mandatory = $true)][string]$SectionName
    )

    $values = @{}
    $inside = $false
    foreach ($line in ($Text -split '\r?\n')) {
        $trimmed = $line.Trim()
        if ($trimmed -match '^\[([^\]]+)\]$') {
            $inside = $Matches[1].Equals($SectionName, [StringComparison]::OrdinalIgnoreCase)
            continue
        }
        if (-not $inside -or [string]::IsNullOrWhiteSpace($trimmed) -or $trimmed.StartsWith(';')) {
            continue
        }
        $equals = $trimmed.IndexOf('=')
        if ($equals -le 0) {
            continue
        }
        $key = $trimmed.Substring(0, $equals).Trim()
        $value = $trimmed.Substring($equals + 1).Trim()
        $values[$key] = $value
    }
    return ,$values
}

function Get-IdentityLeaf {
    param([string]$Value)
    if ([string]::IsNullOrWhiteSpace($Value)) {
        return ''
    }
    $normalized = $Value.Trim().Replace('/', '\').TrimEnd('\')
    $separator = $normalized.LastIndexOf('\')
    if ($separator -ge 0) {
        return $normalized.Substring($separator + 1).Trim()
    }
    return $normalized
}

$reunionRoot = (Resolve-Path -LiteralPath $ReunionDirectory).ProviderPath.TrimEnd('\', '/')
$modRoot = (Resolve-Path -LiteralPath $SandboxModDirectory).ProviderPath.TrimEnd('\', '/')
$sourceDirectory = Join-Path $reunionRoot 'Maps\Cp'
if (-not (Test-Path -LiteralPath $sourceDirectory -PathType Container)) {
    throw "Reunion task-pack directory not found: $sourceDirectory"
}

$activeNames = @((Split-Path -Path $modRoot -Leaf).ToLowerInvariant())
$modIniPath = Join-Path $modRoot 'mod.ini'
if (Test-Path -LiteralPath $modIniPath -PathType Leaf) {
    $modIniText = Get-Content -LiteralPath $modIniPath -Raw -Encoding UTF8
    $modMetadata = Read-IniSection -Text $modIniText -SectionName 'Mod'
    if (-not [string]::IsNullOrWhiteSpace([string]$modMetadata['Name'])) {
        $activeNames += ([string]$modMetadata['Name']).Trim().ToLowerInvariant()
    }
}
$activeNames = @($activeNames | Select-Object -Unique)

$targetDirectory = Join-Path $modRoot 'Maps\Cp'
$matchedCatalogs = [Collections.Generic.List[string]]::new()

$files = @(Get-ChildItem -LiteralPath $sourceDirectory -File -Filter 'Battle*.ini' | Sort-Object Name)
if ($files.Count -gt 2048) {
    throw "Too many Battle*.ini task-pack catalogs ($($files.Count)); refusing an unbounded import scan."
}

$totalBytes = [int64]0
foreach ($file in $files) {
    if (($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
        Write-Warning "Skipping linked catalog: $($file.Name)"
        continue
    }
    if ($file.Length -gt 4MB) {
        Write-Warning "Skipping oversized catalog: $($file.Name)"
        continue
    }
    $totalBytes += $file.Length
    if ($totalBytes -gt 64MB) {
        throw 'Task-pack catalogs exceed the 64 MiB aggregate scan budget; nothing was copied.'
    }

    $text = Get-Content -LiteralPath $file.FullName -Raw -Encoding UTF8
    $packs = Read-IniSection -Text $text -SectionName 'MissionPack'
    if ($packs.Count -eq 0) {
        continue
    }

    $fileHasIdentity = $false
    $fileMatches = $false
    foreach ($packId in $packs.Keys) {
        $pack = Read-IniSection -Text $text -SectionName ([string]$packId)
        $modValue = [string]$pack['Mod']
        $defaultModValue = [string]$pack['DefaultMod']
        $missionValue = [string]$pack['Mission']
        $missionNormalized = $missionValue.Trim().Replace('/', '\')
        $missionIsModPath = $missionNormalized -match '^(?i:Mod&AI|Mods)\\'

        if (-not [string]::IsNullOrWhiteSpace($modValue) -or -not [string]::IsNullOrWhiteSpace($defaultModValue) -or $missionIsModPath) {
            $fileHasIdentity = $true
        }

        $candidateNames = @()
        if (-not [string]::IsNullOrWhiteSpace($modValue)) {
            $candidateNames += (Get-IdentityLeaf -Value $modValue).ToLowerInvariant()
        }
        if (-not [string]::IsNullOrWhiteSpace($defaultModValue)) {
            $candidateNames += (Get-IdentityLeaf -Value $defaultModValue).ToLowerInvariant()
        }
        if ($missionIsModPath) {
            $candidateNames += (Get-IdentityLeaf -Value $missionValue).ToLowerInvariant()
        }

        foreach ($candidate in $candidateNames) {
            if ($activeNames -contains $candidate) {
                $fileMatches = $true
                break
            }
        }
        if ($fileMatches) {
            break
        }
    }

    # Global Reunion catalogs may contain hundreds of unrelated task packs.
    # Never copy a file unless its Mod= or Mod&AI\... identity matches this MOD.
    if ($fileHasIdentity -and $fileMatches) {
        $matchedCatalogs.Add($file.FullName)
    }
}

if ($matchedCatalogs.Count -eq 0) {
    throw "No Reunion Battle*.ini catalog matched this MOD. Compare its folder/mod.ini Name with the task-pack sections' Mod= and Mission= values. Nothing was copied."
}

if (-not (Test-Path -LiteralPath $targetDirectory -PathType Container)) {
    if ($PSCmdlet.ShouldProcess($targetDirectory, 'Create the MOD task-pack directory')) {
        New-Item -ItemType Directory -Path $targetDirectory -Force | Out-Null
    }
}

Write-Host "MOD: $modRoot"
Write-Host "Matched task-pack catalogs: $($matchedCatalogs.Count)"
foreach ($source in $matchedCatalogs) {
    $destination = Join-Path $targetDirectory (Split-Path -Path $source -Leaf)
    if (Test-Path -LiteralPath $destination -PathType Leaf) {
        $sourceHash = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
        $targetHash = (Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash
        if ($sourceHash -eq $targetHash) {
            Write-Host "Already current: $(Split-Path -Path $source -Leaf)"
            continue
        }
        throw "Refusing to overwrite a different existing catalog: $destination"
    }

    if ($PSCmdlet.ShouldProcess($destination, "Copy $([IO.Path]::GetFileName($source))")) {
        Copy-Item -LiteralPath $source -Destination $destination
        Write-Host "Imported: $(Split-Path -Path $source -Leaf)"
    }
}

if ($WhatIfPreference) {
    Write-Host 'Preview complete. Rerun without -WhatIf to import the matching catalogs.'
} else {
    Write-Host 'Import complete. Start IronSandbox and open Campaign Missions for this MOD.'
}
