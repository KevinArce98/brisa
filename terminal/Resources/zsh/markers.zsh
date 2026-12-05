zmodload zsh/datetime

typeset -g _brisa_marker_started=

_brisa_marker_preexec() {
  emulate -L zsh
  _brisa_marker_started=$EPOCHSECONDS
  [[ $1 == *[[:cntrl:]]* || -z $1 ]] || builtin printf '\e]7770;command;%s\a' "${1[1,2000]}"
  local command_text=${1//[[:cntrl:]]/ }
  builtin printf '\e]7770;start;%s\a\e]133;C\a' "${command_text[1,120]}"
}

_brisa_marker_precmd() {
  local exit_status=$?
  emulate -L zsh
  if [[ -n $_brisa_marker_started ]]; then
    builtin printf '\e]133;D;%d\a\e]7770;end;%d;%d\a' $exit_status $exit_status $(( EPOCHSECONDS - _brisa_marker_started ))
    _brisa_marker_started=
  fi
  [[ $PROMPT == *$'\e]133;A'* ]] || PROMPT=$'%{\e]133;A\a%}'$PROMPT$'%{\e]133;B\a\e]7770;prompt\a%}'
}

_brisa_read_distance() {
  local key digits=
  while (( $#digits < 6 )) && read -k 1 -t 0.2 key; do
    [[ $key == [0-9] ]] || break
    digits+=$key
  done
  REPLY=${digits:-0}
}

_brisa_cursor_left() {
  emulate -L zsh
  local REPLY
  _brisa_read_distance
  (( CURSOR = CURSOR > REPLY ? CURSOR - REPLY : 0 ))
  REGION_ACTIVE=0
}

_brisa_cursor_right() {
  emulate -L zsh
  local REPLY
  _brisa_read_distance
  (( CURSOR = CURSOR + REPLY < $#BUFFER ? CURSOR + REPLY : $#BUFFER ))
  REGION_ACTIVE=0
}

zle -N _brisa_cursor_left
zle -N _brisa_cursor_right
for _brisa_keymap in emacs viins vicmd; do
  bindkey -M $_brisa_keymap '^[[7771~' _brisa_cursor_left
  bindkey -M $_brisa_keymap '^[[7772~' _brisa_cursor_right
done
unset _brisa_keymap
ZSH_AUTOSUGGEST_IGNORE_WIDGETS+=(_brisa_cursor_left _brisa_cursor_right)

preexec_functions+=(_brisa_marker_preexec)
precmd_functions+=(_brisa_marker_precmd)
_brisa_marker_precmd
