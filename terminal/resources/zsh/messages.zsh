typeset -gA _brisa_messages

case ${BRISA_LANGUAGE:-${LC_ALL:-${LC_MESSAGES:-${LANG:-en}}}} in
  es*)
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
    ;;
  pt*)
    _brisa_messages=(
      no_matches 'nenhum resultado'
      history 'histórico'
      detached_head 'HEAD desanexado'
      z_no_matches 'z: nenhum resultado para:'
      imgcat_usage 'uso: imgcat arquivo.png [mais arquivos]'
      imgcat_unreadable 'imgcat: não foi possível ler'
      cli_usage $'brisa [pasta]                 nova aba\nbrisa new-tab [pasta]\nbrisa new-window [pasta]\nbrisa split right|down [pasta]\nbrisa run <comando...>        executa em uma nova aba\nbrisa ssh <host>'
      cli_control_characters 'brisa: caracteres de controle não são suportados'
      cli_outside 'brisa: este comando só funciona dentro do Brisa'
    )
    ;;
  fr*)
    _brisa_messages=(
      no_matches 'aucun résultat'
      history 'historique'
      detached_head 'HEAD détachée'
      z_no_matches 'z: aucun résultat pour :'
      imgcat_usage 'utilisation : imgcat fichier.png [autres fichiers]'
      imgcat_unreadable 'imgcat: impossible de lire'
      cli_usage $'brisa [dossier]               nouvel onglet\nbrisa new-tab [dossier]\nbrisa new-window [dossier]\nbrisa split right|down [dossier]\nbrisa run <commande...>       exécute dans un nouvel onglet\nbrisa ssh <host>'
      cli_control_characters 'brisa: caractères de contrôle non pris en charge'
      cli_outside 'brisa: cette commande ne fonctionne que dans Brisa'
    )
    ;;
  de*)
    _brisa_messages=(
      no_matches 'keine Treffer'
      history 'Verlauf'
      detached_head 'losgelöster HEAD'
      z_no_matches 'z: keine Treffer für:'
      imgcat_usage 'Verwendung: imgcat datei.png [weitere Dateien]'
      imgcat_unreadable 'imgcat: nicht lesbar:'
      cli_usage $'brisa [Ordner]                neuer Tab\nbrisa new-tab [Ordner]\nbrisa new-window [Ordner]\nbrisa split right|down [Ordner]\nbrisa run <Befehl...>         führt in neuem Tab aus\nbrisa ssh <host>'
      cli_control_characters 'brisa: Steuerzeichen werden nicht unterstützt'
      cli_outside 'brisa: Dieser Befehl funktioniert nur in Brisa'
    )
    ;;
  it*)
    _brisa_messages=(
      no_matches 'nessuna corrispondenza'
      history 'cronologia'
      detached_head 'HEAD scollegato'
      z_no_matches 'z: nessuna corrispondenza per:'
      imgcat_usage 'uso: imgcat file.png [altri file]'
      imgcat_unreadable 'imgcat: impossibile leggere'
      cli_usage $'brisa [cartella]              nuovo pannello\nbrisa new-tab [cartella]\nbrisa new-window [cartella]\nbrisa split right|down [cartella]\nbrisa run <comando...>        esegue in un nuovo pannello\nbrisa ssh <host>'
      cli_control_characters 'brisa: caratteri di controllo non supportati'
      cli_outside 'brisa: questo comando funziona solo dentro Brisa'
    )
    ;;
  ja*)
    _brisa_messages=(
      no_matches '一致する項目はありません'
      history '履歴'
      detached_head '切り離されたHEAD'
      z_no_matches 'z: 一致する項目がありません:'
      imgcat_usage '使い方: imgcat ファイル.png [ほかのファイル]'
      imgcat_unreadable 'imgcat: 読み取れません:'
      cli_usage $'brisa [フォルダ]              新規タブ\nbrisa new-tab [フォルダ]\nbrisa new-window [フォルダ]\nbrisa split right|down [フォルダ]\nbrisa run <コマンド...>       新規タブで実行\nbrisa ssh <host>'
      cli_control_characters 'brisa: 制御文字はサポートされていません'
      cli_outside 'brisa: このコマンドはBrisa内でのみ使用できます'
    )
    ;;
  zh-Hans*|zh_CN*|zh-CN*|zh_SG*|zh-SG*)
    _brisa_messages=(
      no_matches '无匹配项'
      history '历史记录'
      detached_head '分离头指针'
      z_no_matches 'z: 没有匹配项：'
      imgcat_usage '用法：imgcat 文件.png [更多文件]'
      imgcat_unreadable 'imgcat: 无法读取'
      cli_usage $'brisa [文件夹]                新建标签页\nbrisa new-tab [文件夹]\nbrisa new-window [文件夹]\nbrisa split right|down [文件夹]\nbrisa run <命令...>           在新标签页中运行\nbrisa ssh <host>'
      cli_control_characters 'brisa: 不支持控制字符'
      cli_outside 'brisa: 此命令仅在 Brisa 内可用'
    )
    ;;
  ko*)
    _brisa_messages=(
      no_matches '일치 항목 없음'
      history '기록'
      detached_head '분리된 HEAD'
      z_no_matches 'z: 일치 항목 없음:'
      imgcat_usage '사용법: imgcat 파일.png [추가 파일]'
      imgcat_unreadable 'imgcat: 읽을 수 없음'
      cli_usage $'brisa [폴더]                  새로운 탭\nbrisa new-tab [폴더]\nbrisa new-window [폴더]\nbrisa split right|down [폴더]\nbrisa run <명령...>           새로운 탭에서 실행\nbrisa ssh <host>'
      cli_control_characters 'brisa: 제어 문자는 지원되지 않습니다'
      cli_outside 'brisa: 이 명령은 Brisa 안에서만 작동합니다'
    )
    ;;
  *)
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
    ;;
esac
