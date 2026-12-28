zmodload zsh/datetime

typeset -g _brisa_command_started=
typeset -g _brisa_git_fd=
typeset -g _brisa_git_directory=
typeset -g _brisa_git_branch=
typeset -g _brisa_git_marks=
typeset -g _brisa_duration=
typeset -gi BRISA_SLOW_COMMAND_SECONDS=${BRISA_SLOW_COMMAND_SECONDS:-2}

_brisa_git_parse() {
  emulate -L zsh
  setopt extended_glob
  _brisa_git_branch=
  _brisa_git_marks=

  local -a status_lines
  status_lines=(${(f)1})
  [[ $status_lines[1] == '## '* ]] || return

  local header=${status_lines[1]#\#\# }
  local branch=${header#No commits yet on }
  branch=${branch%%...*}
  branch=${branch%% \[*}
  [[ $branch == 'HEAD (no branch)' ]] && branch=$_brisa_messages[detached_head]
  _brisa_git_branch=$branch

  local staged= modified= untracked= entry
  for entry in "${(@)status_lines[2,-1]}"; do
    if [[ $entry == '??'* ]]; then
      untracked=1
    else
      [[ ${entry[1]} != ' ' ]] && staged=1
      [[ ${entry[2]} != ' ' ]] && modified=1
    fi
  done

  local marks=
  local -a match mbegin mend
  [[ $header == (#b)*'ahead '([0-9]##)* ]] && marks+=" %F{7}↑${match[1]}%f"
  [[ $header == (#b)*'behind '([0-9]##)* ]] && marks+=" %F{7}↓${match[1]}%f"
  [[ -n $staged ]] && marks+=" %F{blue}+%f"
  [[ -n $modified ]] && marks+=" %F{yellow}●%f"
  [[ -n $untracked ]] && marks+=" %F{8}?%f"
  _brisa_git_marks=$marks
}

_brisa_git_close() {
  emulate -L zsh
  [[ -n $_brisa_git_fd ]] || return
  zle -F $_brisa_git_fd 2>/dev/null
  exec {_brisa_git_fd}<&-
  _brisa_git_fd=
}

_brisa_git_ready() {
  emulate -L zsh
  local descriptor=$1 output=
  zle -F $descriptor 2>/dev/null
  IFS= read -r -d '' -u $descriptor output
  exec {descriptor}<&-
  [[ $descriptor == $_brisa_git_fd ]] && _brisa_git_fd=
  _brisa_git_parse "$output"
  _brisa_prompt_build
  zle && zle reset-prompt
}

_brisa_in_git_repository() {
  emulate -L zsh
  [[ -z ${GIT_DIR-} ]] || return 0
  local directory=$PWD
  until [[ -e $directory/.git ]]; do
    [[ -n $directory ]] || return 1
    directory=${directory%/*}
  done
}

_brisa_git_is_installed() {
  emulate -L zsh
  [[ -n ${commands[git]-} ]] || return 1
  [[ $OSTYPE == darwin* && $commands[git] == /usr/bin/git ]] || return 0
  /usr/bin/xcode-select -p &>/dev/null
}

_brisa_git_status() {
  emulate -L zsh
  _brisa_git_is_installed || return 0
  local -a guard=(-c core.fsmonitor=false)
  local scope key driver filters
  filters=$(GIT_OPTIONAL_LOCKS=0 command git config --show-scope --name-only --get-regexp '^filter\..*\.(clean|process)$' 2>/dev/null) || (( $? <= 1 )) || return 0
  for scope key in ${(f)${filters//$'\t'/$'\n'}}; do
    [[ $scope == (local|worktree) ]] || continue
    [[ $key == filter.*.(clean|process) && $key != *=* ]] || return 0
    driver=${key%.*}
    guard+=(-c "$key=" -c "$driver.required=false")
  done
  GIT_OPTIONAL_LOCKS=0 command git "${guard[@]}" status --porcelain=v1 --branch 2>/dev/null
}

_brisa_git_start() {
  emulate -L zsh
  _brisa_git_close
  if [[ $_brisa_git_directory != $PWD ]]; then
    _brisa_git_branch=
    _brisa_git_marks=
    _brisa_git_directory=$PWD
  fi
  if ! _brisa_in_git_repository; then
    _brisa_git_branch=
    _brisa_git_marks=
    return
  fi
  exec {_brisa_git_fd}< <(_brisa_git_status)
  zle -F $_brisa_git_fd _brisa_git_ready
}

_brisa_python_environment() {
  emulate -L zsh
  setopt extended_glob
  local name=${CONDA_PROMPT_MODIFIER-}
  [[ -z ${VIRTUAL_ENV-} ]] || name=${VIRTUAL_ENV_PROMPT:-${VIRTUAL_ENV:t}}
  [[ -z ${VIRTUAL_ENV_DISABLE_PROMPT-} ]] || name=${CONDA_PROMPT_MODIFIER-}
  name=${name//[[:cntrl:]]/}
  REPLY=${${name##[ \(]#}%%[ \)]#}
}

_brisa_prompt_build() {
  emulate -L zsh
  local location=${(%):-%~}
  local parent=
  local folder=$location
  if [[ $location == */?* ]]; then
    parent=${location:h}
    [[ $parent == / ]] || parent+=/
    folder=${location:t}
  fi
  local REPLY
  _brisa_python_environment
  psvar=("$parent" "$folder" "$_brisa_git_branch" "$_brisa_duration" "$REPLY")

  local divider=" %F{8}│%f "
  local newline=$'\n'
  local marker_start=$'%{\e]133;A\a%}'
  local marker_end=$'%{\e]133;B\a\e]7770;prompt'${BRISA_TOKEN:+;$BRISA_TOKEN}$'\a%}'
  PROMPT="${marker_start}%F{8}╭%f %F{8}%1v%f%B%F{cyan}%2v%f%b"
  [[ -n $_brisa_git_branch ]] && PROMPT+="${divider}%F{green}%3v%f${_brisa_git_marks}"
  [[ -n $REPLY ]] && PROMPT+="${divider}%F{magenta}%5v%f"
  [[ -n $_brisa_duration ]] && PROMPT+="${divider}%F{8}%4v%f"
  PROMPT+="${newline}%F{8}╰%f %B%(?.%F{green}.%F{red})❯%f%b ${marker_end}"
  RPROMPT=
}

_brisa_prompt_preexec() {
  _brisa_command_started=$EPOCHREALTIME
}

_brisa_prompt_precmd() {
  emulate -L zsh
  _brisa_duration=
  if [[ -n $_brisa_command_started ]]; then
    local -i elapsed=$(( EPOCHREALTIME - _brisa_command_started ))
    if (( elapsed >= 3600 )); then
      _brisa_duration="$(( elapsed / 3600 ))h$(( elapsed % 3600 / 60 ))m"
    elif (( elapsed >= 60 )); then
      _brisa_duration="$(( elapsed / 60 ))m$(( elapsed % 60 ))s"
    elif (( elapsed >= BRISA_SLOW_COMMAND_SECONDS )); then
      _brisa_duration="${elapsed}s"
    fi
  fi
  _brisa_command_started=
  _brisa_git_start
  _brisa_prompt_build
}

preexec_functions+=(_brisa_prompt_preexec)
precmd_functions+=(_brisa_prompt_precmd)
_brisa_prompt_precmd
