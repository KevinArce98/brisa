zmodload zsh/datetime

typeset -g BRISA_DIRS_FILE=${BRISA_DIRS_FILE:-${XDG_DATA_HOME:-$HOME/.local/share}/brisa/dirs}

_brisa_dirs_load() {
  reply=()
  [[ -r $BRISA_DIRS_FILE ]] && reply=("${(@f)$(<$BRISA_DIRS_FILE)}")
}

_brisa_record_directory() {
  emulate -L zsh
  (( ZSH_SUBSHELL == 0 )) || return 0
  [[ $PWD == $HOME || $PWD == / || $PWD == *[[:cntrl:]]* || $PWD == *'|'* ]] && return
  local -a reply updated fields
  local entry directory
  local -i visits=1
  _brisa_dirs_load
  for entry in $reply; do
    fields=("${(@s:|:)entry}")
    (( $#fields == 3 )) && [[ $fields[1] == <-> && $fields[2] == <-> ]] || continue
    directory=$fields[3]
    if [[ $directory == $PWD ]]; then
      visits=$(( fields[1] + 1 ))
    else
      updated+=($entry)
    fi
  done
  # The newest visit goes last, because the limit drops entries from the start.
  updated+=("$visits|$EPOCHSECONDS|$PWD")
  (( $#updated > 400 )) && updated=("${(@)updated[-400,-1]}")
  command mkdir -p ${BRISA_DIRS_FILE:h}
  local temporary=$BRISA_DIRS_FILE.$$.tmp
  print -rl -- $updated >| $temporary && command mv -f $temporary $BRISA_DIRS_FILE
}

_brisa_jump() {
  emulate -L zsh
  setopt extended_glob
  if (( $# == 0 )); then
    builtin cd ~
    return
  fi
  if (( $# == 1 )) && [[ -d $1 ]]; then
    builtin cd -- $1
    return
  fi

  local -a reply fields
  local entry directory word best=
  local -F best_score=0 score
  local -i age matched
  _brisa_dirs_load
  for entry in $reply; do
    fields=("${(@s:|:)entry}")
    (( $#fields == 3 )) && [[ $fields[1] == <-> && $fields[2] == <-> ]] || continue
    directory=$fields[3]
    [[ -d $directory && $directory != $PWD ]] || continue
    matched=1
    for word in "$@"; do
      [[ $directory == (#i)*${word}* ]] || { matched=0; break }
    done
    (( matched )) || continue
    age=$(( EPOCHSECONDS - fields[2] ))
    score=$(( fields[1] * (age < 3600 ? 4.0 : age < 86400 ? 2.0 : age < 604800 ? 1.0 : 0.5) ))
    [[ ${directory:t} == (#i)*${@[-1]}* ]] && (( score *= 2 ))
    if (( score > best_score )); then
      best_score=$score
      best=$directory
    fi
  done

  if [[ -n $best ]]; then
    builtin cd -- $best
  else
    print -u2 -r -- "$_brisa_messages[z_no_matches] $*"
    return 1
  fi
}

chpwd_functions+=(_brisa_record_directory)
(( $+functions[z] || $+aliases[z] || $+commands[z] )) || function z() { _brisa_jump "$@" }
