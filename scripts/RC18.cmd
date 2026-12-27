@echo off
setlocal DisableDelayedExpansion
set "RC18_SCRIPT=%~f0"
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -STA -Command "$text=[IO.File]::ReadAllText($env:RC18_SCRIPT); & ([scriptblock]::Create(($text -split '(?m)^# POWERSHELL\r?$',2)[1]))"
if errorlevel 1 pause
exit /b
# POWERSHELL
$ErrorActionPreference = 'Stop'
$root = Split-Path -LiteralPath $env:RC18_SCRIPT
$store = Join-Path $env:LOCALAPPDATA 'PhoeCord-RC18-QA'
$log = Join-Path $env:LOCALAPPDATA 'PhoeCord\loader.log'
$archive = 'phoecord-channel-tabs-1.0.0-rc.18-windows-x86_64.zip'
$release = 'https://github.com/T3M4Z/phoecord/releases/download/channel-tabs-1.0.0-rc.18/'
$zipHash = '35dbd48d0897904461709434016fb000d9cbd7305f190b9efc32ae5ab402eabc'
$exeHash = '12a855233ce17fdff7210c8fbe411e4086834b1f4c7d5ab7cee4adb3dd256c6b'
$dllHash = 'b7095c17773af1c8f96004724f80e38218de8753a9baf827e5dfbe5ec16022e6'
$officialExeHash = $exeHash
$compatArchive = 'rc18-menu-compat-windows-x86_64.zip'
$compatArchiveHash = '1cca0b3496d431e2240b512cb9af7a0c9c4592db8a51fd8974c04fd3d9143cba'
$compatCommit = '3001f6ed6fbb9f71b0538ed865672f35ceba0a08'
$session = (Get-Process -Id $PID).SessionId
$buildLine = '^channel tabs: build (1\.0\.0-rc\.18\+g[0-9a-f]{12})$'

function Get-FileState($path, $expected) {
    try {
        if (![IO.File]::Exists($path)) { return 'missing' }
        if ((Get-Item -LiteralPath $path).Length -eq 0) { return 'empty' }
        if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -eq $expected) { return 'RC18' }
        return 'different'
    } catch { return 'unreadable' }
}

function Test-Pair($folder) {
    return ((Get-FileState (Join-Path $folder 'phoecord.exe') $exeHash) -eq 'RC18' -and
            (Get-FileState (Join-Path $folder 'loader/version.dll') $dllHash) -eq 'RC18' -and
            !(Test-Path -LiteralPath (Join-Path $folder 'version.dll')))
}

function New-VerifiedCopy {
    $dir = Join-Path $store 'runtime'
    if (Test-Pair $dir) { return $dir }
    if (Test-Path -LiteralPath $dir) { $dir = Join-Path $store ([guid]::NewGuid().ToString('N')) }
    [void][IO.Directory]::CreateDirectory((Join-Path $dir 'loader'))
    $files = @('phoecord.exe','loader/version.dll')
    if (Test-Pair $root) {
        foreach ($file in $files) {
            [IO.File]::Copy((Join-Path $root $file),(Join-Path $dir $file))
        }
    } else {
        $zip = Join-Path $root $archive
        if ((Get-FileState $zip $zipHash) -ne 'RC18') { $zip = Join-Path $store $archive }
        if ((Get-FileState $zip $zipHash) -ne 'RC18') {
            Write-Host 'Загрузка RC18 с GitHub (около 50 МБ)...'
            $temp = Join-Path $dir 'download.zip'
            [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
            Invoke-WebRequest -UseBasicParsing -Uri ($release + $archive) -OutFile $temp
            if ((Get-FileState $temp $zipHash) -ne 'RC18') { throw 'zip' }
            if (![IO.File]::Exists($zip)) { [IO.File]::Move($temp,$zip) } else { $zip = $temp }
        }
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $reader = [IO.Compression.ZipFile]::OpenRead($zip)
        try {
            foreach ($file in $files) {
                [IO.Compression.ZipFileExtensions]::ExtractToFile($reader.GetEntry($file),(Join-Path $dir $file))
            }
        } finally { $reader.Dispose() }
    }
    if (!(Test-Pair $dir)) { throw 'pair' }
    return $dir
}

function Select-CompatibilityArchive {
    Add-Type -AssemblyName System.Windows.Forms
    $dialog = New-Object System.Windows.Forms.OpenFileDialog
    try {
        $dialog.Title = 'Выберите скачанный ZIP сборки проверки меню'
        $dialog.Filter = 'ZIP (*.zip)|*.zip'
        $dialog.CheckFileExists = $true
        $dialog.Multiselect = $false
        $dialog.RestoreDirectory = $true
        $dialog.InitialDirectory = $root
        if (Test-Path -LiteralPath (Join-Path $root $compatArchive) -PathType Leaf) {
            $dialog.FileName = $compatArchive
        } else {
            $downloads = Join-Path ([Environment]::GetFolderPath('UserProfile')) 'Downloads'
            if (Test-Path -LiteralPath $downloads -PathType Container) {
                $dialog.InitialDirectory = $downloads
            }
        }
        if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
            return $dialog.FileName
        }
    } finally { $dialog.Dispose() }
}

