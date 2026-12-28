if set -q BRISA_BIN; and not contains -- $BRISA_BIN $PATH
    set -gx PATH $PATH $BRISA_BIN
end

function _brisa_preexec --on-event fish_preexec
    set -g _brisa_started (date +%s)
    set -l text "$argv"
    if not string match -rq '[[:cntrl:]]' -- "$text"; and test (string length -- "$text") -le 2000
        set -l token_prefix
        set -q BRISA_TOKEN; and set token_prefix "$BRISA_TOKEN;"
        printf '\e]7770;command;%s%s\a' "$token_prefix" "$text"
    end
    set text (string replace -ra '[[:cntrl:]]' ' ' -- "$text")
    printf '\e]7770;start;%s\a\e]133;C\a' (string sub -l 120 -- "$text")
end

function _brisa_postexec --on-event fish_postexec
    set -l code $status
    if set -q _brisa_started
        printf '\e]133;D;%d\a\e]7770;end;%s;%d;%d\a' $code "$BRISA_TOKEN" $code (math (date +%s) - $_brisa_started)
        set -e _brisa_started
    end
end

function _brisa_prompt --on-event fish_prompt
    set -l encoded (string replace -a '%' '%25' -- $PWD | string replace -a ' ' '%20' | string replace -a ';' '%3B' | string replace -ra '[[:cntrl:]]' '' | string join '%0A')
    printf '\e]7;file://%s\a' "$encoded"
    printf '\e]133;A\a\e]7770;prompt%s\a' (set -q BRISA_TOKEN; and echo ";$BRISA_TOKEN")
end

for _brisa_sequence in \e\[25~ \e\[29~ \e\[31~ \e\[32~ \e\[33~
    bind $_brisa_sequence ''
end
set -e _brisa_sequence
