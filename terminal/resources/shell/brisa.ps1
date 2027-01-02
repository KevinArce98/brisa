# The arguments as one command line that PowerShell splits back into the same words.
function global:__brisaQuoted([string[]]$words) {
    $quoted = @($words | ForEach-Object {
        if ($_ -match '^[\p{L}\p{N}_./\\:=+-]+$') {
            $_
        } else {
            "'" + [Management.Automation.Language.CodeGeneration]::EscapeSingleQuotedStringContent($_) + "'"
        }
    })
    if ($quoted[0].StartsWith("'")) { $quoted[0] = '& ' + $quoted[0] }
    $quoted -join ' '
}

function global:brisa {
    $usage = $global:__brisaMessages.usage
    $controlCharacters = $global:__brisaMessages.controlCharacters
    $outside = $global:__brisaMessages.outside
    $words = @($args | ForEach-Object { [string]$_ })
    $first = if ($words.Count -gt 0) { $words[0] } else { '' }
    $action = 'new-tab'
    $directory = $PWD.ProviderPath
    $command = ''
    if ($first -cin '-h', '--help', 'help') {
        Write-Output $usage
        return
    } elseif ($first -cin 'new-tab', 'new-window') {
        $action = $first
        if ($words.Count -gt 1 -and $words[1]) { $directory = $words[1] }
    } elseif ($first -ceq 'split') {
        $direction = if ($words.Count -gt 1) { $words[1] } else { '' }
        if ($direction -ceq 'right') {
            $action = 'split-right'
        } elseif ($direction -ceq 'down') {
            $action = 'split-down'
        } else {
            [Console]::Error.WriteLine($usage)
            return
        }
        if ($words.Count -gt 2 -and $words[2]) { $directory = $words[2] }
    } elseif ($first -ceq 'run') {
        if ($words.Count -lt 2) {
            [Console]::Error.WriteLine($usage)
            return
        }
        $action = 'run'
        $command = if ($words.Count -eq 2) { $words[1] } else { __brisaQuoted $words[1..($words.Count - 1)] }
    } elseif ($first -ceq 'ssh') {
        if ($words.Count -lt 2 -or -not $words[1]) {
            [Console]::Error.WriteLine($usage)
            return
        }
        $action = 'run'
        $command = __brisaQuoted $words
    } elseif ($first) {
        $directory = $first
    }
    try {
        $directory = [IO.Path]::GetFullPath([IO.Path]::Combine($PWD.ProviderPath, $directory))
    } catch {
        [Console]::Error.WriteLine($usage)
        return
    }
    if ($directory -match '[\x00-\x1f\x7f]' -or $command -match '[\x00-\x1f\x7f]') {
        [Console]::Error.WriteLine($controlCharacters)
        return
    }
    $folder = $env:BRISA_REQUESTS_DIR
    $application = $env:BRISA_APP
    if (-not $folder -or -not $application -or -not (Test-Path -LiteralPath $application -PathType Leaf)) {
        [Console]::Error.WriteLine($outside)
        return
    }
    [void][IO.Directory]::CreateDirectory($folder)
    $name = [guid]::NewGuid().ToString().ToUpperInvariant()
    $encoding = New-Object System.Text.UTF8Encoding $false
    [IO.File]::WriteAllText([IO.Path]::Combine($folder, $name), "$action`n$directory`n$command", $encoding)
    & $application "brisa://request/$name"
}

