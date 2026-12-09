function global:brisa {
    if ($env:BRISA_LANGUAGE -eq 'es') {
        $usage = "brisa [carpeta]               nueva pestaña`nbrisa new-tab [carpeta]`nbrisa new-window [carpeta]`nbrisa split right|down [carpeta]`nbrisa run <comando...>        ejecuta en una pestaña nueva`nbrisa ssh <host>"
        $controlCharacters = 'brisa: caracteres de control no admitidos'
        $outside = 'brisa: este comando solo funciona dentro de Brisa'
    } else {
        $usage = "brisa [folder]                new tab`nbrisa new-tab [folder]`nbrisa new-window [folder]`nbrisa split right|down [folder]`nbrisa run <command...>        runs in a new tab`nbrisa ssh <host>"
        $controlCharacters = 'brisa: control characters are not supported'
        $outside = 'brisa: this command only works inside Brisa'
    }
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
        $command = $words[1..($words.Count - 1)] -join ' '
    } elseif ($first -ceq 'ssh') {
        $target = if ($words.Count -gt 1) { $words[1] } else { '' }
        if ($target -notmatch '^[A-Za-z0-9_.@:\[\]][A-Za-z0-9_.@:\[\]-]*$') {
            [Console]::Error.WriteLine($usage)
            return
        }
        $action = 'run'
        $command = "ssh $target"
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

function global:__brisaDirectory {
    if ($PWD.Provider.Name -ne 'FileSystem') { return '' }
    $path = $PWD.ProviderPath -replace '\\', '/'
    if ($path -match '[\x00-\x1f\x7f]') { return '' }
    $path = $path -replace '%', '%25' -replace ' ', '%20' -replace ';', '%3B'
    if (-not $path.StartsWith('/')) { $path = '/' + $path }
    __brisaOsc "7;file://$env:COMPUTERNAME$path"
}

$global:__brisaOriginalPrompt = $function:prompt
function global:prompt {
    $succeeded = $?
    $code = $global:LASTEXITCODE
    $marks = ''
    if ($null -ne $global:__brisaStarted) {
        $status = if ($succeeded) { 0 } elseif ($code -is [int] -and $code -ne 0) { $code } else { 1 }
        $seconds = [int]((Get-Date) - $global:__brisaStarted).TotalSeconds
        $marks = (__brisaOsc "133;D;$status") + (__brisaOsc "7770;end;$status;$seconds")
        $global:__brisaStarted = $null
    }
    $text = if ($global:__brisaOriginalPrompt) { & $global:__brisaOriginalPrompt } else { "PS $($executionContext.SessionState.Path.CurrentLocation)$('>' * ($nestedPromptLevel + 1)) " }
    $global:LASTEXITCODE = $code
    $marks + (__brisaDirectory) + (__brisaOsc '133;A') + ($text -join '') + (__brisaOsc '133;B') + (__brisaOsc '7770;prompt')
}

try {
    if (-not (Get-Module PSReadLine)) { Import-Module PSReadLine -ErrorAction Stop }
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
            if ($line -notmatch '[\x00-\x08\x0b-\x1f\x7f]' -and $line -notmatch '[\r\n]') {
                $marks += __brisaOsc ('7770;command;' + $token + (__brisaClean $line 2000))
            }
            $marks += (__brisaOsc ('7770;start;' + (__brisaClean $line 120))) + (__brisaOsc '133;C')
            [Console]::Write($marks)
        }
        if ($global:__brisaHistoryHandler) { return (& $global:__brisaHistoryHandler $line) }
        return $true
    }
} catch {}
