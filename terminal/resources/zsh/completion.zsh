zmodload zsh/complist
(( $+functions[compdef] )) || { autoload -Uz compinit && compinit -i }

zstyle ':completion:*' menu select
zstyle ':completion:*' verbose yes
zstyle ':completion:*' group-name ''
zstyle ':completion:*:descriptions' format '%F{8}── %d ──%f'
zstyle ':completion:*:messages' format '%F{yellow}%d%f'
zstyle ':completion:*:warnings' format "%F{red}${_brisa_messages[no_matches]}%f"
zstyle ':completion:*' matcher-list 'm:{a-zA-Z}={A-Za-z}' 'r:|[._-]=* r:|=*' 'l:|=* r:|=*'
zstyle ':completion:*' list-colors 'di=36' 'ln=35' 'ex=32' 'ma=30;46'
zstyle ':completion:*:options' description yes
zstyle ':completion:*:options' auto-description '%d'
bindkey -M menuselect '^[[Z' reverse-menu-complete