# Keep the verified ZIP open while extracting only the two runtime files.
function New-VerifiedCompatibilityCopy($zip, $verification = [ordered]@{}) {
    $verification['Compatibility ZIP result'] = 'archive support unavailable'
    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $verification['Compatibility ZIP result'] = 'cannot open file'
    $stream = [IO.File]::Open($zip,'Open','Read','Read')
    try {
        $verification['Compatibility ZIP bytes'] = $stream.Length
        $verification['Compatibility ZIP result'] = 'cannot compute SHA256'
        $sha = [Security.Cryptography.SHA256]::Create()
        try {
            $actualHash = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-','')
        } finally { $sha.Dispose() }
        $verification['Compatibility ZIP SHA256'] = $actualHash
        if ($actualHash -ne $compatArchiveHash) {
            $verification['Compatibility ZIP result'] = 'SHA256 mismatch'
            throw 'compatibility archive hash'
        }
        $verification['Compatibility ZIP result'] = 'cannot open ZIP directory'
        $stream.Position = 0
        $reader = [IO.Compression.ZipArchive]::new($stream,[IO.Compression.ZipArchiveMode]::Read,$true)
        try {
            $entries = @{}
            foreach ($entry in $reader.Entries) {
                $name = $entry.FullName.Replace('\','/')
                if ($entries.ContainsKey($name)) { throw 'duplicate ZIP entry' }
                $entries[$name] = $entry
            }
            $manifests = @($entries.Keys | Where-Object { $_ -cmatch '(^|/)BUILD\.txt$' })
            if ($manifests.Count -ne 1) {
                $verification['Compatibility ZIP result'] = 'missing or ambiguous BUILD.txt'
                throw 'compatibility manifest entry'
            }
            $manifestPath = $manifests[0]
            $prefix = $manifestPath.Substring(0, $manifestPath.Length - 'BUILD.txt'.Length)
            $verification['Compatibility ZIP result'] = 'cannot read BUILD.txt'
            $manifest = [IO.StreamReader]::new($entries[$manifestPath].Open())
            try { $build = $manifest.ReadToEnd() } finally { $manifest.Dispose() }
            if (($build -split '\r?\n') -notcontains "Commit $compatCommit") {
                $verification['Compatibility ZIP result'] = 'unexpected build commit'
                throw 'compatibility manifest'
            }
            $files = 'phoecord.exe','loader/version.dll'
            foreach ($file in $files) {
                if (!$entries.ContainsKey($prefix + $file)) {
                    $verification['Compatibility ZIP result'] = "missing $file"
                    throw 'compatibility binary entry'
                }
            }
            $verification['Compatibility ZIP result'] = 'cannot extract or read binaries'
            $dir = Join-Path $store ([guid]::NewGuid().ToString('N'))
            [void][IO.Directory]::CreateDirectory((Join-Path $dir 'loader'))
            foreach ($file in $files) {
                [IO.Compression.ZipFileExtensions]::ExtractToFile($entries[$prefix + $file],(Join-Path $dir $file))
            }
            $copy = [pscustomobject]@{
                Directory = $dir
                ExeHash = (Get-FileHash -LiteralPath (Join-Path $dir 'phoecord.exe') -Algorithm SHA256).Hash
                DllHash = (Get-FileHash -LiteralPath (Join-Path $dir 'loader/version.dll') -Algorithm SHA256).Hash
            }
            $verification['Compatibility ZIP result'] = 'verified'
            return $copy
        } finally { $reader.Dispose() }
    } finally { $stream.Dispose() }
}

function Test-PhoenixPath($path) {
    if (!$path) { return $false }
    $local = [regex]::Escape($env:LOCALAPPDATA)
    return $path -match ('^' + $local + '\\(?:DiscordPhoenix\\app|Discord\\phoenix-[0-9.]+)\\Discord(?:Development|PTB|Canary)?\.exe$')
}

function Get-Phoenix {
    Get-Process -Name Discord,DiscordDevelopment,DiscordPTB,DiscordCanary -ErrorAction SilentlyContinue |
        Where-Object { $_.SessionId -eq $session -and (Test-PhoenixPath $_.Path) }
}

function Get-Proxies {
    Get-Process -Name phoecord -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq $session }
}

