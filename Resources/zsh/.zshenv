if [[ -n ${BRISA_USER_ZDOTDIR-} ]]; then
  export ZDOTDIR=$BRISA_USER_ZDOTDIR
else
  unset ZDOTDIR
fi
unset BRISA_USER_ZDOTDIR

[[ -f ${ZDOTDIR:-$HOME}/.zshenv ]] && builtin source ${ZDOTDIR:-$HOME}/.zshenv

if [[ -o interactive && -r $BRISA_ZSH/brisa.zsh ]]; then
  _brisa_load() {
    precmd_functions=(${precmd_functions:#_brisa_load})
    builtin source $BRISA_ZSH/brisa.zsh
    unfunction _brisa_load
  }
  precmd_functions+=(_brisa_load)
  _brisa_load_before_command() {
    preexec_functions=(${preexec_functions:#_brisa_load_before_command})
    (( $+functions[_brisa_load] )) && _brisa_load
    unfunction _brisa_load_before_command
  }
  preexec_functions+=(_brisa_load_before_command)
fi