$global:__brisaMessages = switch -Wildcard ("$env:BRISA_LANGUAGE") {
    'es*' {
        @{
            usage = "brisa [carpeta]               nueva pestaña`nbrisa new-tab [carpeta]`nbrisa new-window [carpeta]`nbrisa split right|down [carpeta]`nbrisa run <comando...>        ejecuta en una pestaña nueva`nbrisa ssh <host>"
            controlCharacters = 'brisa: caracteres de control no admitidos'
            outside = 'brisa: este comando solo funciona dentro de Brisa'
            detached = 'HEAD suelto'
            noMatches = 'z: sin coincidencias para:'
            imgcatUsage = 'uso: imgcat archivo.png [más archivos]'
            imgcatUnreadable = 'imgcat: no se puede leer'
        }
    }
    'pt*' {
        @{
            usage = "brisa [pasta]                 nova aba`nbrisa new-tab [pasta]`nbrisa new-window [pasta]`nbrisa split right|down [pasta]`nbrisa run <comando...>        executa em uma nova aba`nbrisa ssh <host>"
            controlCharacters = 'brisa: caracteres de controle não são suportados'
            outside = 'brisa: este comando só funciona dentro do Brisa'
            detached = 'HEAD desanexado'
            noMatches = 'z: nenhum resultado para:'
            imgcatUsage = 'uso: imgcat arquivo.png [mais arquivos]'
            imgcatUnreadable = 'imgcat: não foi possível ler'
        }
    }
    'fr*' {
        @{
            usage = "brisa [dossier]               nouvel onglet`nbrisa new-tab [dossier]`nbrisa new-window [dossier]`nbrisa split right|down [dossier]`nbrisa run <commande...>       exécute dans un nouvel onglet`nbrisa ssh <host>"
            controlCharacters = 'brisa: caractères de contrôle non pris en charge'
            outside = 'brisa: cette commande ne fonctionne que dans Brisa'
            detached = 'HEAD détachée'
            noMatches = 'z: aucun résultat pour :'
            imgcatUsage = 'utilisation : imgcat fichier.png [autres fichiers]'
            imgcatUnreadable = 'imgcat: impossible de lire'
        }
    }
    'de*' {
        @{
            usage = "brisa [Ordner]                neuer Tab`nbrisa new-tab [Ordner]`nbrisa new-window [Ordner]`nbrisa split right|down [Ordner]`nbrisa run <Befehl...>         führt in neuem Tab aus`nbrisa ssh <host>"
            controlCharacters = 'brisa: Steuerzeichen werden nicht unterstützt'
            outside = 'brisa: Dieser Befehl funktioniert nur in Brisa'
            detached = 'losgelöster HEAD'
            noMatches = 'z: keine Treffer für:'
            imgcatUsage = 'Verwendung: imgcat datei.png [weitere Dateien]'
            imgcatUnreadable = 'imgcat: nicht lesbar:'
        }
    }
    'it*' {
        @{
            usage = "brisa [cartella]              nuovo pannello`nbrisa new-tab [cartella]`nbrisa new-window [cartella]`nbrisa split right|down [cartella]`nbrisa run <comando...>        esegue in un nuovo pannello`nbrisa ssh <host>"
            controlCharacters = 'brisa: caratteri di controllo non supportati'
            outside = 'brisa: questo comando funziona solo dentro Brisa'
            detached = 'HEAD scollegato'
            noMatches = 'z: nessuna corrispondenza per:'
            imgcatUsage = 'uso: imgcat file.png [altri file]'
            imgcatUnreadable = 'imgcat: impossibile leggere'
        }
    }
    'ja*' {
        @{
            usage = "brisa [フォルダ]              新規タブ`nbrisa new-tab [フォルダ]`nbrisa new-window [フォルダ]`nbrisa split right|down [フォルダ]`nbrisa run <コマンド...>       新規タブで実行`nbrisa ssh <host>"
            controlCharacters = 'brisa: 制御文字はサポートされていません'
            outside = 'brisa: このコマンドはBrisa内でのみ使用できます'
            detached = '切り離されたHEAD'
            noMatches = 'z: 一致する項目がありません:'
            imgcatUsage = '使い方: imgcat ファイル.png [ほかのファイル]'
            imgcatUnreadable = 'imgcat: 読み取れません:'
        }
    }
    'zh-Hans*' {
        @{
            usage = "brisa [文件夹]                新建标签页`nbrisa new-tab [文件夹]`nbrisa new-window [文件夹]`nbrisa split right|down [文件夹]`nbrisa run <命令...>           在新标签页中运行`nbrisa ssh <host>"
            controlCharacters = 'brisa: 不支持控制字符'
            outside = 'brisa: 此命令仅在 Brisa 内可用'
            detached = '分离头指针'
            noMatches = 'z: 没有匹配项：'
            imgcatUsage = '用法：imgcat 文件.png [更多文件]'
            imgcatUnreadable = 'imgcat: 无法读取'
        }
    }
    'ko*' {
        @{
            usage = "brisa [폴더]                  새로운 탭`nbrisa new-tab [폴더]`nbrisa new-window [폴더]`nbrisa split right|down [폴더]`nbrisa run <명령...>           새로운 탭에서 실행`nbrisa ssh <host>"
            controlCharacters = 'brisa: 제어 문자는 지원되지 않습니다'
            outside = 'brisa: 이 명령은 Brisa 안에서만 작동합니다'
            detached = '분리된 HEAD'
            noMatches = 'z: 일치 항목 없음:'
            imgcatUsage = '사용법: imgcat 파일.png [추가 파일]'
            imgcatUnreadable = 'imgcat: 읽을 수 없음'
        }
    }
    default {
        @{
            usage = "brisa [folder]                new tab`nbrisa new-tab [folder]`nbrisa new-window [folder]`nbrisa split right|down [folder]`nbrisa run <command...>        runs in a new tab`nbrisa ssh <host>"
            controlCharacters = 'brisa: control characters are not supported'
            outside = 'brisa: this command only works inside Brisa'
            detached = 'detached HEAD'
            noMatches = 'z: no matches for:'
            imgcatUsage = 'usage: imgcat file.png [more files]'
            imgcatUnreadable = 'imgcat: cannot read'
        }
    }
}

# Semantic prompt markers, so Brisa can tell prompts, commands and their output
# apart (blocks, prompt navigation, rerun, exit status, notifications) and know
# the current folder (tab titles, new tabs and splits in the same place).
$global:__brisaStarted = $null

function global:__brisaOsc([string]$body) {
    [char]27 + ']' + $body + [char]7
}

function global:__brisaClean([string]$text, [int]$limit) {
    $clean = $text -replace '[\x00-\x1f\x7f]', ' '
    if ($clean.Length -gt $limit) { $clean = $clean.Substring(0, $limit) }
    $clean
}