function Test-StagedProxyPath($path) {
    $escaped = [regex]::Escape($store)
    return $path -match ('^' + $escaped + '\\(?:runtime|[0-9a-f]{32})\\phoecord\.exe$')
}

function Stop-TestClients {
    $clients = @(Get-Phoenix)
    $proxies = @(Get-Proxies)
    foreach ($p in $proxies) {
        if (!$p.Path -or ($p.Path -ne (Join-Path $env:LOCALAPPDATA 'PhoeCord\phoecord.exe') -and
            (Get-FileState $p.Path $exeHash) -ne 'RC18' -and
            (Get-FileState $p.Path $officialExeHash) -ne 'RC18' -and
            !(Test-StagedProxyPath $p.Path))) { throw 'unknown proxy' }
    }
    foreach ($p in $clients) { if (!$p.HasExited) { [void]$p.CloseMainWindow() } }
    for ($i=0; $i -lt 8 -and @(Get-Phoenix).Count; $i++) { Start-Sleep 1 }
    if (@(Get-Phoenix).Count) {
        if ((Read-Host 'Phoenix остался в трее. Закройте его вручную или введите 1 для принудительного выхода. Enter отменяет') -ne '1') {
            if (@(Get-Phoenix).Count) { throw 'tray' }
        } else {
            foreach ($p in $clients) { if (!$p.HasExited) { $p.Kill(); [void]$p.WaitForExit(5000) } }
        }
    }
    if (@(Get-Phoenix).Count) { throw 'tray' }
    foreach ($p in $proxies) {
        if (!$p.HasExited) { $p.Kill(); [void]$p.WaitForExit(5000) }
    }
    if (@(Get-Proxies).Count) { throw 'proxy' }
}

