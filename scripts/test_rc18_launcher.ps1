# Offline PowerShell checks. Pass the original release ZIP to test staging as well.
param([string]$ReleaseZip)
$ErrorActionPreference = 'Stop'
$env:RC18_SCRIPT = Join-Path $PSScriptRoot 'RC18.cmd'
$source = ([IO.File]::ReadAllText($env:RC18_SCRIPT) -split '(?m)^# POWERSHELL\r?$',2)[1]
$null = [scriptblock]::Create($source)
$oldLocal = $env:LOCALAPPDATA
$env:LOCALAPPDATA = Join-Path ([IO.Path]::GetTempPath()) ('QA ! ' + [guid]::NewGuid().ToString('N'))
function Assert-True($ok, $name) { if (!$ok) { throw $name } }
try {
    . ([scriptblock]::Create(($source -split '(?m)^# MAIN')[0]))
    Assert-True (Test-PhoenixPath "$env:LOCALAPPDATA\DiscordPhoenix\app\Discord.exe") 'native'
    Assert-True (Test-PhoenixPath "$env:LOCALAPPDATA\Discord\phoenix-2.0.101989\DiscordDevelopment.exe") 'early access'
    Assert-True (!(Test-PhoenixPath "$env:LOCALAPPDATA\Discord\app-1.0\Discord.exe")) 'do not close ordinary Discord'
    Assert-True (!(Test-PhoenixPath "$env:LOCALAPPDATA\DiscordPhoenix\app\Other.exe")) 'unrelated process'
    [void][IO.Directory]::CreateDirectory($store)
    $log = Join-Path $store 'synthetic.log'
    @(
        '[1.000] [pid 22] context menu: channel menu off (old)'
        '[2.000] [pid 24] context menu: channel menu off (other process)'
        '[2.000] [pid 22] launched with transport proxy'
        '[2.001] [pid 22] channel tabs: build 1.0.0-rc.18+g29e4da728594'
        '[2.002] [pid 22] context menu: hooked (user, channel); plugin entries show there'
        '[2.003] [pid 22] context menu: 0 PhoeCord entr(y/ies) appended to a channel menu section [private]'
        '[2.004] [pid 22] context menu: user menu: 3 entr(y/ies) appended at address private'
        '[2.005] [pid 22] ui check after 15 s: private; menu hooks entered: message build 1, user builder 2, rows passes 3, MenuItem grow 4, push helpers 5, server record pass 0'
    ) | Set-Content -LiteralPath $log -Encoding UTF8
    $summary = @(Read-Evidence $log 22 1500)
    foreach ($value in 'RC18 build = True','channel hooked = True','channel first rows = 0','user last logged rows = 3','push = 5') {
        Assert-True ($summary -contains $value) $value
    }
    Assert-True (!($summary -match 'private|channel off|pid')) 'privacy and isolation'
    function Invoke-WebRequest { throw 'tests must stay offline' }
    function Get-Phoenix { throw 'no client access in tests' }
    function Get-Proxies { throw 'no proxy access in tests' }
    $root = $env:LOCALAPPDATA
    $empty = Join-Path $root 'phoecord.exe'
    [IO.File]::WriteAllBytes($empty,[byte[]]@())
    Assert-True ((Get-FileState $empty $exeHash) -eq 'empty') 'empty executable'
    $refused = $false
    try { New-VerifiedCopy } catch { $refused = $_.Exception.Message -eq 'tests must stay offline' }
    Assert-True $refused 'no unverified fallback'
    if ($ReleaseZip) {
        Copy-Item -LiteralPath $ReleaseZip -Destination (Join-Path $root $archive)
        $dir = New-VerifiedCopy
        Assert-True (Test-Pair $dir) 'release hashes'
        Assert-True ((Get-Item -LiteralPath $empty).Length -eq 0) 'original preserved'
        [IO.File]::WriteAllText((Join-Path $dir 'version.dll'),'wrong')
        Assert-True (!(Test-Pair $dir)) 'unexpected root DLL'
    }
    'RC18 launcher checks passed'
} finally {
    [IO.Directory]::Delete($env:LOCALAPPDATA,$true)
    $env:LOCALAPPDATA = $oldLocal
}