function global:__brisaPercentEncodeUtf8([string]$text) {
    $builder = New-Object System.Text.StringBuilder
    foreach ($byte in [System.Text.Encoding]::UTF8.GetBytes($text)) {
        if ($byte -lt 0x20 -or $byte -ge 0x7f -or $byte -eq 0x25 -or $byte -eq 0x3b) {
            [void]$builder.AppendFormat('%{0:X2}', $byte)
        } else {
            [void]$builder.Append([char]$byte)
        }
    }
    $builder.ToString()
}

function global:__brisaDirectory {
    if ($PWD.Provider.Name -ne 'FileSystem') { return '' }
    $path = $PWD.ProviderPath -replace '\\', '/'
    if ($path -match '[\x00-\x1f\x7f]') { return '' }
    $path = $path -replace '%', '%25' -replace ' ', '%20' -replace ';', '%3B'
    if (-not $path.StartsWith('/')) { $path = '/' + $path }
    __brisaOsc "7;file://$env:COMPUTERNAME$path"
}

$global:__brisaDirsFile = if ($env:BRISA_DIRS_FILE) {
    $env:BRISA_DIRS_FILE
} elseif ($env:BRISA_REQUESTS_DIR) {
    Join-Path (Split-Path -Parent $env:BRISA_REQUESTS_DIR) 'dirs'
} else {
    Join-Path $env:APPDATA 'Brisa\dirs'
}
$global:__brisaLastDirectory = $null

function global:__brisaRecordDirectory {
    if ($PWD.Provider.Name -ne 'FileSystem') { return }
    $here = $PWD.ProviderPath
    if ($here -eq $global:__brisaLastDirectory) { return }
    $global:__brisaLastDirectory = $here
    if ($here -eq $HOME -or $here -match '[\x00-\x1f|]' -or $here -eq [IO.Path]::GetPathRoot($here)) { return }
    try {
        $now = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
        $lines = New-Object System.Collections.Generic.List[string]
        $visits = 1
        if (Test-Path -LiteralPath $global:__brisaDirsFile) {
            foreach ($entry in [IO.File]::ReadAllLines($global:__brisaDirsFile)) {
                $fields = $entry -split '\|', 3
                if ($fields.Count -ne 3 -or $fields[0] -notmatch '^\d+$' -or $fields[1] -notmatch '^\d+$') { continue }
                if ($fields[2] -eq $here) {
                    $visits = [int64]$fields[0] + 1
                } else {
                    $lines.Add($entry)
                }
            }
        }
        # The newest visit goes last, because the limit drops entries from the start.
        $lines.Add("$visits|$now|$here")
        $kept = if ($lines.Count -gt 400) { $lines.GetRange($lines.Count - 400, 400) } else { $lines }
        [void][IO.Directory]::CreateDirectory((Split-Path -Parent $global:__brisaDirsFile))
        $temporary = "$global:__brisaDirsFile.$PID.tmp"
        [IO.File]::WriteAllLines($temporary, [string[]]$kept, (New-Object System.Text.UTF8Encoding $false))
        Move-Item -LiteralPath $temporary -Destination $global:__brisaDirsFile -Force
    } catch {}
}

function global:__brisaJump {
    if ($args.Count -eq 0) { Set-Location ~; return }
    if ($args.Count -eq 1 -and (Test-Path -LiteralPath $args[0] -PathType Container)) { Set-Location -LiteralPath $args[0]; return }
    $words = @($args | ForEach-Object { [string]$_ })
    $now = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    $best = $null
    $bestScore = 0.0
    $entries = if (Test-Path -LiteralPath $global:__brisaDirsFile) { [IO.File]::ReadAllLines($global:__brisaDirsFile) } else { @() }
    foreach ($entry in $entries) {
        $fields = $entry -split '\|', 3
        if ($fields.Count -ne 3 -or $fields[0] -notmatch '^\d+$' -or $fields[1] -notmatch '^\d+$') { continue }
        $directory = $fields[2]
        if ($directory -eq $PWD.ProviderPath -or -not (Test-Path -LiteralPath $directory -PathType Container)) { continue }
        $matched = $true
        foreach ($word in $words) {
            if ($directory.IndexOf($word, [StringComparison]::OrdinalIgnoreCase) -lt 0) { $matched = $false; break }
        }
        if (-not $matched) { continue }
        $age = $now - [int64]$fields[1]
        $weight = if ($age -lt 3600) { 4.0 } elseif ($age -lt 86400) { 2.0 } elseif ($age -lt 604800) { 1.0 } else { 0.5 }
        $score = [double]$fields[0] * $weight
        if ((Split-Path -Leaf $directory).IndexOf($words[-1], [StringComparison]::OrdinalIgnoreCase) -ge 0) { $score *= 2 }
        if ($score -gt $bestScore) { $bestScore = $score; $best = $directory }
    }
    if ($best) {
        Set-Location -LiteralPath $best
    } else {
        [Console]::Error.WriteLine("$($global:__brisaMessages.noMatches) $($words -join ' ')")
    }
}