# Only fixed labels and numeric counters may reach the report.
function Read-Evidence($path, $processId, $since, $first=1, $end=[long]::MaxValue) {
    $seen = [ordered]@{}
    if (![IO.File]::Exists($path)) { return 'log missing' }
    $stream = [IO.File]::Open($path,'Open','Read','ReadWrite, Delete')
    $reader = [IO.StreamReader]::new($stream)
    try {
        $number = 0
        while ($null -ne ($line = $reader.ReadLine())) {
            $number++
            if ($number -ge $end) { break }
            if ($number -lt $first) { continue }
            if ($line -notmatch '^\[(\d+)\.(\d{3})\] \[pid (\d+)\] (.*)$') { continue }
            if ($Matches[3] -ne "$processId" -or ([long]$Matches[1]*1000 + [int]$Matches[2]) -lt $since) { continue }
            $msg = $Matches[4]
            switch -Regex ($msg) {
                '^phoecord-loader .* started in ' { $seen.Clear(); $seen['loader start']=1 }
                '^client build: version (\d+\.\d+\.\d+(?:\.\d+)?) ' { $seen['Phoenix version']=$Matches[1] }
                '^launched with transport (proxy|in-process)$' { $seen['transport']=$Matches[1] }
                $buildLine {
                    $seen['RC18 build']=1
                    $seen['ChannelTabs build']=$Matches[1]
                }
                '^channel tabs: (mounted on app content|mounted on chat pane|diagnostics enabled|diagnostics disabled|native menu opened|native action accepted|native mouse release sampled|native menu event decoded|native menu modifier matched|native menu modifier rejected|native menu modifier unavailable|native menu action not queued|native DM entry selected|native channel entry selected|native click without a bound window and frame|native click with stale frame|window input ready|window input unavailable|shortcut accepted|menu painted|navigation requested)$' { $seen[$Matches[1]]=1 }
                '^channel tabs: (menu shortcut (?:route selected|destination unavailable|has no tab slot|destination already shown or pending|navigation (?:confirmed|superseded|handed off|failed)))$' {
                    $seen[$Matches[1]]=1
                }
                '^channel tabs: navigation confirmed \(' { $seen['navigation confirmed']=1 }
                '^settings page: (hooked|no plugin list from the proxy|nothing drawn)' { $seen[$Matches[1] + ' (settings)']=1 }
                '^context menu: hooked' {
                    $seen['menu registration']=1
                    if ($msg -match '^context menu: hooked \(([a-z, ]+)\)') {
                        $names=$Matches[1] -split ', *'
                        foreach ($kind in 'channel','user','server','message') { $seen["$kind hooked"]=($names -contains $kind) }
                    }
                }
                '^context menu: no menu layout for build ' { $seen['menu layout unavailable']=1 }
                '^context menu: not installed ' { $seen['menu install failed']=1 }
                '^context menu: not installed \((detour error|patch error|could not suspend all threads|a thread was executing inside the patch site)' { $seen['install category']=$Matches[1] }
                '^context menu: off ' { $seen['menu subsystem off']=1 }
                '^context menu: not on this architecture' { $seen['menu architecture unsupported']=1 }
                '^context menu: hook sites as the code is now:' { $seen['menu sites reported']=1 }
                '^ui check after \d+ s: .*; menu hooks entered: not hooked$' { $seen['sample not hooked']=1 }
                '^context menu: (message|user|channel|server) menu off ' { $seen[$Matches[1] + ' off']=1 }
                '^context menu: DM row menu builder hooked' { $seen['DM builder hooked']=1 }
                '^context menu: (no DM row menu builder|DM row menu off)' { $seen['DM builder unavailable']=1 }
                '^context menu: first DM row menu built ' { $seen['DM builder entered']=1 }
                '^context menu: DM row menu: .* \(length (\d+) -> (\d+)\)' {
                    $seen['DM rows added']=[int]$Matches[2] - [int]$Matches[1]
                }
                '^context menu: first user menu built ' { $seen['user built']=1 }
                '^context menu: first click \(channel_tabs/' { $seen['tabs clicked']=1 }
                '^context menu: (channel|user) menu: (\d+) entr\(y/ies\) appended ' { $seen[$Matches[1] + ' last logged rows']=$Matches[2] }
                '^context menu: (\d+) PhoeCord entr\(y/ies\) appended to a (channel|user) menu section ' { $seen[$Matches[2] + ' first rows']=$Matches[1] }
                '^context menu: (channel|user) menu: a finished Vec .* got no PhoeCord entries:' { $seen[$Matches[1] + ' skipped']=1 }
                '^context menu: the (channel|user) menu.s anchor .*no plugin has an entry' { $seen[$Matches[1] + ' no entries']=1 }
                '^context menu: the (channel|user) menu.s anchor holds no ids' { $seen[$Matches[1] + ' missing ids']=1 }
                '^ui check after \d+ s: .*; menu hooks entered: message build \d+, user builder (\d+), rows passes (\d+), MenuItem grow (\d+), push helpers (\d+), server record pass \d+$' {
                    $seen['user builder']=$Matches[1]; $seen['rows passes']=$Matches[2]; $seen['grow']=$Matches[3]; $seen['push']=$Matches[4]
                }
            }
        }
    } finally { $reader.Dispose() }
    if (!$seen.Count) { return 'no matching log events' }
    if ($seen['menu layout unavailable']) { 'Menu diagnosis = layout unavailable for user/channel' }
    elseif ($seen['menu install failed']) { 'Menu diagnosis = installation failed' }
    elseif ($seen['menu registration']) { 'Menu diagnosis = registration logged, visibility unknown' }
    elseif ($seen['sample not hooked']) { 'Menu diagnosis = not hooked at sample' }
    else { 'Menu diagnosis = registration unknown' }
    foreach ($key in $seen.Keys) { "$key = $($seen[$key])" }
}

