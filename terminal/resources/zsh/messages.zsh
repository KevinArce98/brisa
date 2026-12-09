typeset -gA _brisa_messages

if [[ ${BRISA_LANGUAGE:-${LC_ALL:-${LC_MESSAGES:-${LANG:-en}}}} == es* ]]; then
  _brisa_messages=(
    no_matches 'sin coincidencias'
    history 'historial'
    detached_head 'HEAD suelto'
    z_no_matches 'z: sin coincidencias para:'
    imgcat_usage 'uso: imgcat archivo.png [más archivos]'
    imgcat_unreadable 'imgcat: no se puede leer'
    cli_usage $'brisa [carpeta]               nueva pestaña\nbrisa new-tab [carpeta]\nbrisa new-window [carpeta]\nbrisa split right|down [carpeta]\nbrisa run <comando...>        ejecuta en una pestaña nueva\nbrisa ssh <host>'
    cli_control_characters 'brisa: caracteres de control no admitidos'
    cli_outside 'brisa: este comando solo funciona dentro de Brisa'
  )
else
  _brisa_messages=(
    no_matches 'no matches'
    history 'history'
    detached_head 'detached HEAD'
    z_no_matches 'z: no matches for:'
    imgcat_usage 'usage: imgcat file.png [more files]'
    imgcat_unreadable 'imgcat: cannot read'
    cli_usage $'brisa [folder]                new tab\nbrisa new-tab [folder]\nbrisa new-window [folder]\nbrisa split right|down [folder]\nbrisa run <command...>        runs in a new tab\nbrisa ssh <host>'
    cli_control_characters 'brisa: control characters are not supported'
    cli_outside 'brisa: this command only works inside Brisa'
  )
fi
