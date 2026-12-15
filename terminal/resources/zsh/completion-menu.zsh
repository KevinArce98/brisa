typeset -ga _brisa_menu_words _brisa_menu_labels _brisa_menu_kinds _brisa_menu_calls
typeset -ga _brisa_menu_call_options _brisa_menu_call_context
typeset -g _brisa_menu_word= _brisa_menu_unambiguous=
typeset -gi _brisa_menu_matches=0 _brisa_menu_choice=0 _brisa_menu_drill=0
typeset -gi BRISA_MENU_LIMIT=${BRISA_MENU_LIMIT:-400}
typeset -g _brisa_menu_fallback=${${(z)"$(bindkey '^I')"}[-1]}
[[ -n $_brisa_menu_fallback && $_brisa_menu_fallback != brisa-* ]] || _brisa_menu_fallback=expand-or-complete

_brisa_menu_compadd() {
  local -a arguments=("$@") options output display arrays prefix hidden_prefix file_prefix file_flag
  zparseopts -D -a options \
    O:=output A:=output D:=output d:=display a=arrays k=arrays \
    P:=prefix p:=hidden_prefix W:=file_prefix f=file_flag \
    q Q e n U l 1 2 C F: S: s: i: I: J: V: X: x: o:: r: R: E: M+:
  if (( $#output )); then
    builtin compadd "${arguments[@]}"
    return
  fi

  local -a matched labels
  if (( $#display )); then
    labels=("${(@P)display[2]}")
    builtin compadd -O matched -D labels "${arguments[@]}"
  else
    builtin compadd -O matched "${arguments[@]}"
  fi
  builtin compadd "${arguments[@]}"
  local result=$?
  (( $#matched )) || return result

  options+=("${prefix[@]}" "${hidden_prefix[@]}" "${file_prefix[@]}" "${file_flag[@]}")
  _brisa_menu_call_options+=("${(j: :)${(@q)options}}")
  local -a context=("$IPREFIX" "$PREFIX" "$SUFFIX" "$ISUFFIX")
  _brisa_menu_call_context+=("${(j: :)${(@q)context}}")
  local -i call=$#_brisa_menu_call_options index
  local -i quoted=${options[(I)-Q]}
  local word shown kind directory=${file_prefix[2]}${hidden_prefix[2]}
  [[ $directory == '('* ]] && directory=
  for (( index = 1; index <= $#matched; index++ )); do
    (( $#_brisa_menu_words < BRISA_MENU_LIMIT )) || break
    word=$matched[index]
    shown=$word
    (( quoted )) && shown=${(Q)word}
    if (( $#file_flag )) && [[ -d $directory$shown ]]; then
      kind=d
    elif (( $#file_flag )); then
      kind=f
    elif [[ $word == -* ]]; then
      kind=o
    else
      kind=c
    fi
    _brisa_menu_words+=("$word")
    [[ $kind == d && -z $labels[index] ]] && shown+=/
    _brisa_menu_labels+=("${${labels[index]:-$shown}[1,240]}")
    _brisa_menu_kinds+=($kind)
    _brisa_menu_calls+=($call)
  done
  return result
}

_brisa_menu_collect() {
  _brisa_menu_words=() _brisa_menu_labels=() _brisa_menu_kinds=() _brisa_menu_calls=()
  _brisa_menu_call_options=() _brisa_menu_call_context=()
  _brisa_menu_word=$PREFIX$SUFFIX
  compadd() { _brisa_menu_compadd "$@" }
  {
    _main_complete
  } always {
    unfunction compadd
  }
  _brisa_menu_matches=$compstate[nmatches]
  _brisa_menu_unambiguous=$compstate[unambiguous]
  compstate[insert]=
  compstate[list]=
}

_brisa_menu_insert() {
  local -i call=$_brisa_menu_calls[_brisa_menu_choice]
  local -a options=("${(@Q)${(z)_brisa_menu_call_options[call]}}")
  local -a context=("${(@Q)${(z)_brisa_menu_call_context[call]}}")
  IPREFIX=$context[1] PREFIX=$context[2] SUFFIX=$context[3] ISUFFIX=$context[4]
  builtin compadd -U "${options[@]}" -- "$_brisa_menu_words[_brisa_menu_choice]"
  compstate[list]=
}

_brisa_menu_encode() {
  emulate -L zsh
  setopt extended_glob
  REPLY=${1//(#m)[%;[:cntrl:]]/%${(l:2::0:)$(( [##16] #MATCH ))}}
  [[ $REPLY == *[^[:print:]]* ]] || return 0
  local readable=$REPLY character
  REPLY=
  for character in "${(@s::)readable}"; do
    if [[ $character == [^[:print:]] ]] && (( #character < 256 )); then
      REPLY+=%${(l:2::0:)$(( [##16] #character ))}
    else
      REPLY+=$character
    fi
  done
}

_brisa_menu_publish() {
  emulate -L zsh
  local -a items
  local -i index
  for (( index = 1; index <= $#_brisa_menu_words; index++ )); do
    _brisa_menu_encode "$_brisa_menu_kinds[index]$_brisa_menu_labels[index]"
    items+=("$REPLY")
  done
  builtin printf '\e]7770;menu;%s;%s\a' "$1" "${(j:;:)items}"
}

_brisa_menu_await() {
  emulate -L zsh
  setopt extended_glob
  local key reply= prefix=$'\e[7775~'
  while read -k 1 -t 600 key; do
    [[ $key == ';' ]] && break
    reply+=$key
    if (( $#reply <= $#prefix )) && [[ $prefix == "$reply"* ]]; then
      continue
    fi
    if [[ $reply != "$prefix"(x|d|)[0-9]# || $#reply -ge 24 ]]; then
      zle -U -- "$reply"
      return 1
    fi
  done
  local answer=${reply##*\~}
  [[ $reply == *$'\e[7775~'* && $answer == (d|)<-> ]] || return 1
  [[ $answer == d* ]] && _brisa_menu_drill=1 || _brisa_menu_drill=0
  _brisa_menu_choice=$(( ${answer#d} + 1 ))
  (( _brisa_menu_choice <= $#_brisa_menu_words ))
}

brisa-complete-menu() {
  local REPLY token
  _brisa_read_field || return 0
  token=$REPLY
  local -i drilled=0
  while true; do
    zle _brisa_menu_collect
    if (( _brisa_menu_matches < 2 || $#_brisa_menu_words < 2 )) ||
       (( !drilled && $#_brisa_menu_unambiguous > $#_brisa_menu_word )); then
      zle $_brisa_menu_fallback
      return
    fi
    POSTDISPLAY=
    zle -R
    _brisa_menu_publish $token
    _brisa_menu_await || return 0
    zle _brisa_menu_insert
    [[ $_brisa_menu_drill == 1 && $_brisa_menu_kinds[_brisa_menu_choice] == d ]] || return 0
    drilled=1
  done
}

brisa-ignore-menu-answer() {
  local REPLY
  _brisa_read_field
}

zle -C _brisa_menu_collect complete-word _brisa_menu_collect
zle -C _brisa_menu_insert complete-word _brisa_menu_insert
zle -N brisa-complete-menu
zle -N brisa-ignore-menu-answer
for _brisa_keymap in emacs viins vicmd; do
  bindkey -M $_brisa_keymap '^[[7774~' brisa-complete-menu
  bindkey -M $_brisa_keymap '^[[7775~' brisa-ignore-menu-answer
done
unset _brisa_keymap
ZSH_AUTOSUGGEST_IGNORE_WIDGETS+=(brisa-ignore-menu-answer)