# Find the last RC18 build marker and its own startup, even if Phoenix has exited.
function Read-LastRC18($path) {
    if (![IO.File]::Exists($path)) { return 'log missing' }
    $starts = @{}
    $last = $null
    $stream = [IO.File]::Open($path,'Open','Read','ReadWrite, Delete')
    $reader = [IO.StreamReader]::new($stream)
    try {
        $number = 0
        while ($null -ne ($line = $reader.ReadLine())) {
            $number++
            if ($line -notmatch '^\[\d+\.\d{3}\] \[pid (\d+)\] (.*)$') { continue }
            $id = $Matches[1]
            $msg = $Matches[2]
            if ($msg -match '^phoecord-loader .* started in ') {
                if ($last -and $last.id -eq $id -and !$last.end) { $last.end = $number }
                $starts[$id] = $number
            }
            if ($msg -match $buildLine) {
                $first = $starts[$id]
                if (!$first) { $first = $number }
                $last = @{id=$id; first=$first; end=0}
            }
        }
    } finally { $reader.Dispose() }
    if (!$last) { return 'No RC18 launch found' }
    if (!$last.end) { $last.end = $number + 1 }
    $summary = @(Read-Evidence $path $last.id 0 $last.first $last.end)
    if ($summary -contains 'RC18 build = 1') { $summary } else { 'Log changed, retry' }
}

function Get-Snapshot {
    $proxies = @(Get-Proxies)
    "Proxy count = $($proxies.Count)"
    foreach ($p in $proxies) { 'Proxy file against selected build = ' + (Get-FileState $p.Path $exeHash) }
    $clients = @(Get-Phoenix)
    "Phoenix count = $($clients.Count)"
    foreach ($p in $clients) {
        try {
            $dlls = @($p.Modules | Where-Object { $_.ModuleName -eq 'version.dll' })
            if (!$dlls.Count) { 'version.dll not observed' }
            foreach ($m in $dlls) {
                if ($m.FileName -eq (Join-Path $env:SystemRoot 'System32\version.dll')) {
                    'System32 version.dll present'
                } else { 'Non-system-path version.dll on disk = ' + (Get-FileState $m.FileName $dllHash) }
            }
        } catch { 'version.dll unknown' }
        try {
            $start = ([DateTimeOffset]$p.StartTime).ToUnixTimeMilliseconds()
            Read-Evidence $log $p.Id $start
        } catch { 'Log or process unavailable' }
    }
}

