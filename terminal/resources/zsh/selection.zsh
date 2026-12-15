_warp_selection_bounds() {
  selection_start=$(( MARK < CURSOR ? MARK : CURSOR ))
  selection_end=$(( MARK < CURSOR ? CURSOR : MARK ))
}

typeset -g _warp_selection_state=

_warp_remember_selection() {
  _warp_selection_state=$HISTNO:$MARK:$CURSOR:$BUFFER
}

_warp_selection_is_current() {
  (( REGION_ACTIVE )) && [[ $_warp_selection_state == $HISTNO:$MARK:$CURSOR:$BUFFER ]]
}

_warp_start_selection() {
  (( REGION_ACTIVE )) && return
  MARK=$CURSOR
  REGION_ACTIVE=1
}

_warp_delete_selection() {
  local selection_start selection_end
  _warp_selection_bounds
  BUFFER=${BUFFER[1,selection_start]}${BUFFER[selection_end+1,-1]}
  CURSOR=$selection_start
  REGION_ACTIVE=0
  _warp_selection_state=
}

_warp_copy_selection() {
  local selection_start selection_end
  _warp_selection_bounds
  (( selection_end > selection_start )) || return
  local text=${BUFFER[selection_start+1,selection_end]}
  if (( $+commands[pbcopy] )); then
    print -rn -- "$text" | pbcopy
  else
    builtin printf '\e]52;c;%s\a' "$(print -rn -- "$text" | base64 | tr -d '\n')"
  fi
}

warp-select-left-char() { _warp_start_selection; zle .backward-char; _warp_remember_selection }
warp-select-right-char() { _warp_start_selection; zle .forward-char; _warp_remember_selection }
warp-select-left-word() { _warp_start_selection; zle .backward-word; _warp_remember_selection }
warp-select-right-word() { _warp_start_selection; zle .emacs-forward-word; _warp_remember_selection }
warp-select-to-line-start() { _warp_start_selection; zle .beginning-of-line; _warp_remember_selection }
warp-select-to-line-end() { _warp_start_selection; zle .end-of-line; _warp_remember_selection }

warp-copy() {
  (( REGION_ACTIVE )) || return 0
  _warp_copy_selection
  _warp_remember_selection
}

warp-cut() {
  (( REGION_ACTIVE )) || return 0
  _warp_copy_selection
  _warp_delete_selection
}

warp-backward-char() {
  if (( REGION_ACTIVE )); then
    CURSOR=$(( MARK < CURSOR ? MARK : CURSOR ))
    REGION_ACTIVE=0
  else
    zle .backward-char
  fi
}

warp-forward-char() {
  if (( REGION_ACTIVE )); then
    CURSOR=$(( MARK > CURSOR ? MARK : CURSOR ))
    REGION_ACTIVE=0
  else
    zle .forward-char
  fi
}

for selection_widget in warp-select-left-char warp-select-right-char warp-select-left-word \
  warp-select-right-word warp-select-to-line-start warp-select-to-line-end warp-copy warp-cut; do
  zle -N $selection_widget
done

zmodload zsh/zleparameter 2>/dev/null

_warp_widget_is_replaceable() {
  [[ ${widgets[$1]-builtin} == (builtin|user:_zsh_autosuggest_*|user:_zsh_highlight_widget_*|user:_warp_*|user:warp-*) ]]
}

_warp_widget_is_replaceable backward-char && zle -N backward-char warp-backward-char
_warp_widget_is_replaceable forward-char && zle -N forward-char warp-forward-char

for movement_widget in backward-word forward-word beginning-of-line end-of-line; do
  _warp_widget_is_replaceable $movement_widget || continue
  functions[_warp_deselect_$movement_widget]="REGION_ACTIVE=0; zle .$movement_widget -- \"\$@\""
  zle -N $movement_widget _warp_deselect_$movement_widget
done

_warp_keep_original() {
  if [[ $widgets[$1] == builtin ]]; then
    functions[_warp_call_original_$1]="zle .$1 -- \"\$@\""
    zle -N _warp_original_$1 _warp_call_original_$1
  else
    zle -A $1 _warp_original_$1
  fi
}

for replacing_widget in self-insert bracketed-paste; do
  _warp_keep_original $replacing_widget
  functions[_warp_replace_$replacing_widget]="if _warp_selection_is_current; then _warp_delete_selection; else REGION_ACTIVE=0; fi; zle _warp_original_$replacing_widget -- \"\$@\""
  zle -N $replacing_widget _warp_replace_$replacing_widget
done

for deleting_widget in backward-delete-char delete-char; do
  _warp_keep_original $deleting_widget
  functions[_warp_delete_$deleting_widget]="if _warp_selection_is_current; then _warp_delete_selection; else REGION_ACTIVE=0; zle _warp_original_$deleting_widget -- \"\$@\"; fi"
  zle -N $deleting_widget _warp_delete_$deleting_widget
done

unset selection_widget movement_widget replacing_widget deleting_widget

zle_highlight+=(region:bg=8,fg=15)

typeset -A _warp_current_bindings
for _warp_binding_line in "${(@f)$(bindkey)}"; do
  _warp_current_bindings[${(Q)${_warp_binding_line% *}}]=${_warp_binding_line##* }
done
unset _warp_binding_line

_warp_bind_unless_taken() {
  [[ ${_warp_current_bindings[$1]:-undefined-key} == (undefined-key|warp-*) ]] && bindkey -- $1 $2
}

_warp_bind_unless_taken '^[[1;2D' warp-select-left-char
_warp_bind_unless_taken '^[[1;2C' warp-select-right-char
_warp_bind_unless_taken '^[[29~' warp-select-left-word
_warp_bind_unless_taken '^[[31~' warp-select-right-word
_warp_bind_unless_taken '^[[32~' warp-select-to-line-start
_warp_bind_unless_taken '^[[25~' warp-select-to-line-end
_warp_bind_unless_taken '^[[33~' warp-copy
_warp_bind_unless_taken '^X^W' warp-cut
unset _warp_current_bindings
unfunction _warp_bind_unless_taken _warp_widget_is_replaceable
