if [ -r /etc/profile ]; then . /etc/profile; fi
_brisa_system_ps1=$PS1
_brisa_profile=
for _brisa_file in "$HOME/.bash_profile" "$HOME/.bash_login" "$HOME/.profile"; do
  if [ -r "$_brisa_file" ]; then
    _brisa_profile=$_brisa_file
    . "$_brisa_file"
    break
  fi
done
if [ -z "$_brisa_profile" ] && [ -r "$HOME/.bashrc" ]; then . "$HOME/.bashrc"; fi
unset _brisa_file _brisa_profile

_brisa_expand_aliases=
shopt -q expand_aliases && _brisa_expand_aliases=1
shopt -u expand_aliases

if [ -n "${BRISA_BIN-}" ]; then
  case ":$PATH:" in
    *":$BRISA_BIN:"*) ;;
    *) PATH="$PATH:$BRISA_BIN" ;;
  esac
fi

case ${BRISA_LANGUAGE:-${LC_ALL:-${LC_MESSAGES:-${LANG:-en}}}} in
  es*)
    _brisa_text_detached='HEAD suelto'
    _brisa_text_z_no_matches='z: sin coincidencias para:'
    _brisa_text_imgcat_usage='uso: imgcat archivo.png [más archivos]'
    _brisa_text_imgcat_unreadable='imgcat: no se puede leer'
    _brisa_text_cli_usage=$'brisa [carpeta]               nueva pestaña\nbrisa new-tab [carpeta]\nbrisa new-window [carpeta]\nbrisa split right|down [carpeta]\nbrisa run <comando...>        ejecuta en una pestaña nueva\nbrisa ssh <host>'
    _brisa_text_cli_control='brisa: caracteres de control no admitidos'
    _brisa_text_cli_outside='brisa: este comando solo funciona dentro de Brisa'
    ;;
  pt*)
    _brisa_text_detached='HEAD desanexado'
    _brisa_text_z_no_matches='z: nenhum resultado para:'
    _brisa_text_imgcat_usage='uso: imgcat arquivo.png [mais arquivos]'
    _brisa_text_imgcat_unreadable='imgcat: não foi possível ler'
    _brisa_text_cli_usage=$'brisa [pasta]                 nova aba\nbrisa new-tab [pasta]\nbrisa new-window [pasta]\nbrisa split right|down [pasta]\nbrisa run <comando...>        executa em uma nova aba\nbrisa ssh <host>'
    _brisa_text_cli_control='brisa: caracteres de controle não são suportados'
    _brisa_text_cli_outside='brisa: este comando só funciona dentro do Brisa'
    ;;
  fr*)
    _brisa_text_detached='HEAD détachée'
    _brisa_text_z_no_matches='z: aucun résultat pour :'
    _brisa_text_imgcat_usage='utilisation : imgcat fichier.png [autres fichiers]'
    _brisa_text_imgcat_unreadable='imgcat: impossible de lire'
    _brisa_text_cli_usage=$'brisa [dossier]               nouvel onglet\nbrisa new-tab [dossier]\nbrisa new-window [dossier]\nbrisa split right|down [dossier]\nbrisa run <commande...>       exécute dans un nouvel onglet\nbrisa ssh <host>'
    _brisa_text_cli_control='brisa: caractères de contrôle non pris en charge'
    _brisa_text_cli_outside='brisa: cette commande ne fonctionne que dans Brisa'
    ;;
  de*)
    _brisa_text_detached='losgelöster HEAD'
    _brisa_text_z_no_matches='z: keine Treffer für:'
    _brisa_text_imgcat_usage='Verwendung: imgcat datei.png [weitere Dateien]'
    _brisa_text_imgcat_unreadable='imgcat: nicht lesbar:'
    _brisa_text_cli_usage=$'brisa [Ordner]                neuer Tab\nbrisa new-tab [Ordner]\nbrisa new-window [Ordner]\nbrisa split right|down [Ordner]\nbrisa run <Befehl...>         führt in neuem Tab aus\nbrisa ssh <host>'
    _brisa_text_cli_control='brisa: Steuerzeichen werden nicht unterstützt'
    _brisa_text_cli_outside='brisa: Dieser Befehl funktioniert nur in Brisa'
    ;;
  it*)
    _brisa_text_detached='HEAD scollegato'
    _brisa_text_z_no_matches='z: nessuna corrispondenza per:'
    _brisa_text_imgcat_usage='uso: imgcat file.png [altri file]'
    _brisa_text_imgcat_unreadable='imgcat: impossibile leggere'
    _brisa_text_cli_usage=$'brisa [cartella]              nuovo pannello\nbrisa new-tab [cartella]\nbrisa new-window [cartella]\nbrisa split right|down [cartella]\nbrisa run <comando...>        esegue in un nuovo pannello\nbrisa ssh <host>'
    _brisa_text_cli_control='brisa: caratteri di controllo non supportati'
    _brisa_text_cli_outside='brisa: questo comando funziona solo dentro Brisa'
    ;;
  ja*)
    _brisa_text_detached='切り離されたHEAD'
    _brisa_text_z_no_matches='z: 一致する項目がありません:'
    _brisa_text_imgcat_usage='使い方: imgcat ファイル.png [ほかのファイル]'
    _brisa_text_imgcat_unreadable='imgcat: 読み取れません:'
    _brisa_text_cli_usage=$'brisa [フォルダ]              新規タブ\nbrisa new-tab [フォルダ]\nbrisa new-window [フォルダ]\nbrisa split right|down [フォルダ]\nbrisa run <コマンド...>       新規タブで実行\nbrisa ssh <host>'
    _brisa_text_cli_control='brisa: 制御文字はサポートされていません'
    _brisa_text_cli_outside='brisa: このコマンドはBrisa内でのみ使用できます'
    ;;
  zh-Hans*|zh_CN*|zh-CN*|zh_SG*|zh-SG*)
    _brisa_text_detached='分离头指针'
    _brisa_text_z_no_matches='z: 没有匹配项：'
    _brisa_text_imgcat_usage='用法：imgcat 文件.png [更多文件]'
    _brisa_text_imgcat_unreadable='imgcat: 无法读取'
    _brisa_text_cli_usage=$'brisa [文件夹]                新建标签页\nbrisa new-tab [文件夹]\nbrisa new-window [文件夹]\nbrisa split right|down [文件夹]\nbrisa run <命令...>           在新标签页中运行\nbrisa ssh <host>'
    _brisa_text_cli_control='brisa: 不支持控制字符'
    _brisa_text_cli_outside='brisa: 此命令仅在 Brisa 内可用'
    ;;
  ko*)
    _brisa_text_detached='분리된 HEAD'
    _brisa_text_z_no_matches='z: 일치 항목 없음:'
    _brisa_text_imgcat_usage='사용법: imgcat 파일.png [추가 파일]'
    _brisa_text_imgcat_unreadable='imgcat: 읽을 수 없음'
    _brisa_text_cli_usage=$'brisa [폴더]                  새로운 탭\nbrisa new-tab [폴더]\nbrisa new-window [폴더]\nbrisa split right|down [폴더]\nbrisa run <명령...>           새로운 탭에서 실행\nbrisa ssh <host>'
    _brisa_text_cli_control='brisa: 제어 문자는 지원되지 않습니다'
    _brisa_text_cli_outside='brisa: 이 명령은 Brisa 안에서만 작동합니다'
    ;;
  *)
    _brisa_text_detached='detached HEAD'
    _brisa_text_z_no_matches='z: no matches for:'
    _brisa_text_imgcat_usage='usage: imgcat file.png [more files]'
    _brisa_text_imgcat_unreadable='imgcat: cannot read'
    _brisa_text_cli_usage=$'brisa [folder]                new tab\nbrisa new-tab [folder]\nbrisa new-window [folder]\nbrisa split right|down [folder]\nbrisa run <command...>        runs in a new tab\nbrisa ssh <host>'
    _brisa_text_cli_control='brisa: control characters are not supported'
    _brisa_text_cli_outside='brisa: this command only works inside Brisa'
    ;;
