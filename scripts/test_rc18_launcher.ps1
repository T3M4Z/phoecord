# Offline PowerShell checks. Pass the original release ZIP to test staging as well.
param([string]$ReleaseZip, [string]$CompatibilityZip)
$ErrorActionPreference = 'Stop'
$env:RC18_SCRIPT = Join-Path $PSScriptRoot 'RC18.cmd'
$source = ([IO.File]::ReadAllText($env:RC18_SCRIPT) -split '(?m)^# POWERSHELL\r?$',2)[1]
$null = [scriptblock]::Create($source)
$oldLocal = $env:LOCALAPPDATA
$env:LOCALAPPDATA = Join-Path ([IO.Path]::GetTempPath()) ('QA ! ' + [guid]::NewGuid().ToString('N'))
function Assert-True($ok, $name) { if (!$ok) { throw $name } }
try {
    . ([scriptblock]::Create(($source -split '(?m)^# MAIN')[0]))
    if ($CompatibilityZip) {
        $verification = [ordered]@{}
        try { $copy = New-VerifiedCompatibilityCopy $CompatibilityZip $verification }
        finally { $verification.GetEnumerator() | ForEach-Object { "$($_.Key) = $($_.Value)" } }
        $exeHash = $copy.ExeHash
        $dllHash = $copy.DllHash
        Assert-True (Test-Pair $copy.Directory) 'pinned Actions artifact'
        'Pinned Windows compatibility artifact verified'
        return
    }
    Assert-True (Test-PhoenixPath "$env:LOCALAPPDATA\DiscordPhoenix\app\Discord.exe") 'native'
    Assert-True (Test-PhoenixPath "$env:LOCALAPPDATA\Discord\phoenix-2.0.101989\DiscordDevelopment.exe") 'early access'
    Assert-True (!(Test-PhoenixPath "$env:LOCALAPPDATA\Discord\app-1.0\Discord.exe")) 'do not close ordinary Discord'
    Assert-True (!(Test-PhoenixPath "$env:LOCALAPPDATA\DiscordPhoenix\app\Other.exe")) 'unrelated process'
    Assert-True (Test-StagedProxyPath "$store\0123456789abcdef0123456789abcdef\phoecord.exe") 'previous staged candidate'
    Assert-True (!(Test-StagedProxyPath "$store\another-project\phoecord.exe")) 'do not stop another proxy'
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
        '[2.006] [pid 22] context menu: DM row menu builder hooked; DM rows get the user menu entries'
        '[2.007] [pid 22] context menu: first DM row menu built (user id read, channel id read)'
        '[2.008] [pid 22] context menu: DM row menu: PhoeCord user menu entries put in at rows pass 1 (length 4 -> 6)'
        '[2.009] [pid 22] channel tabs: native mouse release sampled'
        '[2.009] [pid 22] channel tabs: native menu event decoded'
        '[2.010] [pid 22] channel tabs: native menu modifier matched'
        '[2.011] [pid 22] channel tabs: menu shortcut route selected'
        '[2.012] [pid 22] channel tabs: navigation confirmed (server to dm)'
        '[2.013] [pid 22] channel tabs: menu shortcut navigation confirmed'
    ) | Set-Content -LiteralPath $log -Encoding UTF8
    $summary = @(Read-Evidence $log 22 1500)
    foreach ($value in 'RC18 build = 1','ChannelTabs build = 1.0.0-rc.18+g29e4da728594','channel hooked = True','channel first rows = 0','user last logged rows = 3','push = 5','DM builder hooked = 1','DM builder entered = 1','DM rows added = 2','native mouse release sampled = 1','native menu event decoded = 1','native menu modifier matched = 1','menu shortcut route selected = 1','menu shortcut navigation confirmed = 1') {
        Assert-True ($summary -contains $value) $value
    }
    Assert-True (!($summary -match 'private|channel off|pid')) 'privacy and isolation'
    $build = '[3.003] [pid 22] channel tabs: build 1.0.0-rc.18+g29e4da728594'
    @(
        '[3.000] [pid 22] phoecord-loader 1.4.0 started in private'
        '[3.001] [pid 22] context menu: no menu layout for build 2.0.102170; the message, user and channel menus are off'
        '[3.002] [pid 22] context menu: server menu off (private)'
        $build
        '[3.004] [pid 22] ui check after 15 s: private; menu hooks entered: not hooked'
        '[3.005] [pid 23] context menu: hooked (user); plugin entries show there'
        '[4.000] [pid 22] phoecord-loader 1.5.0 started in private'
        '[4.001] [pid 22] context menu: hooked (user); plugin entries show there'
    ) | Add-Content -LiteralPath $log -Encoding UTF8
    $summary = @(Read-LastRC18 $log)
    Assert-True ($summary -contains 'menu layout unavailable = 1') 'layout failure before build'
    Assert-True ($summary -contains 'sample not hooked = 1') 'not hooked sample'
    Assert-True ($summary -contains 'server off = 1') 'independent server result'
    Assert-True (!($summary -match 'private|user hooked|pid|menu registration')) 'reused PID'
    @('[5.000] [pid 22] phoecord-loader 1.4.0 started in private',
      '[5.001] [pid 22] context menu: not installed (detour error: private)',
      $build.Replace('3.003','5.003').Replace('29e4da728594','4cfc54bc315a')) | Add-Content -LiteralPath $log -Encoding UTF8
    $summary = @(Read-LastRC18 $log)
    Assert-True ($summary -contains 'ChannelTabs build = 1.0.0-rc.18+g4cfc54bc315a') 'candidate build'
    Assert-True ($summary -contains 'install category = detour error') 'installation failure'
    Assert-True (!($summary -match 'private|layout unavailable')) 'only last RC18'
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
    # Simulate the Actions artifact without needing access to its storage.
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $fixture = Join-Path $root 'compat fixture'
    [void][IO.Directory]::CreateDirectory((Join-Path $fixture 'loader'))
    [IO.File]::WriteAllText((Join-Path $fixture 'phoecord.exe'),'synthetic EXE')
    [IO.File]::WriteAllText((Join-Path $fixture 'loader/version.dll'),'synthetic DLL')
    [IO.File]::WriteAllText((Join-Path $fixture 'BUILD.txt'),"Commit $compatCommit`n")
    $zip = Join-Path $root 'renamed candidate (1).zip'
    [IO.Compression.ZipFile]::CreateFromDirectory($fixture,$zip,'Optimal',$true)
    $verification = [ordered]@{}
    $refused = $false
    try { New-VerifiedCompatibilityCopy $zip $verification } catch { $refused = $_.Exception.Message -eq 'compatibility archive hash' }
    Assert-True $refused 'wrong compatibility archive rejected'
    Assert-True ($verification['Compatibility ZIP result'] -eq 'SHA256 mismatch') 'mismatch reported'
    Assert-True ($verification['Compatibility ZIP bytes'] -eq (Get-Item -LiteralPath $zip).Length) 'size reported'
    $compatArchiveHash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash
    Assert-True ($verification['Compatibility ZIP SHA256'] -eq $compatArchiveHash) 'actual hash reported'

    $verification = [ordered]@{}
    $refused = $false
    try { New-VerifiedCompatibilityCopy (Join-Path $root 'missing.zip') $verification } catch { $refused = $true }
    Assert-True $refused 'missing archive rejected'
    Assert-True ($verification['Compatibility ZIP result'] -eq 'cannot open file') 'missing input reported separately'

    $verification = [ordered]@{}
    $copy = New-VerifiedCompatibilityCopy $zip $verification
    Assert-True ($verification['Compatibility ZIP result'] -eq 'verified') 'success reported'
    $exeHash = $copy.ExeHash
    $dllHash = $copy.DllHash
    Assert-True (Test-Pair $copy.Directory) 'verified compatibility copy'
    Assert-True ((Get-Item -LiteralPath $empty).Length -eq 0) 'legacy file untouched'
    Assert-True (!(Test-Path -LiteralPath (Join-Path $copy.Directory 'BUILD.txt'))) 'runtime files only'
    'RC18 launcher checks passed'
} finally {
    [IO.Directory]::Delete($env:LOCALAPPDATA,$true)
    $env:LOCALAPPDATA = $oldLocal
}
