builtin source $BRISA_ZSH/messages.zsh

(( $+functions[_zsh_autosuggest_start] )) || builtin source $BRISA_ZSH/vendor/zsh-autosuggestions/zsh-autosuggestions.zsh
ZSH_AUTOSUGGEST_IGNORE_WIDGETS+=('_warp_original_*')

(( $+widgets[warp-copy] )) || builtin source $BRISA_ZSH/selection.zsh
(( $+widgets[brisa-mouse-edit] )) || builtin source $BRISA_ZSH/mouse-editing.zsh

bindkey '^[Z' redo

(( $+functions[_zsh_highlight] )) || builtin source $BRISA_ZSH/vendor/zsh-syntax-highlighting/zsh-syntax-highlighting.zsh
typeset -gA ZSH_HIGHLIGHT_STYLES
ZSH_HIGHLIGHT_STYLES[path]=none
ZSH_HIGHLIGHT_STYLES[path_prefix]=none
ZSH_HIGHLIGHT_STYLES[autodirectory]=fg=green
ZSH_HIGHLIGHT_STYLES[precommand]=fg=green
ZSH_HIGHLIGHT_STYLES[suffix-alias]=fg=green

_brisa_report_directory() {
  emulate -L zsh
  local encoded=${PWD//\%/%25}
  encoded=${encoded// /%20}
  encoded=${encoded//$'\n'/%0A}
  builtin printf '\e]7;file://%s\a' "${encoded//[[:cntrl:]]/}"
}
chpwd_functions+=(_brisa_report_directory)
_brisa_report_directory

[[ ${BRISA_PROMPT:-1} == 0 ]] || builtin source $BRISA_ZSH/prompt.zsh
[[ ${BRISA_HISTORY_SEARCH:-1} == 0 ]] || builtin source $BRISA_ZSH/history-search.zsh

[[ -z ${BRISA_BIN-} || -n ${path[(r)$BRISA_BIN]} ]] || path+=($BRISA_BIN)

builtin source $BRISA_ZSH/markers.zsh
builtin source $BRISA_ZSH/directories.zsh
builtin source $BRISA_ZSH/completion.zsh
builtin source $BRISA_ZSH/completion-menu.zsh
builtin source $BRISA_ZSH/images.zsh

(( $+functions[_zsh_autosuggest_start] )) && _zsh_autosuggest_start
