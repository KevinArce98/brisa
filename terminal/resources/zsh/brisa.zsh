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
  (( ZSH_SUBSHELL == 0 )) && [[ -w $TTY ]] || return 0
  local encoded=${PWD//\%/%25}
  encoded=${encoded// /%20}
  encoded=${encoded//$'\n'/%0A}
  builtin printf '\e]7;file://%s\a' "${encoded//[[:cntrl:]]/}" > $TTY
}
chpwd_functions+=(_brisa_report_directory)
_brisa_report_directory

_brisa_user_prompt_active() {
  emulate -L zsh
  (( $+functions[starship_precmd] || $+functions[prompt_powerlevel9k_setup] || $+functions[prompt_powerlevel10k_setup] )) && return 0
  (( $+functions[_p9k_precmd] || $+functions[prompt_pure_setup] || $+functions[_omp_precmd] )) && return 0
  (( $+functions[prompt_starship_precmd] || $+functions[prompt_spaceship_setup] )) && return 0
  (( ${precmd_functions[(I)(*starship*|_omp_*|_p9k_*|*powerlevel*)]} )) && return 0
  [[ -n ${SPACESHIP_VERSION-} && ${(t)SPACESHIP_VERSION} != *export* ]] && return 0
  [[ -n ${ZSH_THEME-} && ${(t)ZSH_THEME} != *export* ]] && return 0
  [[ -n ${(M)${(k)parameters}:#POWERLEVEL9K_*} ]] && return 0
  [[ -z $PROMPT || $PROMPT == ('%m%# '|'%n@%m %1~ %# '|'%n@%m %~ %# '|'[%n@%m]%~%# '|'%n@%m:%~%# ') ]] && return 1
  return 0
}
case ${BRISA_PROMPT-} in
  0) ;;
  1) builtin source $BRISA_ZSH/prompt.zsh ;;
  *) _brisa_user_prompt_active || builtin source $BRISA_ZSH/prompt.zsh ;;
esac
unfunction _brisa_user_prompt_active

_brisa_keep_integration_across_exec() {
  emulate -L zsh
  setopt extended_glob
  local -a words=(${(z)1})
  [[ $words[1] == exec && -n ${BRISA_ZSH-} ]] || return 0
  local word program= skip_next=
  for word in $words[2,-1]; do
    if [[ -n $skip_next ]]; then
      skip_next=
    elif [[ $word == -a ]]; then
      skip_next=1
    elif [[ $word != -* ]]; then
      program=$word
      break
    fi
  done
  [[ $program == ('$SHELL'|'${SHELL}'|'"$SHELL"') ]] && program=$SHELL
  [[ ${program:t} == zsh(-[0-9.]##|) ]] || return 0
  [[ -z ${ZDOTDIR-} ]] || export BRISA_USER_ZDOTDIR=$ZDOTDIR
  export ZDOTDIR=$BRISA_ZSH
}
preexec_functions+=(_brisa_keep_integration_across_exec)

_brisa_clear_line() {
  BUFFER=
  CURSOR=0
  if [[ $KEYMAP == vicmd ]]; then
    zle -K viins
  fi
}
zle -N _brisa_clear_line
_brisa_bind_clear_line() {
  bindkey -M emacs '^[[7777~' _brisa_clear_line 2>/dev/null
  bindkey -M viins '^[[7777~' _brisa_clear_line 2>/dev/null
  bindkey -M vicmd '^[[7777~' _brisa_clear_line 2>/dev/null
  return 0
}
_brisa_bind_clear_line
precmd_functions+=(_brisa_bind_clear_line)
autoload -Uz add-zle-hook-widget && add-zle-hook-widget line-init _brisa_bind_clear_line

[[ ${BRISA_HISTORY_SEARCH:-1} == 0 ]] || builtin source $BRISA_ZSH/history-search.zsh

[[ -z ${BRISA_BIN-} || -n ${path[(r)$BRISA_BIN]} ]] || path+=($BRISA_BIN)

builtin source $BRISA_ZSH/markers.zsh
builtin source $BRISA_ZSH/directories.zsh
builtin source $BRISA_ZSH/completion.zsh
builtin source $BRISA_ZSH/completion-menu.zsh
builtin source $BRISA_ZSH/images.zsh

(( $+functions[_zsh_autosuggest_start] )) && _zsh_autosuggest_start
