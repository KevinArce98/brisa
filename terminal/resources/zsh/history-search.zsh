zmodload zsh/parameter

typeset -gi BRISA_HISTORY_SEARCH_ROWS=${BRISA_HISTORY_SEARCH_ROWS:-10}

_brisa_history_matches() {
  local query=$1 word
  reply=("${(@)_brisa_history_entries}")
  for word in ${(z)query}; do
    reply=("${(@M)reply:#(#i)*${word}*}")
  done
}

_brisa_history_render() {
  local query=$1
  local -i selected=$2 first=$3
  local -i last=$(( first + BRISA_HISTORY_SEARCH_ROWS - 1 ))
  (( last > $#reply )) && last=$#reply

  local -i width=$(( COLUMNS - 4 ))
  local listing= line
  local -i index highlight_start=-1 highlight_end=-1
  for (( index = first; index <= last; index++ )); do
    line=${reply[index]//$'\n'/ ↵ }
    (( $#line > width )) && line="${line[1,width-1]}…"
    listing+=$'\n'
    if (( index == selected )); then
      highlight_start=$#listing
      listing+="❯ $line"
      highlight_end=$#listing
    else
      listing+="  $line"
    fi
  done
  (( $#reply == 0 )) && listing=$'\n'"  $_brisa_messages[no_matches]"

  PREDISPLAY="$_brisa_messages[history] ($#reply) › "
  BUFFER=$query
  CURSOR=$#BUFFER
  POSTDISPLAY=$listing
  region_highlight=("P0 $#PREDISPLAY fg=cyan,bold")
  if (( highlight_start >= 0 )); then
    region_highlight+=("P$(( $#PREDISPLAY + $#BUFFER + highlight_start )) $(( $#PREDISPLAY + $#BUFFER + highlight_end )) fg=green,bold")
  fi
  zle -R
}

_brisa_history_search() {
  emulate -L zsh
  setopt extended_glob local_traps

  local original_buffer=$BUFFER
  local -i original_cursor=$CURSOR
  local query=$BUFFER key sequence accepted=
  local -i selected=1 first=1 interrupted=0
  local -a reply saved_highlight _brisa_history_entries
  _brisa_history_entries=("${(@u)history}")
  saved_highlight=("${(@)region_highlight}")
  trap 'interrupted=1' INT

  {
    _brisa_history_matches "$query"
    while true; do
      (( selected > $#reply )) && selected=$#reply
      (( selected < 1 )) && selected=1
      (( selected < first )) && first=selected
      (( selected >= first + BRISA_HISTORY_SEARCH_ROWS )) && first=$(( selected - BRISA_HISTORY_SEARCH_ROWS + 1 ))
      _brisa_history_render "$query" $selected $first

      read -k key || break
      (( interrupted )) && break

      case $key in
        $'\r'|$'\n')
          (( $#reply )) && accepted=${reply[selected]}
          break
          ;;
        $'\x07'|$'\x03')
          break
          ;;
        $'\x7f'|$'\x08')
          query=${query[1,-2]}
          selected=1 first=1
          _brisa_history_matches "$query"
          ;;
        $'\x15')
          query=
          selected=1 first=1
          _brisa_history_matches "$query"
          ;;
        $'\t')
          (( $#reply )) && accepted=${reply[selected]}
          break
          ;;
        $'\x12'|$'\x0e')
          (( selected++ ))
          ;;
        $'\x10')
          (( selected-- ))
          ;;
        $'\e')
          sequence=
          while read -k -t 0.03 key; do
            sequence+=$key
            [[ $sequence != [\[O]* ]] && break
            (( $#sequence > 1 )) && [[ $key == [A-Za-z~] ]] && break
          done
          case $sequence in
            '[A'|'OA') (( selected-- )) ;;
            '[B'|'OB') (( selected++ )) ;;
            '[7774~')
              while read -k -t 0.3 key && [[ $key != ';' ]]; do :; done
              (( $#reply )) && accepted=${reply[selected]}
              break
              ;;
            '') break ;;
          esac
          ;;
        [[:print:]])
          query+=$key
          selected=1 first=1
          _brisa_history_matches "$query"
          ;;
      esac
    done
  } always {
    PREDISPLAY=
    POSTDISPLAY=
    region_highlight=("${(@)saved_highlight}")
  }

  if [[ -n $accepted ]]; then
    BUFFER=$accepted
    CURSOR=$#BUFFER
  else
    BUFFER=$original_buffer
    CURSOR=$original_cursor
  fi
  zle -R
}

zle -N _brisa_history_search
case ${${(z)"$(bindkey '^R')"}[-1]} in
  history-incremental-search-backward|history-incremental-pattern-search-backward|redisplay|undefined-key|_brisa_history_search)
    bindkey '^R' _brisa_history_search
    ;;
esac
ZSH_AUTOSUGGEST_CLEAR_WIDGETS+=(_brisa_history_search)
