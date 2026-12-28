zmodload zsh/datetime

typeset -g _brisa_marker_started=

_brisa_marker_preexec() {
  emulate -L zsh
  _brisa_marker_started=$EPOCHSECONDS
  [[ $1 == *[[:cntrl:]]* || -z $1 ]] || (( $#1 > 2000 )) || builtin printf '\e]7770;command;%s\a' "${BRISA_TOKEN:+$BRISA_TOKEN;}$1"
  local command_text=${1//[[:cntrl:]]/ }
  builtin printf '\e]7770;start;%s\a\e]133;C\a' "${command_text[1,120]}"
}

_brisa_marker_precmd() {
  local exit_status=$?
  emulate -L zsh
  if [[ -n $_brisa_marker_started ]]; then
    builtin printf '\e]133;D;%d\a\e]7770;end;%s;%d;%d\a' $exit_status "${BRISA_TOKEN-}" $exit_status $(( EPOCHSECONDS - _brisa_marker_started ))
    _brisa_marker_started=
  fi
  [[ $PROMPT == *$'\e]133;A'* ]] || PROMPT=$'%{\e]133;A\a%}'$PROMPT$'%{\e]133;B\a\e]7770;prompt'${BRISA_TOKEN:+;$BRISA_TOKEN}$'\a%}'
}

preexec_functions+=(_brisa_marker_preexec)
precmd_functions+=(_brisa_marker_precmd)
_brisa_marker_precmd