esac

_brisa_windows=
case ${OSTYPE-} in msys*|cygwin*) _brisa_windows=1 ;; esac

_brisa_native() {
  REPLY=$1
  [ -n "$_brisa_windows" ] || return 0
  case $1 in
    /[A-Za-z]|/[A-Za-z]/*)
      local drive=${1:1:1}
      REPLY="${drive^}:${1:2}"
      [ -n "${1:2}" ] || REPLY+=/
      ;;
    *) REPLY=$(cygpath -m -- "$1" 2>/dev/null) || REPLY=$1 ;;
  esac
}

# The arguments as one command line that the shell splits back into the same words.
_brisa_quoted() {
  local word
  REPLY=
  for word in "$@"; do
    builtin printf -v word '%q' "$word"
    REPLY+=${REPLY:+ }$word
  done
}

_brisa_now() {
  if [ -n "${EPOCHSECONDS-}" ]; then
    REPLY=$EPOCHSECONDS
  elif (( BASH_VERSINFO[0] > 4 || (BASH_VERSINFO[0] == 4 && BASH_VERSINFO[1] >= 2) )); then
    builtin printf -v REPLY '%(%s)T' -1
  else
    REPLY=$(command date +%s)
  fi
}

_brisa_report_directory() {
  _brisa_native "$PWD"
  local encoded=${REPLY//%/%25}
  encoded=${encoded// /%20}
  encoded=${encoded//;/%3B}
  encoded=${encoded//$'\n'/%0A}
  case $encoded in /*) ;; *) encoded=/$encoded ;; esac
  builtin printf '\e]7;file://%s\a' "${encoded//[[:cntrl:]]/}"
}

_brisa_dirs_file=${BRISA_DIRS_FILE:-${XDG_DATA_HOME:-$HOME/.local/share}/brisa/dirs}
_brisa_last_directory=$PWD

_brisa_here() {
  _brisa_native "$PWD"
  [ -z "$_brisa_windows" ] || REPLY=${REPLY//\//\\}
}

_brisa_record_directory() {
  [ "$PWD" != "$_brisa_last_directory" ] || return 0
  _brisa_last_directory=$PWD
  case $PWD in "$HOME"|/) return 0 ;; esac
  _brisa_here
  local here=$REPLY
  case $here in *[[:cntrl:]\|]*|?:\\) return 0 ;; esac
  _brisa_now
  local now=$REPLY entry count stamp directory visits=1
  local -a lines=()
  if [ -r "$_brisa_dirs_file" ]; then
    while IFS= read -r entry || [ -n "$entry" ]; do
      case $entry in *'|'*'|'*) ;; *) continue ;; esac
      count=${entry%%|*}
      directory=${entry#*|}
      stamp=${directory%%|*}
      directory=${directory#*|}
      case $count in ''|*[!0-9]*) continue ;; esac
      case $stamp in ''|*[!0-9]*) continue ;; esac
      if [ "$directory" = "$here" ]; then
        visits=$((count + 1))
      else
        lines+=("$entry")
      fi
    done < "$_brisa_dirs_file"
  fi
  # The newest visit goes last, because the limit drops entries from the start.
  lines+=("$visits|$now|$here")
  local total=${#lines[@]}
  (( total <= 400 )) || lines=("${lines[@]:total-400}")
  command mkdir -p -- "${_brisa_dirs_file%[/\\]*}" 2>/dev/null
  local temporary="$_brisa_dirs_file.$$.tmp"
  builtin printf '%s\n' "${lines[@]}" >| "$temporary" 2>/dev/null && command mv -f -- "$temporary" "$_brisa_dirs_file" 2>/dev/null
}

_brisa_jump() {
  if [ $# -eq 0 ]; then
    builtin cd ~
    return
  fi
  if [ $# -eq 1 ] && [ -d "$1" ]; then
    builtin cd -- "$1"
    return
  fi
  local entry count stamp directory word best= best_score=0 score age matched last=${!#} restore= here now
  _brisa_here
  here=$REPLY
  _brisa_now
  now=$REPLY
  shopt -q nocasematch || { restore=1; shopt -s nocasematch; }
  if [ -r "$_brisa_dirs_file" ]; then
    while IFS= read -r entry || [ -n "$entry" ]; do
      case $entry in *'|'*'|'*) ;; *) continue ;; esac
      count=${entry%%|*}
      directory=${entry#*|}
      stamp=${directory%%|*}
      directory=${directory#*|}
      case $count in ''|*[!0-9]*) continue ;; esac
      case $stamp in ''|*[!0-9]*) continue ;; esac
      [ "$directory" != "$here" ] && [ -d "$directory" ] || continue
      matched=1
      for word in "$@"; do
        [[ $directory == *"$word"* ]] || { matched=; break; }
      done
      [ -n "$matched" ] || continue
      age=$(( now - stamp ))
      if (( age < 3600 )); then
        score=$(( count * 8 ))
      elif (( age < 86400 )); then
        score=$(( count * 4 ))
      elif (( age < 604800 )); then
        score=$(( count * 2 ))
      else
        score=$count
      fi
      [[ ${directory##*[/\\]} == *"$last"* ]] && score=$(( score * 2 ))
      if (( score > best_score )); then
        best_score=$score
        best=$directory
      fi
    done < "$_brisa_dirs_file"
  fi
  [ -z "$restore" ] || shopt -u nocasematch
  if [ -n "$best" ]; then
    builtin cd -- "$best"
  else
    builtin printf '%s %s\n' "$_brisa_text_z_no_matches" "$*" >&2
    return 1
  fi
}

_brisa_imgcat() {
  local file size
  if [ $# -eq 0 ]; then
    builtin printf '%s\n' "$_brisa_text_imgcat_usage" >&2
    return 1
  fi
  for file in "$@"; do
    if [ ! -r "$file" ] || [ -d "$file" ]; then
      builtin printf '%s %s\n' "$_brisa_text_imgcat_unreadable" "$file" >&2
      continue
    fi
    size=$(command wc -c < "$file")
    builtin printf '\e]1337;File=inline=1;preserveAspectRatio=1;size=%d:%s\a\n' \
      "${size//[!0-9]/}" "$(command base64 < "$file" | command tr -d '\n')"
  done
}

_brisa_cli() {
  local action=new-tab directory=$PWD command_text=
  case ${1-} in
    -h|--help|help)
      builtin printf '%s\n' "$_brisa_text_cli_usage"
      return 0
      ;;
    new-tab|new-window)
      action=$1
      [ -z "${2-}" ] || directory=$2
      ;;
    split)
      case ${2-} in
        right) action=split-right ;;
        down) action=split-down ;;
        *) builtin printf '%s\n' "$_brisa_text_cli_usage" >&2; return 64 ;;
      esac
      [ -z "${3-}" ] || directory=$3
      ;;
    run)
      shift
      [ $# -gt 0 ] || { builtin printf '%s\n' "$_brisa_text_cli_usage" >&2; return 64; }
      action=run
      command_text=$1
      [ $# -eq 1 ] || { _brisa_quoted "$@"; command_text=$REPLY; }
      ;;
    ssh)
      [ -n "${2-}" ] || { builtin printf '%s\n' "$_brisa_text_cli_usage" >&2; return 64; }
      action=run
      _brisa_quoted "$@"
      command_text=$REPLY
      ;;
    '') ;;
    *) directory=$1 ;;
  esac
  case $directory in /*|?:[\\/]*) ;; *) directory=$PWD/$directory ;; esac
  if [ -d "$directory" ]; then directory=$(builtin cd -- "$directory" && builtin pwd -P); fi
  _brisa_native "$directory"
  directory=$REPLY
  case $directory$command_text in
    *[[:cntrl:]]*) builtin printf '%s\n' "$_brisa_text_cli_control" >&2; return 65 ;;
  esac
  if [ -z "${BRISA_TOKEN-}" ]; then
    builtin printf '%s\n' "$_brisa_text_cli_outside" >&2
    return 69
  fi
  builtin printf '\e]7770;request;%s;%s;%s;%s\a' "$BRISA_TOKEN" "$action" \
    "$(builtin printf '%s' "$directory" | command base64 | command tr -d '\n')" \
    "$(builtin printf '%s' "$command_text" | command base64 | command tr -d '\n')" > /dev/tty
}

_brisa_git=
command -v git >/dev/null 2>&1 && _brisa_git=1
_brisa_git_branch=
_brisa_git_marks=

_brisa_git_parse() {
  _brisa_git_branch=
  _brisa_git_marks=
  case $1 in '## '*) ;; *) return 0 ;; esac
  local header=${1%%$'\n'*} branch marks= pattern
  header=${header#'## '}
  branch=${header#'No commits yet on '}
  branch=${branch%%...*}
  branch=${branch%% \[*}
  [ "$branch" != 'HEAD (no branch)' ] || branch=$_brisa_text_detached
  _brisa_git_branch=$branch
  pattern='ahead ([0-9]+)'
  [[ $header =~ $pattern ]] && marks+=" \[\e[37m\]↑${BASH_REMATCH[1]}\[\e[0m\]"
  pattern='behind ([0-9]+)'
  [[ $header =~ $pattern ]] && marks+=" \[\e[37m\]↓${BASH_REMATCH[1]}\[\e[0m\]"
  [[ $1 == *$'\n'[!\ ?]* ]] && marks+=' \[\e[34m\]+\[\e[0m\]'
  [[ $1 == *$'\n'[!?][!\ ]* ]] && marks+=' \[\e[33m\]●\[\e[0m\]'
  [[ $1 == *$'\n??'* ]] && marks+=' \[\e[90m\]?\[\e[0m\]'
  _brisa_git_marks=$marks
}

_brisa_git_status() {
  _brisa_git_branch=
  _brisa_git_marks=
  [ -n "$_brisa_git" ] || return 0
  if [ -z "${GIT_DIR-}" ]; then
    local directory=$PWD
    while [ ! -e "$directory/.git" ]; do
      [ -n "$directory" ] || return 0
      directory=${directory%/*}
    done
  fi
  local output filters scope key line
  local -a guard=(-c core.fsmonitor=false)
  filters=$(GIT_OPTIONAL_LOCKS=0 command git config --show-scope --name-only --get-regexp '^filter\..*\.(clean|process)$' 2>/dev/null) || (( $? <= 1 )) || return 0
  while IFS= read -r line; do
    [ -n "$line" ] || continue
    scope=${line%%$'\t'*}
    key=${line#*$'\t'}
    case $scope in local|worktree) ;; *) continue ;; esac
    case $key in *=*) return 0 ;; filter.*.clean|filter.*.process) ;; *) return 0 ;; esac
    guard+=(-c "$key=" -c "${key%.*}.required=false")
  done <<< "$filters"
  output=$(GIT_OPTIONAL_LOCKS=0 command git "${guard[@]}" status --porcelain=v1 --branch 2>/dev/null) || return 0
  _brisa_git_parse "$output"
}

_brisa_prompt_is_default() {
  [ "$PS1" != "$_brisa_system_ps1" ] || return 0
  case $PS1 in
    '\s-\v\$ '|'\h:\W \u\$ '|'[\u@\h \W]\$ '|'[\u@\h \W]\\$ ') return 0 ;;
    *'${debian_chroot:+($debian_chroot)}'*'\u@\h'*'\w'*'\$ ') return 0 ;;
  esac
  return 1
}

_brisa_prompt_framework_active() {
  declare -F starship_precmd >/dev/null && return 0
  declare -F _omp_hook >/dev/null && return 0
  case "${PROMPT_COMMAND[*]-}" in
    *starship*|*_omp_*|*oh-my-posh*) return 0 ;;
  esac
  return 1
}

_brisa_prompt=
case ${BRISA_PROMPT-} in
  0) ;;
  1) _brisa_prompt=1 ;;
  *) _brisa_prompt_framework_active || ! _brisa_prompt_is_default || _brisa_prompt=1 ;;
esac
_brisa_prompt_parent=
_brisa_prompt_folder=
_brisa_environment=
_brisa_duration=

_brisa_prompt_value() {
  if shopt -q promptvars; then
    REPLY="\${$1}"
  else
    REPLY=${!1}
    REPLY=${REPLY//\\/\\\\}
  fi
}

_brisa_python_environment() {
  local name=${CONDA_PROMPT_MODIFIER-}
  [ -z "${VIRTUAL_ENV-}" ] || name=${VIRTUAL_ENV_PROMPT:-${VIRTUAL_ENV##*[\\/]}}
  [ -z "${VIRTUAL_ENV_DISABLE_PROMPT-}" ] || name=${CONDA_PROMPT_MODIFIER-}
  name=${name//[[:cntrl:]]/}
  name=${name#"${name%%[! (]*}"}
  _brisa_environment=${name%"${name##*[! )]}"}
}

_brisa_prompt_build() {
  local location=${PWD//[[:cntrl:]]/}
  case $location in
    "$HOME") location='~' ;;
    "$HOME"/*) location="~${location#"$HOME"}" ;;
  esac
  _brisa_prompt_parent=
  _brisa_prompt_folder=$location
  case $location in
    */?*)
      _brisa_prompt_parent=${location%/*}/
      _brisa_prompt_folder=${location##*/}
      ;;
  esac
  _brisa_git_status
  local gray='\[\e[90m\]' reset='\[\e[0m\]' arrow='\[\e[1;32m\]' divider prompt
  divider=" ${gray}│$reset "
  [ "$1" = 0 ] || arrow='\[\e[1;31m\]'
  _brisa_prompt_value _brisa_prompt_parent
  prompt="\[\e]133;A\a\]${gray}╭$reset $gray$REPLY$reset"
  _brisa_prompt_value _brisa_prompt_folder
  prompt+="\[\e[1;36m\]$REPLY$reset"
  if [ -n "$_brisa_git_branch" ]; then
    _brisa_prompt_value _brisa_git_branch
    prompt+="$divider\[\e[32m\]$REPLY$reset$_brisa_git_marks"
  fi
  _brisa_python_environment
  if [ -n "$_brisa_environment" ]; then
    _brisa_prompt_value _brisa_environment
    prompt+="$divider\[\e[35m\]$REPLY$reset"
  fi
  [ -z "$_brisa_duration" ] || prompt+="$divider$gray$_brisa_duration$reset"
  PS1="$prompt\n\[\e]133;P\a\]${gray}╰$reset ${arrow}❯$reset \[\e]133;B\a\e]7770;prompt${BRISA_TOKEN:+;$BRISA_TOKEN}\a\]"
}

