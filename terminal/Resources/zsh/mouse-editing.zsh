setopt combining_chars

typeset -ga _brisa_cell_starts _brisa_cell_ends
typeset -gi _brisa_layout_width

_brisa_layout_input() {
  emulate -L zsh
  local -i width=${COLUMNS:-80} column=$1 row=0 index char_width start
  local char
  (( width > 0 )) || width=80
  (( column < width )) || column=0
  _brisa_layout_width=$width
  _brisa_cell_starts=()
  _brisa_cell_ends=()
  for (( index = 1; index <= $#BUFFER; index++ )); do
    char=$BUFFER[index]
    case $char in
      $'\n') char_width=$(( width - column )) ;;
      $'\t') char_width=$(( 8 - column % 8 )) ;;
      *) char_width=${(m)#char} ;;
    esac
    if (( char_width == 0 && index > 1 )) && [[ $char != $'\n' ]]; then
      _brisa_cell_starts[index]=$_brisa_cell_starts[index-1]
      _brisa_cell_ends[index]=$_brisa_cell_ends[index-1]
      continue
    fi
    if [[ $char != $'\n' ]] && (( column + char_width > width )); then
      if [[ $char == $'\t' ]]; then
        char_width=$(( width - column ))
      else
        (( row++, column = 0 ))
      fi
    fi
    start=$(( row * width + column ))
    _brisa_cell_starts[index]=$start
    _brisa_cell_ends[index]=$(( start + (char_width > 0 ? char_width : 1) ))
    if [[ $char == $'\n' ]]; then
      (( row++, column = 0 ))
    else
      (( column += char_width ))
      (( column < width )) || (( row++, column = 0 ))
    fi
  done
}

_brisa_offset_before() {
  local -i position=$1 index
  for (( index = 1; index <= $#BUFFER; index++ )); do
    (( _brisa_cell_ends[index] > position )) && { REPLY=$(( index - 1 )); return }
  done
  REPLY=$#BUFFER
}

_brisa_offset_after() {
  local -i position=$1 index
  for (( index = $#BUFFER; index >= 1; index-- )); do
    (( _brisa_cell_starts[index] <= position )) && { REPLY=$index; return }
  done
  REPLY=0
}

_brisa_line_bounds() {
  local -i offset=$1
  local before=${BUFFER[1,offset]} after=${BUFFER[offset+1,-1]}
  local line_start=${before##*$'\n'} line_end=${after%%$'\n'*}
  reply=($(( offset - $#line_start )) $(( offset + $#line_end )))
}

_brisa_read_field() {
  local key
  REPLY=
  while read -k 1 -t 0.3 key; do
    [[ $key == ';' ]] && return 0
    [[ $key == [-0-9a-z] && $#REPLY -lt 8 ]] || return 1
    REPLY+=$key
  done
  return 1
}

_brisa_report_region() {
  builtin printf '\e]7770;region;%d\a' $(( REGION_ACTIVE ? 1 : 0 ))
}

brisa-mouse-edit() {
  emulate -L zsh
  local REPLY mode
  local -a fields reply
  _brisa_read_field || return 0
  mode=$REPLY
  while (( $#fields < 5 )); do
    _brisa_read_field && [[ $REPLY == (-|)<-> ]] || return 0
    fields+=($REPLY)
  done
  if [[ -n $PREBUFFER || $#BUFFER -gt 20000 ]]; then
    _brisa_report_region
    return 0
  fi

  local -i input_column=$fields[1]
  _brisa_layout_input $input_column
  local -i width=$_brisa_layout_width
  local -i input_start=$input_column
  (( input_column < width )) || input_start=0
  local -i anchor_row=$fields[2] anchor_column=$fields[3]
  local -i target_row=$fields[4] target_column=$fields[5]
  local -i anchor=$(( anchor_row * width + anchor_column ))
  local -i target=$(( target_row * width + target_column ))
  (( anchor_row == 0 && anchor < input_start )) && anchor=$input_start
  (( target_row == 0 && target < input_start )) && target=$input_start

  case $mode in
    p)
      if (( target_row >= 0 )); then
        _brisa_offset_before $target
        CURSOR=$REPLY
        REGION_ACTIVE=0
      fi
      ;;
    r)
      if (( anchor_row < 0 || target_row < 0 )); then
        REGION_ACTIVE=0
      else
        local -i low=$(( anchor < target ? anchor : target )) high=$(( anchor < target ? target : anchor ))
        local -i first last
        _brisa_offset_before $low
        first=$REPLY
        _brisa_offset_after $(( high - 1 ))
        last=$REPLY
        if (( first < last )); then
          if (( target < anchor )); then
            MARK=$last CURSOR=$first
          else
            MARK=$first CURSOR=$last
          fi
          REGION_ACTIVE=1
          _warp_remember_selection
        else
          CURSOR=$first
          REGION_ACTIVE=0
        fi
      fi
      ;;
    l)
      if (( target_row < 0 )); then
        REGION_ACTIVE=0
      else
        _brisa_offset_before $target
        _brisa_line_bounds $REPLY
        if (( reply[1] < reply[2] )); then
          MARK=$reply[1] CURSOR=$reply[2]
          REGION_ACTIVE=1
          _warp_remember_selection
        fi
      fi
      ;;
    e)
      if (( target_row >= 0 )); then
        local -i start=$(( REGION_ACTIVE ? MARK : CURSOR ))
        _brisa_offset_before $target
        if (( REPLY != start )); then
          MARK=$start CURSOR=$REPLY
          REGION_ACTIVE=1
          _warp_remember_selection
        fi
      fi
      ;;
  esac
  _brisa_report_region
}

zle -N brisa-mouse-edit
for _brisa_keymap in emacs viins vicmd; do
  bindkey -M $_brisa_keymap '^[[7773~' brisa-mouse-edit
done
unset _brisa_keymap
ZSH_AUTOSUGGEST_IGNORE_WIDGETS+=(brisa-mouse-edit)