if (-not (Get-Command z -ErrorAction SilentlyContinue)) {
    function global:z { __brisaJump @args }
}

if (-not (Get-Command imgcat -ErrorAction SilentlyContinue)) {
    function global:imgcat {
        if ($args.Count -eq 0) {
            [Console]::Error.WriteLine($global:__brisaMessages.imgcatUsage)
            return
        }
        foreach ($file in $args) {
            $path = $null
            try { $path = (Resolve-Path -LiteralPath ([string]$file) -ErrorAction Stop).ProviderPath } catch {}
            if (-not $path -or -not (Test-Path -LiteralPath $path -PathType Leaf)) {
                [Console]::Error.WriteLine("$($global:__brisaMessages.imgcatUnreadable) $file")
                continue
            }
            $bytes = [IO.File]::ReadAllBytes($path)
            $rows = [Math]::Max(1, [Console]::WindowHeight - 3)
            try {
                Add-Type -AssemblyName System.Drawing
                $image = [System.Drawing.Image]::FromFile($path)
                $rows = [Math]::Min($rows, [Math]::Max(1, [int][Math]::Ceiling($image.Height / 17)))
                $image.Dispose()
            } catch {}
            $arguments = "inline=1;preserveAspectRatio=1;height=$rows;doNotMoveCursor=1;size=$($bytes.Length)"
            $moveBothCursorsPastImage = "`n" * $rows
            [Console]::Write((__brisaOsc ("1337;File=$($arguments):" + [Convert]::ToBase64String($bytes))) + $moveBothCursorsPastImage)
        }
    }
}

$global:__brisaOriginalPrompt = $function:prompt
$global:__brisaGit = $null
if ($env:BRISA_PROMPT -ne '0' -and "$global:__brisaOriginalPrompt" -match 'PS \$\(\$executionContext\.SessionState\.Path\.CurrentLocation\)') {
    $global:__brisaGit = [bool](Get-Command git -CommandType Application -ErrorAction SilentlyContinue)
    $global:__brisaOriginalPrompt = $null
}
$global:__brisaSeconds = 0

function global:__brisaGitSummary {
    if (-not $global:__brisaGit -or $PWD.Provider.Name -ne 'FileSystem') { return '' }
    $saved = $env:GIT_OPTIONAL_LOCKS
    $env:GIT_OPTIONAL_LOCKS = '0'
    try {
        $guard = @('-c', 'core.fsmonitor=false')
        $filters = @(& git config --show-scope --name-only --get-regexp '^filter\..*\.(clean|process)$' 2>$null)
        if ($LASTEXITCODE -gt 1) { return '' }
        foreach ($line in $filters) {
            $scope, $key = $line -split "`t", 2
            if ($scope -ne 'local' -and $scope -ne 'worktree') { continue }
            if ($key -notmatch '^filter\..*\.(clean|process)$' -or $key.Contains('=')) { return '' }
            $driver = $key.Substring(0, $key.LastIndexOf('.'))
            $guard += @('-c', "$key=", '-c', "$driver.required=false")
        }
        $lines = @(& git @guard status --porcelain=v1 --branch 2>$null)
    } catch { $lines = @() } finally { $env:GIT_OPTIONAL_LOCKS = $saved }
    if ($lines.Count -eq 0 -or -not $lines[0].StartsWith('## ')) { return '' }
    $escape = [char]27
    $header = $lines[0].Substring(3)
    $branch = $header -replace '^No commits yet on ', ''
    $branch = ($branch -split '\.\.\.', 2)[0]
    $branch = ($branch -split ' \[', 2)[0]
    if ($branch -eq 'HEAD (no branch)') { $branch = $global:__brisaMessages.detached }
    $staged = $false
    $modified = $false
    $untracked = $false
    foreach ($entry in ($lines | Select-Object -Skip 1)) {
        if ($entry.StartsWith('??')) { $untracked = $true; continue }
        if ($entry.Length -ge 2) {
            if ($entry[0] -ne ' ') { $staged = $true }
            if ($entry[1] -ne ' ') { $modified = $true }
        }
    }
    $marks = ''
    if ($header -match 'ahead (\d+)') { $marks += " $escape[37m↑$($Matches[1])$escape[0m" }
    if ($header -match 'behind (\d+)') { $marks += " $escape[37m↓$($Matches[1])$escape[0m" }
    if ($staged) { $marks += " $escape[34m+$escape[0m" }
    if ($modified) { $marks += " $escape[33m●$escape[0m" }
    if ($untracked) { $marks += " $escape[90m?$escape[0m" }
    "$escape[32m$branch$escape[0m$marks"
}

