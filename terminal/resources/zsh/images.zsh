imgcat() {
  emulate -L zsh
  local file
  if (( $# == 0 )); then
    print -u2 -r -- $_brisa_messages[imgcat_usage]
    return 1
  fi
  for file in "$@"; do
    if [[ ! -r $file ]]; then
      print -u2 -r -- "$_brisa_messages[imgcat_unreadable] $file"
      continue
    fi
    local -i size=$(wc -c < $file)
    builtin printf '\e]1337;File=inline=1;preserveAspectRatio=1;size=%d:%s\a\n' \
      $size "$(base64 < $file | tr -d '\n')"
  done
}
