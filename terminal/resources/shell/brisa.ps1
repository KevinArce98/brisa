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
