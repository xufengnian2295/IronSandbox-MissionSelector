# Refresh the dedicated CnCNet client's campaign selector from one selected IronSandbox mod.
# Run after the CnCNet profile has been installed. This changes only the managed
# campaign catalog and updates its restore receipt so Restore remains safe.
[CmdletBinding(SupportsShouldProcess = $true)]
param(
    [Parameter(Mandatory = $true)][string]$ClientDirectory,
    [Parameter(Mandatory = $true)][string]$ModDirectory
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = (Resolve-Path -LiteralPath $ClientDirectory).ProviderPath.TrimEnd('\', '/')
$mod = (Resolve-Path -LiteralPath $ModDirectory).ProviderPath.TrimEnd('\', '/')
$exe = Join-Path $root 'vera20k.exe'
$manifestPath = Join-Path $root 'VERA20k-client-backup/manifest.json'
$catalogRelative = 'INI/VERA20kBattles.ini'
$catalogPath = Join-Path $root $catalogRelative
$utf8 = New-Object System.Text.UTF8Encoding($false)

if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
    throw "Missing IronSandbox executable: $exe"
}
if (-not (Test-Path -LiteralPath $manifestPath -PathType Leaf)) {
    throw 'The CnCNet profile backup manifest is missing. Install the profile first.'
}
if (-not (Test-Path -LiteralPath $catalogPath -PathType Leaf)) {
    throw "The managed campaign catalog is missing: $catalogPath"
}
foreach ($process in Get-Process) {
    try { $processPath = $process.Path } catch { continue }
    if ($processPath -and $processPath.StartsWith($root + '\', [StringComparison]::OrdinalIgnoreCase)) {
        throw "Close CnCNet/IronSandbox processes running from this client directory first: $($process.ProcessName)"
    }
}

$manifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
if ($manifest.Schema -ne 1 -or $manifest.ClientDirectory -ne $root) {
    throw 'The backup manifest does not belong to this client directory.'
}
$entry = @($manifest.Files | Where-Object { $_.RelativePath -eq $catalogRelative })
if ($entry.Count -ne 1) {
    throw "The backup manifest does not manage $catalogRelative."
}
$entry = $entry[0]
$currentHash = (Get-FileHash -LiteralPath $catalogPath -Algorithm SHA256).Hash
if ($currentHash -ne $entry.InstalledSha256) {
    throw 'The campaign catalog was edited after installation. Preserve your changes before refreshing it.'
}

$stderrPath = Join-Path ([IO.Path]::GetTempPath()) ('ironsandbox-probe-' + [Guid]::NewGuid().ToString('N') + '.log')
try {
    $probeLines = & $exe '--settings-dir' $root '--probe' '--mod' $mod 2> $stderrPath
    $exitCode = $LASTEXITCODE
    if ($exitCode -ne 0) {
        $reason = if (Test-Path -LiteralPath $stderrPath) { Get-Content -LiteralPath $stderrPath -Raw } else { '' }
        throw "IronSandbox could not inspect this mod (exit $exitCode). $reason"
    }
    $json = [string]::Join([Environment]::NewLine, @($probeLines))
    try { $probe = $json | ConvertFrom-Json }
    catch { throw "IronSandbox returned invalid probe JSON: $($_.Exception.Message)" }
}
finally {
    if (Test-Path -LiteralPath $stderrPath) { Remove-Item -LiteralPath $stderrPath -Force }
}

$missions = @($probe.campaigns)
if ($missions.Count -eq 0) {
    throw 'The selected mod exposes no playable campaign missions to IronSandbox. The existing catalog was left unchanged.'
}

$lines = [Collections.Generic.List[string]]::new()
$lines.Add('; Generated from IronSandbox --probe. Do not edit by hand; rerun Refresh-VERA20kCampaigns.ps1.')
$lines.Add('[Battles]')
for ($i = 0; $i -lt $missions.Count; $i++) {
    $lines.Add("$i=VERA_MISSION_$('{0:D3}' -f $i)")
}
for ($i = 0; $i -lt $missions.Count; $i++) {
    $mission = $missions[$i]
    $scenario = ([string]$mission.scenario).Replace("`r", '').Replace("`n", '').Trim()
    $name = ([string]$mission.name).Replace("`r", ' ').Replace("`n", ' ').Trim()
    if ([string]::IsNullOrWhiteSpace($scenario)) {
        throw "Mission row $i has no scenario. The existing catalog was left unchanged."
    }
    if ([string]::IsNullOrWhiteSpace($name)) { $name = $scenario }
    $lines.Add('')
    $lines.Add("[VERA_MISSION_$('{0:D3}' -f $i)]")
    $lines.Add("Scenario=$scenario")
    $lines.Add("Description=$name")
    # Side is CnCNet selector metadata only for this adapter; IronSandbox
    # resolves the selected mission by Scenario, not by Side/CampaignID.
    $lines.Add('Side=0')
    $lines.Add('SideName=Allied')
    $lines.Add('RequiredAddon=true')
}
$contents = [string]::Join("`r`n", $lines) + "`r`n"
$sha = [Security.Cryptography.SHA256]::Create()
try {
    $newHash = [BitConverter]::ToString($sha.ComputeHash($utf8.GetBytes($contents))).Replace('-', '')
}
finally {
    $sha.Dispose()
}

Write-Host "Selected mod: $mod"
Write-Host "Missions discovered: $($missions.Count)"
Write-Host "Target: $catalogPath"
if (-not $PSCmdlet.ShouldProcess($catalogPath, "Replace the managed catalog with $($missions.Count) discovered missions")) {
    return
}

$tempCatalog = $catalogPath + '.tmp'
$tempManifest = $manifestPath + '.tmp'
[IO.File]::WriteAllText($tempCatalog, $contents, $utf8)
Move-Item -LiteralPath $tempCatalog -Destination $catalogPath -Force
$entry.InstalledSha256 = $newHash
[IO.File]::WriteAllText($tempManifest, ($manifest | ConvertTo-Json -Depth 8), $utf8)
Move-Item -LiteralPath $tempManifest -Destination $manifestPath -Force

Write-Host "Updated campaign selector with $($missions.Count) missions. Restart the CnCNet client to load the new list."