_brisa_mark_prompt() {
  case $PS1 in *'133;A'*) return 0 ;; esac
  local prompt=$PS1 escaped literal at=0
  escaped=${prompt%'\n'*}
  [ "$escaped" = "$prompt" ] || at=$(( ${#escaped} + 2 ))
  literal=${prompt%$'\n'*}
  if [ "$literal" != "$prompt" ] && (( ${#literal} + 1 > at )); then at=$(( ${#literal} + 1 )); fi
  (( at == 0 )) || prompt="${prompt:0:at}\[\e]133;P\a\]${prompt:at}"
  PS1="\[\e]133;A\a\]$prompt\[\e]133;B\a\e]7770;prompt${BRISA_TOKEN:+;$BRISA_TOKEN}\a\]"
}

_brisa_started=
_brisa_started_real=
_brisa_at_prompt=0
_brisa_status=0
_brisa_histcmd=
_brisa_history_entry=
_brisa_history_entry_known=

_brisa_history_skips_duplicates() {
  case :${HISTCONTROL-}: in
    *:ignoredups:*|*:ignoreboth:*|*:erasedups:*) return 0 ;;
  esac
  return 1
}

_brisa_history_repeats() {
  [ -n "$1" ] && [ -n "$2" ] && _brisa_history_skips_duplicates || return 1
  local rest=${1#"$2"}
  [ "$rest" != "$1" ] || return 1
  rest=${rest#"${rest%%[![:space:]]*}"}
  case $rest in
    ''|[\;\|\&]*) return 0 ;;
  esac
  return 1
}

_brisa_command_started() {
  _brisa_at_prompt=0
  _brisa_started=$SECONDS
  _brisa_started_real=${EPOCHREALTIME-}
  local text= remembered=1
  if (( BASH_VERSINFO[0] < 5 )); then
    text=$(HISTTIMEFORMAT= builtin history 1)
    if [ "$text" = "$_brisa_history_entry" ]; then
      remembered=
    else
      _brisa_history_entry=$text
    fi
  elif [ "${HISTCMD-}" = "$_brisa_histcmd" ]; then
    text=$(HISTTIMEFORMAT= builtin history 1)
  else
    remembered=
    ! _brisa_history_skips_duplicates || text=$(HISTTIMEFORMAT= builtin history 1)
  fi
  text=${text#"${text%%[![:space:]]*}"}
  text=${text#"${text%%[!0-9]*}"}
  text=${text:2}
  [ -n "$remembered" ] || _brisa_history_repeats "$text" "$BASH_COMMAND" || text=
  case $text in
    ''|*[[:cntrl:]]*) ;;
    *) (( ${#text} > 2000 )) || builtin printf '\e]7770;command;%s\a' "${BRISA_TOKEN:+$BRISA_TOKEN;}$text" ;;
  esac
  [ -n "$text" ] || text=$BASH_COMMAND
  text=${text//[[:cntrl:]]/ }
  builtin printf '\e]7770;start;%s\a\e]133;C\a' "${text:0:120}"
}

_brisa_save_status() {
  _brisa_status=$?
  return "$_brisa_status"
}

_brisa_debug() {
  if [ "$_brisa_at_prompt" = 1 ] && [ -z "${COMP_LINE-}" ] && [ -z "${READLINE_LINE+set}" ]; then
    if [ "$BASH_COMMAND" = '_brisa_save_status' ]; then
      _brisa_at_prompt=0
    else
      _brisa_command_started
    fi
  fi
  return "$1"
}

_brisa_duration_since() {
  local elapsed=$(( SECONDS - _brisa_started )) slow=${BRISA_SLOW_COMMAND_SECONDS:-2}
  case $slow in ''|*[!0-9]*) slow=2 ;; esac
  if [ -n "$_brisa_started_real" ] && [ -n "${EPOCHREALTIME-}" ]; then
    local start=${_brisa_started_real//[.,]/} end=${EPOCHREALTIME//[.,]/}
    elapsed=$(( (end - start) / 1000000 ))
  fi
  _brisa_duration=
  if (( elapsed >= 3600 )); then
    _brisa_duration="$(( elapsed / 3600 ))h$(( elapsed % 3600 / 60 ))m"
  elif (( elapsed >= 60 )); then
    _brisa_duration="$(( elapsed / 60 ))m$(( elapsed % 60 ))s"
  elif (( elapsed >= slow )); then
    _brisa_duration="${elapsed}s"
  fi
}

_brisa_precmd() {
  local status=$_brisa_status
  _brisa_duration=
  if [ -n "$_brisa_started" ]; then
    builtin printf '\e]133;D;%d\a\e]7770;end;%s;%d;%d\a' "$status" "${BRISA_TOKEN-}" "$status" "$(( SECONDS - _brisa_started ))"
    _brisa_duration_since
    _brisa_started=
  fi
  _brisa_report_directory
  _brisa_record_directory
  if [ -n "$_brisa_prompt" ]; then
    _brisa_prompt_build "$status"
  else
    _brisa_mark_prompt
  fi
  [ -z "$_brisa_editor" ] || _brisa_announce_editor
  _brisa_histcmd=${HISTCMD-}
  if [ -z "$_brisa_history_entry_known" ] && (( BASH_VERSINFO[0] < 5 )); then
    _brisa_history_entry=$(HISTTIMEFORMAT= builtin history 1)
    _brisa_history_entry_known=1
  fi
  _brisa_at_prompt=1
}

_brisa_editor=
if (( BASH_VERSINFO[0] >= 4 )) && [ -n "${BRISA_TOKEN-}" ] && [ -z "${BLE_VERSION-}" ] && { shopt -oq emacs || shopt -oq vi; }; then
  _brisa_editor=1
fi
_brisa_history_source=
_brisa_history_field=

_brisa_announce_editor() {
  if [ "${HISTFILE-}" != "$_brisa_history_source" ]; then
    _brisa_history_source=${HISTFILE-}
    _brisa_history_field=
    if [ -n "$_brisa_history_source" ]; then
      _brisa_native "$_brisa_history_source"
      local field=${REPLY//%/%25}
      field=${field//;/%3B}
      _brisa_history_field=${field//[[:cntrl:]]/}
    fi
  fi
  builtin printf '\e]7770;editor;%s;bash;suggest;%s\a' "$BRISA_TOKEN" "$_brisa_history_field"
}

_brisa_read_field() {
  REPLY=
  IFS= builtin read -r -s -d ';' -n 9 -t 1 REPLY || return 1
  [[ $REPLY =~ ^[-0-9a-z]{1,8}$ ]]
}

_brisa_ignore_answer() {
  _brisa_read_field
  return 0
}

_brisa_menu_encode() {
  REPLY=${1//%/%25}
  REPLY=${REPLY//;/%3B}
  REPLY=${REPLY//[[:cntrl:]]/ }
  local LC_ALL=C
  case $REPLY in *[![:print:]]*) ;; *) return 0 ;; esac
  local readable=$REPLY character code
  local -i index value
  REPLY=
  for (( index = 0; index < ${#readable}; index++ )); do
    character=${readable:index:1}
    case $character in
      [[:print:]]) REPLY+=$character ;;
      *)
        builtin printf -v value '%d' "'$character"
        (( value >= 0 )) || value+=256
        builtin printf -v code '%%%02X' "$value"
        REPLY+=$code
        ;;
    esac
  done
}

_brisa_menu_publish() {
  local token=$1 item items=
  shift
  for item in "$@"; do
    _brisa_menu_encode "$item"
    items+=";$REPLY"
  done
  builtin printf '\e]7770;menu;%s%s\a' "$token" "$items"
}

_brisa_menu_choice=
_brisa_menu_drill=

_brisa_menu_await() {
  local reply answer
  IFS= builtin read -r -s -d ';' -n 24 -t 600 reply || return 1
  [[ $reply == *$'\e[7775~'* ]] || return 1
  answer=${reply##*\~}
  _brisa_menu_drill=
  case $answer in d*) _brisa_menu_drill=1; answer=${answer#d} ;; esac
  [[ $answer =~ ^[0-9]{1,6}$ ]] || return 1
  (( 10#$answer < $1 )) || return 1
  _brisa_menu_choice=$(( 10#$answer ))
}

_brisa_words=()
_brisa_starts=()
_brisa_cword=0
_brisa_word_start=0
_brisa_current=
_brisa_menu_words=()
_brisa_menu_kinds=()
_brisa_menu_options=' '

_brisa_split_line() {
  local line=${READLINE_LINE:0:READLINE_POINT} all_breaks=${COMP_WORDBREAKS-$' \t\n"\'><=;|&(:'}
  local breaks= character index quote= raw= plain= start=0 length
  for (( index = 0; index < ${#all_breaks}; index++ )); do
    character=${all_breaks:index:1}
    case $character in '"'|"'"|' '|$'\t'|$'\n') ;; *) breaks+=$character ;; esac
  done
  _brisa_words=()
  _brisa_starts=()
  length=${#line}
  for (( index = 0; index < length; index++ )); do
    character=${line:index:1}
    if [ "$quote" = "'" ]; then
      raw+=$character
      if [ "$character" = "'" ]; then quote=; else plain+=$character; fi
      continue
    fi
    if [ "$character" = '\' ]; then
      raw+=$character
      if (( index + 1 < length )); then
        index=$(( index + 1 ))
        character=${line:index:1}
        raw+=$character
        plain+=$character
      fi
      continue
    fi
    if [ "$quote" = '"' ]; then
      raw+=$character
      if [ "$character" = '"' ]; then quote=; else plain+=$character; fi
      continue
    fi
    case $character in
      "'"|'"')
        quote=$character
        raw+=$character
        ;;
      ' '|$'\t'|$'\n')
        if [ -n "$raw" ]; then
          _brisa_words+=("$raw")
          _brisa_starts+=("$start")
        fi
        raw= plain= start=$(( index + 1 ))
        ;;
      *)
        if [ -n "$breaks" ] && [[ $breaks == *"$character"* ]]; then
          if [ -n "$raw" ]; then
            _brisa_words+=("$raw")
            _brisa_starts+=("$start")
          fi
          start=$index
          raw=$character
          while (( index + 1 < length )) && [[ $breaks == *"${line:index+1:1}"* ]]; do
            index=$(( index + 1 ))
            raw+=${line:index:1}
          done
          _brisa_words+=("$raw")
          _brisa_starts+=("$start")
          raw= plain= start=$(( index + 1 ))
        else
          raw+=$character
          plain+=$character
        fi
        ;;
    esac
  done
  _brisa_cword=${#_brisa_words[@]}
  _brisa_words+=("$raw")
  _brisa_starts+=("$start")
  _brisa_word_start=$start
  _brisa_current=$plain
}

_brisa_add() {
  local hint=$1 word kind path
  shift
  for word in "$@"; do
    (( ${#_brisa_menu_words[@]} < 400 )) || return 0
    [ -n "$word" ] || continue
    case $hint in
      f)
        path=$word
        case $path in '~/'*|'~') path=$HOME${path#\~} ;; esac
        if [ -d "$path" ]; then kind=d; else kind=f; fi
        ;;
      d) kind=d ;;
      *) case $word in -*) kind=o ;; *) kind=c ;; esac ;;
    esac
    _brisa_menu_words+=("$word")
    _brisa_menu_kinds+=("$kind")
  done
}

_brisa_sorted() {
  local -a found=()
  if [[ $_brisa_menu_options == *' nosort '* ]]; then
    mapfile -t found
  else
    mapfile -t found < <(command sort -u)
  fi
  (( ${#found[@]} == 0 )) || _brisa_add "$1" "${found[@]}"
}

_brisa_compopt() {
  while (( $# )); do
    case $1 in
      -o)
        [ $# -ge 2 ] || break
        _brisa_menu_options+="$2 "
        shift 2
        ;;
      +o)
        [ $# -ge 2 ] || break
        _brisa_menu_options=${_brisa_menu_options// $2 / }
        shift 2
        ;;
      *) shift ;;
    esac
  done
  return 0
}

_brisa_spec_complete() {
  local first=$1 command_name=${_brisa_words[$1]} attempt spec_text function= generator= index count status
  local current=$_brisa_current previous=${_brisa_words[_brisa_cword - 1]}
  local -a spec arguments COMPREPLY
  for attempt in 1 2 3; do
    spec_text=$(complete -p -- "$command_name" 2>/dev/null) ||
      spec_text=$(complete -p -- "${command_name##*/}" 2>/dev/null) ||
      spec_text=$(complete -p -D 2>/dev/null) || return 1
    eval "spec=($spec_text)" 2>/dev/null || return 1
    function= generator= arguments=()
    _brisa_menu_options=' '
    count=${#spec[@]}
    index=1
    while (( index < count )); do
      case ${spec[index]} in
        -F) function=${spec[index + 1]}; index=$(( index + 2 )) ;;
        -C) generator=${spec[index + 1]}; index=$(( index + 2 )) ;;
        -o) _brisa_menu_options+="${spec[index + 1]} "; index=$(( index + 2 )) ;;
        -A|-G|-W|-X|-P|-S) arguments+=("${spec[index]}" "${spec[index + 1]}"); index=$(( index + 2 )) ;;
        -D|-E|-I) index=$(( index + 1 )) ;;
        -*) arguments+=("${spec[index]}"); index=$(( index + 1 )) ;;
        *) index=$(( index + 1 )) ;;
      esac
    done
    [ -n "$function" ] || break
    local COMP_LINE=${READLINE_LINE:${_brisa_starts[first]}} COMP_POINT=$(( READLINE_POINT - ${_brisa_starts[first]} ))
    local COMP_CWORD=$(( _brisa_cword - first )) COMP_TYPE=9 COMP_KEY=9
    local -a COMP_WORDS=("${_brisa_words[@]:first}")
    COMPREPLY=()
    compopt() { _brisa_compopt "$@"; }
    "$function" "$command_name" "$current" "$previous" </dev/null >/dev/null 2>&1
    status=$?
    unset -f compopt
    (( status == 124 )) || break
  done
  local hint=c
  [[ $_brisa_menu_options != *' filenames '* ]] || hint=f
  if [ -n "$function" ] && (( ${#COMPREPLY[@]} )); then
    _brisa_sorted "$hint" < <(builtin printf '%s\n' "${COMPREPLY[@]}")
  fi
  if [ -n "$generator" ]; then
    _brisa_sorted "$hint" < <(export COMP_LINE=$READLINE_LINE COMP_POINT=$READLINE_POINT; eval "$generator \"\$command_name\" \"\$current\" \"\$previous\"" 2>/dev/null)
  fi
  if (( ${#arguments[@]} )); then
    _brisa_sorted "$hint" < <(compgen "${arguments[@]}" -- "$current" 2>/dev/null)
  fi
  [[ $_brisa_menu_options != *' plusdirs '* ]] || _brisa_sorted d < <(compgen -d -- "$current" 2>/dev/null)
  (( ${#_brisa_menu_words[@]} == 0 )) || return 0
  if [[ $_brisa_menu_options == *' dirnames '* ]]; then
    _brisa_sorted d < <(compgen -d -- "$current" 2>/dev/null)
  elif [[ $_brisa_menu_options == *' default '* || $_brisa_menu_options == *' bashdefault '* ]]; then
    _brisa_menu_options+='filenames '
    _brisa_sorted f < <(compgen -f -- "$current" 2>/dev/null)
  fi
  return 0
}

_brisa_collect() {
  _brisa_menu_words=()
  _brisa_menu_kinds=()
  _brisa_menu_options=' '
  _brisa_split_line
  local current=$_brisa_current first=0 index
  for (( index = 0; index < _brisa_cword; index++ )); do
    case ${_brisa_words[index]} in
      ';'|'|'|'||'|'&'|'&&'|'('|'|&'|'(('|'$(') first=$(( index + 1 )) ;;
    esac
  done
  while (( first + 2 <= _brisa_cword )) && [[ ${_brisa_words[first]} =~ ^[A-Za-z_][A-Za-z_0-9]*$ ]] && [ "${_brisa_words[first + 1]}" = '=' ]; do
    first=$(( first + 3 ))
  done
  case $current in
    '$'*)
      _brisa_menu_options=' nospace '
      _brisa_sorted c < <(compgen -v -- "${current#\$}" 2>/dev/null | command sed 's/^/$/')
      return 0
      ;;
  esac
  if (( _brisa_cword == first )); then
    if [[ $current == */* ]]; then
      _brisa_menu_options=' filenames '
      _brisa_sorted f < <(compgen -f -- "$current" 2>/dev/null)
    elif [ -n "$current" ] || ! shopt -q no_empty_cmd_completion; then
      _brisa_sorted c < <(compgen -c -- "$current" 2>/dev/null)
      _brisa_menu_options=' filenames '
      _brisa_sorted d < <(compgen -d -- "$current" 2>/dev/null)
    fi
    return 0
  fi
  if (( first < _brisa_cword )) && _brisa_spec_complete "$first"; then
    return 0
  fi
  _brisa_menu_options=' filenames '
  _brisa_sorted f < <(compgen -f -- "$current" 2>/dev/null)
}

_brisa_quote() {
  local word=$1 head=
  if [[ $_brisa_menu_options == *' noquote '* ]]; then
    REPLY=$word
    return
  fi
  case $word in '~'*) head=${word%%/*}; word=${word:${#head}} ;; esac
  [ -z "$word" ] || builtin printf -v word '%q' "$word"
  REPLY=$head$word
}

_brisa_replace() {
  READLINE_LINE=${READLINE_LINE:0:_brisa_word_start}$1${READLINE_LINE:READLINE_POINT}
  READLINE_POINT=$(( _brisa_word_start + ${#1} ))
}

_brisa_insert() {
  local word=${_brisa_menu_words[$1]} kind=${_brisa_menu_kinds[$1]} suffix=' '
  case $kind in
    d|f) _brisa_quote "$word"; word=$REPLY ;;
  esac
  if [ "$kind" = d ]; then
    word=${word%/}/
    suffix=
  fi
  [[ $_brisa_menu_options != *' nospace '* ]] || suffix=
  _brisa_replace "$word$suffix"
}

_brisa_common_prefix() {
  local common=${_brisa_menu_words[0]} word
  for word in "${_brisa_menu_words[@]}"; do
    while [ -n "$common" ] && [ "${word:0:${#common}}" != "$common" ]; do
      common=${common:0:${#common}-1}
    done
  done
  REPLY=$common
}

_brisa_complete_menu() {
  builtin bind '"\e[7791~": ""'
  _brisa_read_field || return 0
  local token=$REPLY drilled= count index word kind fallback
  local -a labels
  while :; do
    _brisa_collect
    count=${#_brisa_menu_words[@]}
    if (( count == 0 )); then
      if [ -z "$drilled" ]; then
        fallback=$(builtin bind -p 2>/dev/null | command grep -m 1 '^"\\C-i": ')
        fallback=${fallback#*: }
        case $fallback in ''|*[!a-z-]*) fallback=complete ;; esac
        builtin bind "\"\\e[7791~\": $fallback"
      fi
      return 0
    fi
    if (( count == 1 )); then
      _brisa_insert 0
      return 0
    fi
    _brisa_common_prefix
    if [ -z "$drilled" ] && (( ${#REPLY} > ${#_brisa_current} )); then
      word=$REPLY
      if [[ $_brisa_menu_options == *' filenames '* ]]; then
        _brisa_quote "$word"
        word=$REPLY
      fi
      _brisa_replace "$word"
      return 0
    fi
    labels=()
    for (( index = 0; index < count; index++ )); do
      word=${_brisa_menu_words[index]}
      kind=${_brisa_menu_kinds[index]}
      case $kind in
        d) word=${word%/}; word="${word##*/}/" ;;
        f) word=${word##*/} ;;
      esac
      [ "$word" != / ] || word=${_brisa_menu_words[index]}
      labels+=("$kind${word:0:240}")
    done
    _brisa_menu_publish "$token" "${labels[@]}"
    _brisa_menu_await "$count" || return 0
    if [ -n "$_brisa_menu_drill" ] && [ "${_brisa_menu_kinds[_brisa_menu_choice]}" = d ]; then
      _brisa_insert "$_brisa_menu_choice"
      drilled=1
      continue
    fi
    _brisa_insert "$_brisa_menu_choice"
    return 0
  done
}

_brisa_history_menu() {
  _brisa_read_field || return 0
  local token=$REPLY line entry word matched restore= index pattern='^ *[0-9]+[* ] (.*)$'
  local -a lines=() entries=() kept=() labels=() words=()
  local -A seen=()
  builtin read -r -a words <<< "$READLINE_LINE"
  mapfile -t lines < <(HISTTIMEFORMAT= builtin history 5000)
  for line in ${lines[@]+"${lines[@]}"}; do
    if [[ $line =~ $pattern ]]; then
      entries+=("${BASH_REMATCH[1]}")
    elif (( ${#entries[@]} )); then
      entries[${#entries[@]} - 1]+=$'\n'$line
    fi
  done
  shopt -q nocasematch || { restore=1; shopt -s nocasematch; }
  for (( index = ${#entries[@]} - 1; index >= 0 && ${#kept[@]} < 400; index-- )); do
    entry=${entries[index]}
    [[ $entry == *[![:space:]]* ]] || continue
    [ -z "${seen["x$entry"]+set}" ] || continue
    seen["x$entry"]=1
    matched=1
    for word in ${words[@]+"${words[@]}"}; do
      [[ $entry == *"$word"* ]] || { matched=; break; }
    done
    [ -n "$matched" ] || continue
    kept+=("$entry")
    labels+=("c${entry//$'\n'/ ↵ }")
  done
  [ -z "$restore" ] || shopt -u nocasematch
  _brisa_menu_publish "$token" ${labels[@]+"${labels[@]}"}
  _brisa_menu_await "${#kept[@]}" || return 0
  READLINE_LINE=${kept[_brisa_menu_choice]}
  READLINE_POINT=${#READLINE_LINE}
}

_brisa_cell_starts=()
_brisa_cell_ends=()

_brisa_char_width() {
  local code
  builtin printf -v code '%d' "'$1" 2>/dev/null
  if (( code < 32 || code == 127 )); then
    REPLY=2
  elif (( code < 0x300 )); then
    REPLY=1
  elif (( (code >= 0x300 && code <= 0x36f) || (code >= 0x1ab0 && code <= 0x1aff) || (code >= 0x1dc0 && code <= 0x1dff) ||
          (code >= 0x20d0 && code <= 0x20ff) || (code >= 0xfe20 && code <= 0xfe2f) || code == 0x200b || code == 0x200d )); then
    REPLY=0
  elif (( (code >= 0x1100 && code <= 0x115f) || (code >= 0x2e80 && code <= 0xa4cf && code != 0x303f) ||
          (code >= 0xac00 && code <= 0xd7a3) || (code >= 0xf900 && code <= 0xfaff) || (code >= 0xfe30 && code <= 0xfe4f) ||
          (code >= 0xff00 && code <= 0xff60) || (code >= 0xffe0 && code <= 0xffe6) || (code >= 0x1f300 && code <= 0x1f64f) ||
          (code >= 0x1f900 && code <= 0x1f9ff) || (code >= 0x20000 && code <= 0x3fffd) )); then
    REPLY=2
  else
    REPLY=1
  fi
}

_brisa_layout_input() {
  local column=$1 width=$2 row=0 index character character_width start length=${#READLINE_LINE}
  (( column < width )) || column=0
  _brisa_cell_starts=()
  _brisa_cell_ends=()
  for (( index = 0; index < length; index++ )); do
    character=${READLINE_LINE:index:1}
    case $character in
      $'\n') character_width=$(( width - column )) ;;
      $'\t') character_width=$(( 8 - column % 8 )) ;;
      *) _brisa_char_width "$character"; character_width=$REPLY ;;
    esac
    if (( character_width == 0 && index > 0 )); then
      _brisa_cell_starts[index]=${_brisa_cell_starts[index - 1]}
      _brisa_cell_ends[index]=${_brisa_cell_ends[index - 1]}
      continue
    fi
    if [ "$character" != $'\n' ] && (( column + character_width > width )); then
      if [ "$character" = $'\t' ]; then
        character_width=$(( width - column ))
      else
        row=$(( row + 1 ))
        column=0
      fi
    fi
    start=$(( row * width + column ))
    _brisa_cell_starts[index]=$start
    _brisa_cell_ends[index]=$(( start + (character_width > 0 ? character_width : 1) ))
    if [ "$character" = $'\n' ]; then
      row=$(( row + 1 ))
      column=0
    else
      column=$(( column + character_width ))
      if (( column >= width )); then
        row=$(( row + 1 ))
        column=0
      fi
    fi
  done
}

_brisa_offset_before() {
  local index length=${#READLINE_LINE}
  for (( index = 0; index < length; index++ )); do
    if (( _brisa_cell_ends[index] > $1 )); then
      REPLY=$index
      return
    fi
  done
  REPLY=$length
}

_brisa_offset_after() {
  local index
  for (( index = ${#READLINE_LINE} - 1; index >= 0; index-- )); do
    if (( _brisa_cell_starts[index] <= $1 )); then
      REPLY=$(( index + 1 ))
      return
    fi
  done
  REPLY=0
}

_brisa_select() {
  READLINE_MARK=$1
  READLINE_POINT=$2
}

_brisa_mouse_edit() {
  local mode
  local -a fields=()
  _brisa_read_field || return 0
  mode=$REPLY
  while (( ${#fields[@]} < 5 )); do
    _brisa_read_field && [[ $REPLY =~ ^-?[0-9]+$ ]] || return 0
    fields+=("$REPLY")
  done
  if (( ${#READLINE_LINE} <= 4000 )); then
    local width=${COLUMNS:-80}
    (( width > 0 )) || width=80
    local input_start=${fields[0]} anchor_row=${fields[1]} target_row=${fields[3]}
    (( input_start < width )) || input_start=0
    _brisa_layout_input "$input_start" "$width"
    local anchor=$(( anchor_row * width + fields[2] )) target=$(( target_row * width + fields[4] )) low high first last
    if (( anchor_row == 0 && anchor < input_start )); then anchor=$input_start; fi
    if (( target_row == 0 && target < input_start )); then target=$input_start; fi
    case $mode in
      p)
        if (( target_row >= 0 )); then
          _brisa_offset_before "$target"
          READLINE_POINT=$REPLY
        fi
        ;;
      r)
        if (( anchor_row >= 0 && target_row >= 0 )); then
          low=$(( anchor < target ? anchor : target ))
          high=$(( anchor < target ? target : anchor ))
          _brisa_offset_before "$low"
          first=$REPLY
          _brisa_offset_after $(( high - 1 ))
          last=$REPLY
          if (( first >= last )); then
            READLINE_POINT=$first
          elif (( target < anchor )); then
            _brisa_select "$last" "$first"
          else
            _brisa_select "$first" "$last"
          fi
        fi
        ;;
      l)
        if (( target_row >= 0 )); then
          _brisa_offset_before "$target"
          local before=${READLINE_LINE:0:REPLY} after=${READLINE_LINE:REPLY}
          before=${before##*$'\n'}
          after=${after%%$'\n'*}
          _brisa_select $(( REPLY - ${#before} )) $(( REPLY + ${#after} ))
        fi
        ;;
      e)
        if (( target_row >= 0 )); then
          _brisa_offset_before "$target"
          (( REPLY == READLINE_POINT )) || _brisa_select "$READLINE_POINT" "$REPLY"
        fi
        ;;
    esac
  fi
  builtin printf '\e]7770;region;0\a'
}

type z >/dev/null 2>&1 || z() { _brisa_jump "$@"; }
type imgcat >/dev/null 2>&1 || imgcat() { _brisa_imgcat "$@"; }
[ -x /bin/zsh ] || brisa() { _brisa_cli "$@"; }

if shopt -oq emacs || shopt -oq vi; then
  for _brisa_sequence in '\e[25~' '\e[29~' '\e[31~' '\e[32~' '\e[33~'; do
    bind "\"$_brisa_sequence\": \"\"" 2>/dev/null
  done
  bind -m emacs '"\e[7777~": kill-whole-line' 2>/dev/null
  bind -m vi-insert '"\e[7777~": kill-whole-line' 2>/dev/null
  bind -m vi-command '"\e[7778~": kill-whole-line' 2>/dev/null
  bind -m vi-command '"\e[7777~": "\e[7778~i"' 2>/dev/null
  if [ -n "$_brisa_editor" ]; then
    for _brisa_keymap in emacs vi-insert vi-command; do
      bind -m "$_brisa_keymap" -x '"\e[7790~": _brisa_complete_menu'
      bind -m "$_brisa_keymap" '"\e[7791~": ""'
      bind -m "$_brisa_keymap" '"\e[7774~": "\e[7790~\e[7791~"'
      bind -m "$_brisa_keymap" -x '"\e[7775~": _brisa_ignore_answer'
      bind -m "$_brisa_keymap" -x '"\e[7773~": _brisa_mouse_edit'
      bind -m "$_brisa_keymap" -x '"\e[7776~": _brisa_history_menu'
    done
  fi
  unset _brisa_sequence _brisa_keymap
fi

if [ -n "${bash_preexec_imported-}${__bp_imported-}" ]; then
  _brisa_preexec_function() {
    [ -z "${READLINE_LINE+set}" ] || return 0
    _brisa_command_started
  }
  _brisa_precmd_function() {
    _brisa_status=$?
    _brisa_precmd
  }
  preexec_functions+=(_brisa_preexec_function)
  precmd_functions+=(_brisa_precmd_function)
else
  _brisa_newline=$'\n'
  case $(declare -p PROMPT_COMMAND 2>/dev/null) in
    'declare -a'*) PROMPT_COMMAND=('_brisa_save_status && :' "${PROMPT_COMMAND[@]}" '_brisa_precmd') ;;
    *) PROMPT_COMMAND="_brisa_save_status && :${PROMPT_COMMAND:+$_brisa_newline$PROMPT_COMMAND}${_brisa_newline}_brisa_precmd" ;;
  esac
  unset _brisa_newline
  _brisa_trap=$(trap -p DEBUG)
  _brisa_trap=${_brisa_trap#'trap -- '}
  _brisa_trap=${_brisa_trap%' DEBUG'}
  [ -z "$_brisa_trap" ] || eval "_brisa_trap=$_brisa_trap"
  case $_brisa_trap in
    *_brisa_debug*) ;;
    '') trap '_brisa_debug "$?" "$_" || : "$_"' DEBUG ;;
    *) trap -- '_brisa_debug "$?" "$_" && : "$_"'$'\n'"$_brisa_trap" DEBUG ;;
  esac
  unset _brisa_trap
fi

[ -z "$_brisa_expand_aliases" ] || shopt -s expand_aliases
unset _brisa_expand_aliases