# MAIN
$host.UI.RawUI.WindowTitle = 'ChannelTabs RC18'
Write-Host 'ChannelTabs RC18  /  Проверка Windows' -ForegroundColor Cyan
Write-Host '1  Собрать отчёт из открытого Phoenix. Ничего не закрывать.'
Write-Host '2  Перезапуск с исходной RC18. При необходимости скачает её с GitHub.'
Write-Host '3  Последний запуск RC18 из журнала. Даже если Phoenix закрыт.'
Write-Host '4  Перезапуск со сборкой проверки меню. Откроется выбор ZIP из Windows CI.'
Write-Host 'Перед перезапуском сохраните работу. Другие клиенты с общим прокси могут потерять связь.'
Write-Host 'Enter  Выход. Отчёт остаётся на компьютере.'
$choice = Read-Host 'Выберите 1, 2, 3 или 4'
if ($choice -notin '1','2','3','4') { return }
[void][IO.Directory]::CreateDirectory($store)
$out = Join-Path $store ('RC18-' + (Get-Date -Format 'yyyyMMdd-HHmmss-fff') + '.txt')
$report = @('ChannelTabs RC18 / report v8','Missing markers are unknown. Menu rows include all plugins.')
$stage = 'initial checks'
$verification = [ordered]@{}
try {
    if ($choice -eq '3') {
        $stage = 'read last RC18 log'
        $report += 'Historical session / last recorded RC18 build'
        $report += @(Read-LastRC18 $log)
        return
    }
    $report += 'Adjacent EXE = ' + (Get-FileState (Join-Path $root 'phoecord.exe') $exeHash)
    $report += 'Adjacent DLL = ' + (Get-FileState (Join-Path $root 'loader/version.dll') $dllHash)
    $report += 'Root DLL present = ' + (Test-Path -LiteralPath (Join-Path $root 'version.dll'))
    if ($choice -in '2','4') {
        $report += 'Before restart'
        $report += @(Get-Snapshot)
        $stage = 'download / SHA256'
        Write-Host 'Проверяю файлы до закрытия клиента...'
        if ($choice -eq '4') {
            $stage = 'compatibility ZIP'
            $verification['Compatibility ZIP result'] = 'file picker unavailable'
            $compatZip = Select-CompatibilityArchive
            if (!$compatZip) {
                $verification['Compatibility ZIP result'] = 'selection cancelled'
                return
            }
            $copy = New-VerifiedCompatibilityCopy $compatZip $verification
            $dir = $copy.Directory
            $exeHash = $copy.ExeHash
            $dllHash = $copy.DllHash
            $report += "Staged menu compatibility commit = $compatCommit"
        } else {
            $dir = New-VerifiedCopy
        }
        if (!(Test-Pair $dir)) { throw 'pair' }
        $report += 'Staged pair = RC18'
        $stage = 'close Phoenix and proxies'
        Write-Host 'Файлы проверены. Закрываю Phoenix и прокси...'
        Stop-TestClients
        $stage = 'start RC18'
        if (!(Test-Pair $dir)) { throw 'pair' }
        $exe = Join-Path $dir 'phoecord.exe'
        $launch = Start-Process -FilePath $exe -WorkingDirectory $dir -ArgumentList 'launch --channel phoenix --build installed --transport proxy' -PassThru
        Write-Host 'Ожидаю Phoenix. Окно запуска PhoeCord оставьте открытым.'
        for ($i=0; $i -lt 90 -and !@(Get-Phoenix).Count; $i++) {
            if ($launch.HasExited -and $launch.ExitCode -ne 0) { break }
            Start-Sleep 1
        }
        $report += 'After restart'
        $report += 'Expected proxy active = ' + (@(Get-Proxies | Where-Object { $_.Path -eq $exe }).Count -eq 1)
        if (!@(Get-Phoenix).Count) { throw 'start' }
    }
    $stage = 'capture'
    if (!@(Get-Phoenix).Count) { Write-Host 'Phoenix в стандартной папке не обнаружен. Проверьте запуск перед сбором.' -ForegroundColor Yellow }
    Write-Host 'Откройте текстовый канал. После загрузки нажмите ПКМ по другому каналу и по ЛС.' -ForegroundColor Cyan
    Write-Host 'Если пункт ChannelTabs есть, проверьте Ctrl + ЛКМ по нему. Вернитесь сюда.'
    Write-Host 'Где виден пункт ChannelTabs? 0 — нигде, 1 — только канал, 2 — только ЛС, 3 — в обоих.'
    $answers = @{'0'='neither'; '1'='channel only'; '2'='DM only'; '3'='both'}
    $answer = Read-Host 'Цифра и Enter. Просто Enter — без оценки'
    $result = if ($answer -and $answers.ContainsKey($answer)) { $answers[$answer] } else { 'not reported' }
    $report += "Menu visible (user) = $result"
    Write-Host 'Где Ctrl + ЛКМ по пункту ChannelTabs действительно открыл чат?'
    $answer = Read-Host '0 — нигде, 1 — только канал, 2 — только ЛС, 3 — в обоих. Enter — без оценки'
    $result = if ($answer -and $answers.ContainsKey($answer)) { $answers[$answer] } else { 'not reported' }
    $report += "Ctrl click switched chat (user) = $result"
    $report += 'Current session'
    if ($choice -in '2','4') {
        $report += 'Staged proxy still active = ' + (@(Get-Proxies | Where-Object { $_.Path -eq $exe }).Count -eq 1)
    }
    $report += @(Get-Snapshot)
    $report += 'Live acceptance remains manual'
    if ($choice -in '2','4' -and !@(Get-Proxies | Where-Object { $_.Path -eq $exe }).Count) {
        Write-Host 'Проверенная копия прокси не обнаружена. Тест RC18 не подтверждён.' -ForegroundColor Yellow
    }
} catch {
    $report += "Stopped at $stage"
    Write-Host "Остановка на этапе $stage. Сохраню доступные данные." -ForegroundColor Yellow
    if ($stage -eq 'compatibility ZIP') {
        $verification['Compatibility ZIP error type'] = $_.Exception.GetBaseException().GetType().Name
        Write-Host 'Клиент не закрыт. Подробность проверки ZIP будет в отчёте.'
    }
    if ($stage -eq 'download / SHA256') { Write-Host 'Клиент не закрыт. Проверьте SHA-256 и имя скачанного ZIP.' }
    if ($stage -eq 'close Phoenix and proxies') { Write-Host 'Проверьте трей и другие процессы PhoeCord.' }
    if ($stage -eq 'start RC18') { Write-Host 'Проверьте окно PhoeCord и путь установки Phoenix.' }
} finally {
    foreach ($key in $verification.Keys) {
        $report += "$key = $($verification[$key])"
    }
    $report | Set-Content -LiteralPath $out -Encoding UTF8
    Write-Host "Отчёт сохранён: $out"
    Start-Process -FilePath "$env:SystemRoot\System32\notepad.exe" -ArgumentList ('"' + $out + '"')
}
