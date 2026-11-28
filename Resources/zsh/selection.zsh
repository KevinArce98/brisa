_warp_selection_bounds() {
  selection_start=$(( MARK < CURSOR ? MARK : CURSOR ))
  selection_end=$(( MARK < CURSOR ? CURSOR : MARK ))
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
}

_warp_copy_selection() {
  local selection_start selection_end
  _warp_selection_bounds
  (( selection_end > selection_start )) || return
  print -rn -- "${BUFFER[selection_start+1,selection_end]}" | pbcopy
}

warp-select-left-char() { _warp_start_selection; zle .backward-char }
warp-select-right-char() { _warp_start_selection; zle .forward-char }
warp-select-left-word() { _warp_start_selection; zle .backward-word }
warp-select-right-word() { _warp_start_selection; zle .emacs-forward-word }
warp-select-to-line-start() { _warp_start_selection; zle .beginning-of-line }
warp-select-to-line-end() { _warp_start_selection; zle .end-of-line }

warp-copy() {
  (( REGION_ACTIVE )) || return 0
  _warp_copy_selection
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

zle -N backward-char warp-backward-char
zle -N forward-char warp-forward-char

for movement_widget in backward-word forward-word beginning-of-line end-of-line; do
  functions[_warp_deselect_$movement_widget]="REGION_ACTIVE=0; zle .$movement_widget -- \"\$@\""
  zle -N $movement_widget _warp_deselect_$movement_widget
done

for replacing_widget in self-insert bracketed-paste; do
  zle -A $replacing_widget _warp_original_$replacing_widget
  functions[_warp_replace_$replacing_widget]="if (( REGION_ACTIVE )); then if [[ \$LASTWIDGET == warp-(select-*|copy) ]]; then _warp_delete_selection; else REGION_ACTIVE=0; fi; fi; zle _warp_original_$replacing_widget -- \"\$@\""
  zle -N $replacing_widget _warp_replace_$replacing_widget
done

for deleting_widget in backward-delete-char delete-char; do
  zle -A $deleting_widget _warp_original_$deleting_widget
  functions[_warp_delete_$deleting_widget]="if (( REGION_ACTIVE )) && [[ \$LASTWIDGET == warp-(select-*|copy) ]]; then _warp_delete_selection; else REGION_ACTIVE=0; zle _warp_original_$deleting_widget -- \"\$@\"; fi"
  zle -N $deleting_widget _warp_delete_$deleting_widget
done

unset selection_widget movement_widget replacing_widget deleting_widget

zle_highlight+=(region:bg=8,fg=15)

bindkey '^[[1;2D' warp-select-left-char
bindkey '^[[1;2C' warp-select-right-char
bindkey '^[[29~' warp-select-left-word
bindkey '^[[31~' warp-select-right-word
bindkey '^[[32~' warp-select-to-line-start
bindkey '^[[25~' warp-select-to-line-end
bindkey '^[[33~' warp-copy
bindkey '^X^W' warp-cut
