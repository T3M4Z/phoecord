# Signs the plugin data bundle or the official plugin list (docs/plugin-updates.md, RUNBOOK 3m).
#
# Usage:
#   powershell -File scripts/sign-data.ps1                       # plugin-data/data.json
#   powershell -File scripts/sign-data.ps1 -Catalog <plugins.json>
#
# For the bundle it fills every "sha256" from the file at "path", raises "serial" by one, then
# signs. Needs minisign and the release key.
param(
    [string]$Catalog,
    [string]$SecretKey = (Join-Path $env:USERPROFILE '.minisign\phoecord-update.key'),
    [string]$PublicKey = 'crates/phoecord-installer/update-key-2.pub'
)
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

function Find-Minisign {
    $c = Get-Command minisign -ErrorAction SilentlyContinue
    if ($c) { return $c.Source }
    $w = Join-Path $env:LOCALAPPDATA 'Microsoft\WinGet\Packages\jedisct1.minisign_Microsoft.Winget.Source_8wekyb3d8bbwe\minisign-win64\x86_64\minisign.exe'
    if (Test-Path $w) { return $w }
    throw 'minisign not found: winget install jedisct1.minisign'
}
$minisign = Find-Minisign
if (-not (Test-Path $SecretKey)) { throw "secret key not found: $SecretKey" }

if ($Catalog) {
    $file = (Resolve-Path $Catalog).Path
    $comment = 'phoecord-catalog'
}
else {
    $file = (Resolve-Path 'plugin-data/data.json').Path
    $dir = Split-Path $file
    $m = Get-Content $file -Raw -Encoding UTF8 | ConvertFrom-Json
    foreach ($item in @($m.files) + @($m.hotfixes)) {
        if (-not $item) { continue }
        $hash = (Get-FileHash (Join-Path $dir $item.path) -Algorithm SHA256).Hash.ToLower()
        $item | Add-Member -NotePropertyName sha256 -NotePropertyValue $hash -Force
    }
    $m.serial = [int64]$m.serial + 1
    $json = (ConvertTo-Json $m -Depth 8) + "`n"
    [System.IO.File]::WriteAllText($file, $json, (New-Object System.Text.UTF8Encoding($false)))
    $comment = "phoecord-data $($m.serial)"
}

$sig = "$file.minisig"
& $minisign -S -s $SecretKey -m $file -x $sig -t $comment
if ($LASTEXITCODE -ne 0) { throw 'minisign -S failed' }
& $minisign -V -p $PublicKey -m $file -x $sig
if ($LASTEXITCODE -ne 0) { throw "the signature does not verify with $PublicKey (wrong secret key?)" }
Write-Host "$file signed: $comment"