function global:__brisaPrompt([bool]$succeeded) {
    $escape = [char]27
    $location = if ($PWD.Provider.Name -eq 'FileSystem') { $PWD.ProviderPath } else { "$PWD" }
    $location = $location -replace '[\x00-\x1f\x7f]', ''
    if ($location -eq $HOME -or $location.StartsWith("$HOME\")) { $location = '~' + $location.Substring($HOME.Length) }
    $parent = ''
    $folder = $location
    $cut = $location.TrimEnd('\').LastIndexOf('\')
    if ($cut -ge 0 -and $cut -lt $location.TrimEnd('\').Length - 1) {
        $parent = $location.Substring(0, $cut + 1)
        $folder = $location.Substring($cut + 1)
    }
    $divider = " $escape[90m│$escape[0m "
    $line = "$escape[90m╭$escape[0m $escape[90m$parent$escape[0m$escape[1;36m$folder$escape[0m"
    $git = __brisaGitSummary
    if ($git) { $line += $divider + $git }
    $seconds = $global:__brisaSeconds
    if ($seconds -ge 3600) {
        $line += "$divider$escape[90m$([int][Math]::Floor($seconds / 3600))h$([int][Math]::Floor($seconds % 3600 / 60))m$escape[0m"
    } elseif ($seconds -ge 60) {
        $line += "$divider$escape[90m$([int][Math]::Floor($seconds / 60))m$($seconds % 60)s$escape[0m"
    } elseif ($seconds -ge 2) {
        $line += "$divider$escape[90m$($seconds)s$escape[0m"
    }
    $arrow = if ($succeeded) { '32' } else { '31' }
    "$line`n$escape[90m╰$escape[0m $escape[1;$($arrow)m❯$escape[0m "
}

function global:prompt {
    $succeeded = $?
    $code = $global:LASTEXITCODE
    $marks = ''
    $global:__brisaSeconds = 0
    if ($null -ne $global:__brisaStarted) {
        $status = if ($succeeded) { 0 } elseif ($code -is [int] -and $code -ne 0) { $code } else { 1 }
        $seconds = [int]((Get-Date) - $global:__brisaStarted).TotalSeconds
        $global:__brisaSeconds = $seconds
        $marks = (__brisaOsc "133;D;$status") + (__brisaOsc "7770;end;$env:BRISA_TOKEN;$status;$seconds")
        $global:__brisaStarted = $null
    }
    __brisaRecordDirectory
    $text = if ($null -ne $global:__brisaGit) {
        __brisaPrompt $succeeded
    } elseif ($global:__brisaOriginalPrompt) {
        & $global:__brisaOriginalPrompt
    } else {
        "PS $($executionContext.SessionState.Path.CurrentLocation)$('>' * ($nestedPromptLevel + 1)) "
    }
    $global:LASTEXITCODE = $code
    $editor = ''
    if ($global:__brisaEditor -and $env:BRISA_TOKEN) {
        $suggest = if ($global:__brisaSuggest) { 'suggest' } else { '' }
        $history = try { __brisaPercentEncodeUtf8 (Get-PSReadLineOption).HistorySavePath } catch { '' }
        $editor = __brisaOsc "7770;editor;$env:BRISA_TOKEN;powershell;$suggest;$history"
    }
    $marks + (__brisaDirectory) + $editor + (__brisaOsc '133;A') + ($text -join '') + (__brisaOsc '133;B') + (__brisaOsc ('7770;prompt' + $(if ($env:BRISA_TOKEN) { ";$env:BRISA_TOKEN" } else { '' })))
}

$global:__brisaEditor = $false
$global:__brisaSuggest = $false
$global:__brisaReadLine = $null

function global:__brisaQueuedKeys {
    try { , $global:__brisaReadLine.GetField('_queuedKeys', [Reflection.BindingFlags]'NonPublic,Instance').GetValue((__brisaSingleton)) } catch { $null }
}

function global:__brisaReadChar([int]$milliseconds) {
    $queued = __brisaQueuedKeys
    if ($null -ne $queued -and $queued.Count -gt 0) {
        $key = $queued.Dequeue()
        try { return $key.AsConsoleKeyInfo() } catch { return $key }
    }
    $deadline = [DateTime]::UtcNow.AddMilliseconds($milliseconds)
    while (-not [Console]::KeyAvailable) {
        if ([DateTime]::UtcNow -gt $deadline) { return $null }
        Start-Sleep -Milliseconds 2
    }
    [Console]::ReadKey($true)
}

function global:__brisaReadField([int]$milliseconds = 300) {
    $text = ''
    while ($true) {
        $key = __brisaReadChar $milliseconds
        if ($null -eq $key) { return $null }
        if ($key.KeyChar -eq ';') { return $text }
        if ($text.Length -ge 8 -or "$($key.KeyChar)" -cnotmatch '^[-0-9a-z]$') { return $null }
        $text += $key.KeyChar
    }
}

function global:__brisaAwaitAnswer {
    $deadline = [DateTime]::UtcNow.AddMinutes(10)
    while ([DateTime]::UtcNow -lt $deadline) {
        $key = __brisaReadChar 1000
        if ($null -eq $key -or $key.Key -ne 'F12') { continue }
        $kind = __brisaReadChar 300
        if ($null -eq $kind -or $kind.KeyChar -ne 'a') { return $null }
        return (__brisaReadField)
    }
    $null
}

function global:__brisaSingleton {
    $global:__brisaReadLine.GetField('_singleton', [Reflection.BindingFlags]'NonPublic,Static').GetValue($null)
}

function global:__brisaSelectionCount([int]$value = -1) {
    try {
        $field = $global:__brisaReadLine.GetField('_visualSelectionCommandCount', [Reflection.BindingFlags]'NonPublic,Instance')
        $singleton = __brisaSingleton
        if ($value -ge 0) { $field.SetValue($singleton, $value) }
        [int]$field.GetValue($singleton)
    } catch { 0 }
}

function global:__brisaMark {
    try { [int]$global:__brisaReadLine.GetField('_mark', [Reflection.BindingFlags]'NonPublic,Instance').GetValue((__brisaSingleton)) } catch { 0 }
}

function global:__brisaSelect([int]$mark, [int]$cursor) {
    $before = __brisaSelectionCount
    [void](__brisaSelectionCount 0)
    [Microsoft.PowerShell.PSConsoleReadLine]::SetCursorPosition($mark)
    if ($cursor -eq $mark) { return }
    if ($cursor -gt $mark) {
        [Microsoft.PowerShell.PSConsoleReadLine]::SelectForwardChar()
    } else {
        [Microsoft.PowerShell.PSConsoleReadLine]::SelectBackwardChar()
    }
    $changedCountKeepsSelection = $before + 2
    [void](__brisaSelectionCount $changedCountKeepsSelection)
    if ($cursor -gt $mark) {
        [Microsoft.PowerShell.PSConsoleReadLine]::SetCursorPosition($cursor - 1)
        [Microsoft.PowerShell.PSConsoleReadLine]::SelectForwardChar()
    } else {
        [Microsoft.PowerShell.PSConsoleReadLine]::SetCursorPosition($cursor + 1)
        [Microsoft.PowerShell.PSConsoleReadLine]::SelectBackwardChar()
    }
}

function global:__brisaRender {
    try { [void]$global:__brisaReadLine.GetMethod('ForceRender', [Reflection.BindingFlags]'NonPublic,Instance', $null, [Type[]]@(), $null).Invoke((__brisaSingleton), $null) } catch {}
}

function global:__brisaPlace([int]$cursor) {
    $selected = (__brisaSelectionCount) -gt 0
    [void](__brisaSelectionCount 0)
    [Microsoft.PowerShell.PSConsoleReadLine]::SetCursorPosition($cursor)
    if ($selected) { __brisaRender }
}

function global:__brisaPublish([string]$token, $labels) {
    $items = foreach ($label in $labels) { __brisaPercentEncodeUtf8 $label }
    [Console]::Write((__brisaOsc ("7770;menu;$token;" + (@($items) -join ';'))))
}

function global:__brisaComplete([string]$token) {
    $drilled = $false
    while ($true) {
        $buffer = $null
        $cursor = 0
        [Microsoft.PowerShell.PSConsoleReadLine]::GetBufferState([ref]$buffer, [ref]$cursor)
        $completion = $null
        try { $completion = TabExpansion2 -inputScript $buffer -cursorColumn $cursor } catch {}
        $found = if ($completion) { @($completion.CompletionMatches | Select-Object -First 400) } else { @() }
        if ($found.Count -lt 2) {
            if ($found.Count -eq 1) { [Microsoft.PowerShell.PSConsoleReadLine]::TabCompleteNext() }
            return
        }
        $labels = foreach ($match in $found) {
            switch ("$($match.ResultType)") {
                'ProviderContainer' { 'd' + $match.ListItemText + [IO.Path]::DirectorySeparatorChar }
                'ProviderItem' { 'f' + $match.ListItemText }
                'ParameterName' { 'o' + $match.CompletionText + ' -- ' + "$($match.ToolTip)".Trim() }
                default { 'c' + $match.ListItemText }
            }
        }
        __brisaPublish $token $labels
        $answer = __brisaAwaitAnswer
        if ($answer -notmatch '^(d?)(\d+)$') { return }
        $drill = $Matches[1] -eq 'd'
        $index = [int]$Matches[2]
        if ($index -ge $found.Count) { return }
        $choice = $found[$index]
        $text = $choice.CompletionText
        $directory = "$($choice.ResultType)" -eq 'ProviderContainer'
        if ($drill -and $directory) {
            $separator = [IO.Path]::DirectorySeparatorChar
            if ($text -match "^(.*?)(['`"])$" -and -not $Matches[1].EndsWith($separator)) {
                $text = $Matches[1] + $separator + $Matches[2]
            } elseif (-not $text.EndsWith($separator)) {
                $text += $separator
            }
        }
        [Microsoft.PowerShell.PSConsoleReadLine]::Replace($completion.ReplacementIndex, $completion.ReplacementLength, $text)
        if ($text -match "['`"]$" -and $drill -and $directory) {
            [Microsoft.PowerShell.PSConsoleReadLine]::SetCursorPosition($completion.ReplacementIndex + $text.Length - 1)
        }
        if (-not ($drill -and $directory)) { return }
        $drilled = $true
    }
}

function global:__brisaHistorySearch([string]$token) {
    $buffer = $null
    $cursor = 0
    [Microsoft.PowerShell.PSConsoleReadLine]::GetBufferState([ref]$buffer, [ref]$cursor)
    $words = @("$buffer" -split '\s+' | Where-Object { $_ })
    $seen = New-Object 'System.Collections.Generic.HashSet[string]'
    $entries = New-Object System.Collections.Generic.List[string]
    $history = [Microsoft.PowerShell.PSConsoleReadLine]::GetHistoryItems()
    for ($index = $history.Count - 1; $index -ge 0 -and $entries.Count -lt 400; $index--) {
        $line = $history[$index].CommandLine
        if (-not "$line".Trim() -or -not $seen.Add($line)) { continue }
        $matched = $true
        foreach ($word in $words) {
            if ($line.IndexOf($word, [StringComparison]::OrdinalIgnoreCase) -lt 0) { $matched = $false; break }
        }
        if ($matched) { $entries.Add($line) }
    }
    __brisaPublish $token ($entries | ForEach-Object { 'c' + ($_ -replace '\r?\n', ' ↵ ') })
    $answer = __brisaAwaitAnswer
    if ($answer -match '^d?(\d+)$' -and [int]$Matches[1] -lt $entries.Count) {
        [Microsoft.PowerShell.PSConsoleReadLine]::Replace(0, $buffer.Length, $entries[[int]$Matches[1]])
    }
}

function global:__brisaReportRegion {
    [Console]::Write((__brisaOsc ('7770;region;' + $(if ((__brisaSelectionCount) -gt 0) { 1 } else { 0 }))))
}

function global:__brisaCharWidth([int]$code) {
    if ($code -lt 32 -or $code -eq 127) { return 2 }
    if ($code -lt 0x300) { return 1 }
    if (($code -ge 0x300 -and $code -le 0x36f) -or ($code -ge 0x1ab0 -and $code -le 0x1aff) -or ($code -ge 0x1dc0 -and $code -le 0x1dff) -or
        ($code -ge 0x20d0 -and $code -le 0x20ff) -or ($code -ge 0xfe20 -and $code -le 0xfe2f) -or $code -eq 0x200b -or $code -eq 0x200d) { return 0 }
    if (($code -ge 0x1100 -and $code -le 0x115f) -or ($code -ge 0x2e80 -and $code -le 0xa4cf -and $code -ne 0x303f) -or
        ($code -ge 0xac00 -and $code -le 0xd7a3) -or ($code -ge 0xf900 -and $code -le 0xfaff) -or ($code -ge 0xfe30 -and $code -le 0xfe4f) -or
        ($code -ge 0xff00 -and $code -le 0xff60) -or ($code -ge 0xffe0 -and $code -le 0xffe6) -or ($code -ge 0x1f300 -and $code -le 0x1f64f) -or
        ($code -ge 0x1f900 -and $code -le 0x1f9ff) -or ($code -ge 0x20000 -and $code -le 0x3fffd)) { return 2 }
    1
}

function global:__brisaLayoutInput([string]$buffer, [int]$column, [int]$width) {
    $length = $buffer.Length
    $starts = New-Object int[] $length
    $ends = New-Object int[] $length
    $row = 0
    if ($column -ge $width) { $column = 0 }
    for ($index = 0; $index -lt $length; $index++) {
        $character = $buffer[$index]
        if ($index -gt 0 -and [char]::IsLowSurrogate($character) -and [char]::IsHighSurrogate($buffer[$index - 1])) {
            $starts[$index] = $starts[$index - 1]
            $ends[$index] = $ends[$index - 1]
            continue
        }
        if ($character -eq "`t") {
            $characterWidth = 8 - $column % 8
        } elseif ([char]::IsHighSurrogate($character) -and $index + 1 -lt $length -and [char]::IsLowSurrogate($buffer[$index + 1])) {
            $characterWidth = __brisaCharWidth ([char]::ConvertToUtf32($character, $buffer[$index + 1]))
        } else {
            $characterWidth = __brisaCharWidth ([int]$character)
        }
        if ($characterWidth -eq 0 -and $index -gt 0) {
            $starts[$index] = $starts[$index - 1]
            $ends[$index] = $ends[$index - 1]
            continue
        }
        if ($column + $characterWidth -gt $width) {
            if ($character -eq "`t") {
                $characterWidth = $width - $column
            } else {
                $row++
                $column = 0
            }
        }
        $start = $row * $width + $column
        $starts[$index] = $start
        $ends[$index] = $start + [Math]::Max(1, $characterWidth)
        $column += $characterWidth
        if ($column -ge $width) {
            $row++
            $column = 0
        }
    }
    @{ Starts = $starts; Ends = $ends }
}

function global:__brisaMouseEdit {
    $mode = __brisaReadField
    $fields = @()
    while ($fields.Count -lt 5) {
        $field = __brisaReadField
        if ($field -notmatch '^-?\d+$') { return }
        $fields += [int]$field
    }
    $buffer = $null
    $cursor = 0
    [Microsoft.PowerShell.PSConsoleReadLine]::GetBufferState([ref]$buffer, [ref]$cursor)
    if ($buffer.Contains("`n") -or $buffer.Length -gt 20000) {
        __brisaReportRegion
        return
    }
    $width = [Math]::Max(1, [Console]::BufferWidth)
    $inputStart = if ($fields[0] -lt $width) { $fields[0] } else { 0 }
    $anchor = $fields[1] * $width + $fields[2]
    $target = $fields[3] * $width + $fields[4]
    if ($fields[1] -eq 0 -and $anchor -lt $inputStart) { $anchor = $inputStart }
    if ($fields[3] -eq 0 -and $target -lt $inputStart) { $target = $inputStart }
    $length = $buffer.Length
    if ($buffer -notmatch '[^\x20-\x7e\u00a0-\u02ff]') {
        $before = { param($position) [Math]::Min($length, [Math]::Max(0, $position - $inputStart)) }
        $after = { param($position) [Math]::Min($length, [Math]::Max(0, $position - $inputStart + 1)) }
    } else {
        $cells = __brisaLayoutInput $buffer $inputStart $width
        $before = {
            param($position)
            for ($index = 0; $index -lt $length; $index++) {
                if ($cells.Ends[$index] -gt $position) { return $index }
            }
            $length
        }
        $after = {
            param($position)
            for ($index = $length - 1; $index -ge 0; $index--) {
                if ($cells.Starts[$index] -le $position) { return $index + 1 }
            }
            0
        }
    }
    switch ($mode) {
        'p' { if ($fields[3] -ge 0) { __brisaPlace (& $before $target) } }
        'r' {
            if ($fields[1] -lt 0 -or $fields[3] -lt 0) {
                __brisaPlace $cursor
            } else {
                $first = & $before ([Math]::Min($anchor, $target))
                $last = & $after ([Math]::Max($anchor, $target) - 1)
                if ($first -lt $last) {
                    if ($target -lt $anchor) { __brisaSelect $last $first } else { __brisaSelect $first $last }
                } else {
                    __brisaPlace $first
                }
            }
        }
        'l' { if ($fields[3] -ge 0 -and $length -gt 0) { __brisaSelect 0 $length } }
        'e' {
            if ($fields[3] -ge 0) {
                $start = if ((__brisaSelectionCount) -gt 0) { __brisaMark } else { $cursor }
                $end = & $before $target
                if ($end -ne $start) { __brisaSelect $start $end }
            }
        }
    }
    __brisaReportRegion
}

try {
    if (-not (Get-Module PSReadLine)) { Import-Module PSReadLine -ErrorAction Stop }
    $global:__brisaReadLine = [Microsoft.PowerShell.PSConsoleReadLine]
    $global:__brisaHistoryHandler = (Get-PSReadLineOption).AddToHistoryHandler
    Set-PSReadLineOption -AddToHistoryHandler {
        param([string]$line)
        # PSReadLine also calls this for every line of the saved history file when
        # it loads it; only the line being accepted is still in the edit buffer.
        $buffer = $null
        $cursor = 0
        try { [Microsoft.PowerShell.PSConsoleReadLine]::GetBufferState([ref]$buffer, [ref]$cursor) } catch {}
        if ($line.Trim() -and $buffer -eq $line) {
            $global:__brisaStarted = Get-Date
            $token = if ($env:BRISA_TOKEN) { "$env:BRISA_TOKEN;" } else { '' }
            $marks = ''
            if ($line.Length -le 2000 -and $line -notmatch '[\x00-\x08\x0b-\x1f\x7f]' -and $line -notmatch '[\r\n]') {
                $marks += __brisaOsc ('7770;command;' + $token + (__brisaClean $line 2000))
            }
            $marks += (__brisaOsc ('7770;start;' + (__brisaClean $line 120))) + (__brisaOsc '133;C')
            [Console]::Write($marks)
        }
        if ($global:__brisaHistoryHandler) { return (& $global:__brisaHistoryHandler $line) }
        return $true
    }
    if ($null -ne $global:__brisaGit) { Set-PSReadLineOption -ExtraPromptLineCount 1 }

    Set-PSReadLineKeyHandler -Chord 'Ctrl+Alt+Shift+F12' -BriefDescription 'BrisaRequest' -ScriptBlock {
        $kind = __brisaReadChar 300
        if ($null -eq $kind) { return }
        switch ($kind.KeyChar) {
            'm' { $token = __brisaReadField; if ($token) { __brisaComplete $token } }
            'h' { $token = __brisaReadField; if ($token) { __brisaHistorySearch $token } }
            'e' { __brisaMouseEdit }
            'c' {
                $count = __brisaSelectionCount
                [Microsoft.PowerShell.PSConsoleReadLine]::Copy()
                if ($count -gt 0) { [void](__brisaSelectionCount ($count + 1)) }
            }
            'a' { [void](__brisaReadField) }
        }
    }
    $global:__brisaEditor = $true
    $options = Get-PSReadLineOption
    $global:__brisaSuggest = -not ($options.PSObject.Properties['PredictionSource'] -and "$($options.PredictionSource)" -ne 'None')
} catch {}
