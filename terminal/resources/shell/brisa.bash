if [ -r /etc/profile ]; then . /etc/profile; fi
for _brisa_file in "$HOME/.bash_profile" "$HOME/.bash_login" "$HOME/.profile"; do
  if [ -r "$_brisa_file" ]; then
    . "$_brisa_file"
    break
  fi
done
unset _brisa_file

if [ -n "$BRISA_BIN" ]; then
  case ":$PATH:" in
    *":$BRISA_BIN:"*) ;;
    *) PATH="$PATH:$BRISA_BIN" ;;
  esac
fi

_brisa_started=
_brisa_at_prompt=0
_brisa_status=0

_brisa_preexec() {
  [ -n "$COMP_LINE" ] && return
  [ "$_brisa_at_prompt" = 1 ] || return
  if [ "$BASH_COMMAND" = '_brisa_status=$?' ]; then
    _brisa_at_prompt=0
    return
  fi
  _brisa_at_prompt=0
  _brisa_started=$SECONDS
  local text
  text=$(HISTTIMEFORMAT= builtin history 1)
  text=${text#"${text%%[![:space:]]*}"}
  text=${text#*[0-9] }
  text=${text#"${text%%[![:space:]]*}"}
  [ -n "$text" ] || text=$BASH_COMMAND
  case "$text" in
    *[[:cntrl:]]*) text=${text//[[:cntrl:]]/ } ;;
    *) builtin printf '\e]7770;command;%s\a' "${BRISA_TOKEN:+$BRISA_TOKEN;}${text:0:2000}" ;;
  esac
  builtin printf '\e]7770;start;%s\a\e]133;C\a' "${text:0:120}"
}

_brisa_precmd() {
  if [ -n "$_brisa_started" ]; then
    builtin printf '\e]133;D;%d\a\e]7770;end;%d;%d\a' "$_brisa_status" "$_brisa_status" "$((SECONDS - _brisa_started))"
    _brisa_started=
  fi
  local encoded=${PWD//%/%25}
  encoded=${encoded// /%20}
  builtin printf '\e]7;file://%s\a' "${encoded//[[:cntrl:]]/}"
  case "$PS1" in
    *'133;A'*) ;;
    *) PS1='\[\e]133;A\a\]'"$PS1"'\[\e]133;B\a\e]7770;prompt\a\]' ;;
  esac
  _brisa_at_prompt=1
}

for _brisa_sequence in '\e[25~' '\e[29~' '\e[31~' '\e[32~' '\e[33~'; do
  bind "\"$_brisa_sequence\": \"\"" 2>/dev/null
done
unset _brisa_sequence

PROMPT_COMMAND="_brisa_status=\$?${PROMPT_COMMAND:+; $PROMPT_COMMAND}; _brisa_precmd"
trap '_brisa_preexec' DEBUG
