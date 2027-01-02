<p align="center">
  <img src="website/src/assets/brisa-icon.png" width="128" height="128" alt="Icono de Brisa">
</p>

<h1 align="center">Brisa</h1>

<p align="center">
  La terminal que ya viene lista, para macOS, Windows y Linux.<br>
  <a href="https://github.com/KevinArce98/brisa/releases/latest">Descargar</a> ·
  <a href="https://brisa.kevinarias.dev">Sitio web</a> ·
  <a href="README.md">English</a>
</p>

<p align="center">
  <a href="https://github.com/KevinArce98/brisa/releases/latest"><img alt="Versión" src="https://img.shields.io/github/v/release/KevinArce98/brisa"></a>
  <img alt="macOS 13 o superior, Windows y Linux" src="https://img.shields.io/badge/plataformas-macOS%2013%2B%20%7C%20Windows%20%7C%20Linux-blue">
  <a href="LICENSE"><img alt="Licencia GPL-3.0" src="https://img.shields.io/github/license/KevinArce98/brisa"></a>
</p>

<p align="center">
  <img src="docs/screenshot.png" width="800" alt="Brisa con dos paneles: un git log a la izquierda; a la derecha un comando fallido marcado en rojo, el prompt con git y una sugerencia en gris">
</p>

Terminal ligera para macOS, Windows y Linux, escrita en Rust con su propio motor de terminal y [wgpu](https://wgpu.rs). Trae integrado lo que normalmente se instala aparte: atajos de edición tipo Warp, sugerencias, resaltado de sintaxis, prompt con git y búsqueda de historial. No instala nada en el sistema ni toca tu `.zshrc`.

## Requisitos

- macOS 13 o superior, Apple Silicon o Intel
- Windows de 64 bits (x86_64)
- Linux x86_64 con glibc 2.35 o superior (por ejemplo, Ubuntu 22.04 o superior)
- zsh, el shell por defecto de macOS, para todas las funciones. PowerShell en Windows y bash 4 o más nuevo tienen las sugerencias, el menú de completado, la búsqueda de historial, el clic para mover el cursor, el prompt, `z`, `imgcat` y el comando `brisa`; el propio PSReadLine de PowerShell resalta la sintaxis. El `/bin/bash` 3.2 que trae macOS tiene el prompt, `z` e `imgcat`. fish también funciona: tiene bloques por comando, seguimiento de carpeta y el comando `brisa`, pero no las sugerencias, el resaltado, el prompt, `z` ni los atajos de edición. El shell se elige en Ajustes > Comportamiento.

## Instalación

### macOS

1. Descarga `Brisa-<versión>.dmg` desde [Releases](https://github.com/KevinArce98/brisa/releases/latest).
2. Ábrelo y arrastra Brisa a Aplicaciones.

La app está firmada con Developer ID y notarizada por Apple, así que abre sin avisos.

### Homebrew, Scoop y winget

```sh
brew tap kevinarce98/brisa https://github.com/KevinArce98/brisa
brew trust --cask kevinarce98/brisa/brisa
brew install --cask kevinarce98/brisa/brisa
```

```powershell
scoop bucket add brisa https://github.com/KevinArce98/brisa
scoop install brisa/brisa
```

```powershell
winget install KevinArias.Brisa
```

Homebrew 7 solo carga casks de taps en los que confías; para eso es la línea `brew trust`. Homebrew también enlaza el comando `brisa`, y Scoop añade Brisa al menú Inicio. winget lo instala como app portable: ábrelo con `brisa` desde el cuadro Ejecutar o una terminal. Las copias de Homebrew y winget también se actualizan solas; con Scoop, ejecuta `scoop update brisa`. Cómo se mantienen al día estos paquetes está en [packaging/README.md](packaging/README.md).

### Windows y Linux

Descarga desde [Releases](https://github.com/KevinArce98/brisa/releases/latest):

- Windows: `Brisa-<versión>-windows-x86_64.zip`. Descomprímelo y ejecuta `Brisa\brisa.exe`. No está firmado, así que SmartScreen puede preguntar antes de abrirlo.
- Linux: `Brisa-<versión>-linux-x86_64.tar.gz`. Descomprímelo y ejecuta `Brisa/brisa`.

Deja la carpeta `resources` junto al ejecutable: ahí están la integración con el shell y el comando `brisa`. En Windows deja también `conpty.dll` y `OpenConsole.exe`, el host de consola de Microsoft que Brisa usa en lugar del que trae Windows. Dale a Brisa una carpeta propia: solo se actualiza sola cuando no hay nada más en ella.

### Actualizaciones

Desde la 0.5.2, Brisa se actualiza sola. Brisa > Buscar actualizaciones ofrece **Descargar e instalar**: Brisa descarga el DMG nuevo, comprueba que su SHA-256 coincide con el que publica GitHub y que la app está firmada por el mismo desarrollador, y la instala al reiniciar. Si una comprobación falla, la app instalada no cambia. Brisa también busca una vez al día; se desactiva con `check_for_updates`.

Las versiones beta traen funciones antes. Activa **Recibir versiones beta** en Ajustes > Comportamiento (o `"beta_updates": true`) y Brisa también ofrece los releases marcados como prerelease, como `1.0.0-beta.2`, y después la versión final cuando salga. Una versión beta lo trae activado hasta que lo apagues.

## Funciones

### Línea de comando (zsh)

- Atajos de edición: Cmd/Opción + flechas, selección con Shift, Cmd+C/X/Z, clic para mover el cursor. En Windows y Linux los atajos de la app usan Ctrl+Shift.
- Selecciona la línea de comando con el mouse: arrastra, doble clic en una palabra o triple clic en una línea, y escribe para reemplazar la selección, Borrar para quitarla o Cmd+C/X para copiarla o cortarla. Shift+clic la extiende.
- Tab abre un menú con las opciones que ofrece zsh y sus descripciones. Escribe para filtrar, Retorno para insertar y Tab sobre una carpeta para abrirla. Se desactiva con `completion_menu`.
- Sugerencias del historial (→ para aceptar), resaltado de sintaxis y búsqueda de historial con Ctrl+R.
- Prompt de dos líneas con carpeta, rama y estado de git (calculado en segundo plano), entorno de Python activo y duración de comandos.
- Salto a carpetas frecuentes con `z`.

### Comandos y salidas

- Cada comando es un bloque: Cmd+↑/↓ salta entre comandos y las salidas fallidas se marcan en rojo.
- Una barra de desplazamiento marca cada prompt, y en rojo cada comando que falló; haz clic o arrastra en ella para moverte por el historial.
- Cuando el prompt de un comando sale de la vista, una barra arriba del panel muestra el comando; un clic en ella vuelve al prompt. Se apaga con `sticky_command_header`.
- Salida sincronizada (modo 2026): los programas que dibujan una pantalla en varios pasos la muestran solo cuando está completa.
- Agrupación de grafemas (modo 2027) para los programas que la activan: las secuencias de emoji, las banderas y los keycaps ocupan su ancho real. `grapheme_clustering` la activa en todas las terminales desde el inicio.
- Imágenes con el protocolo de gráficos de kitty, para yazi, ranger, las vistas previas de fzf, `kitten icat`, `chafa -f kitty`, `timg` y plugins de Neovim: PNG o píxeles sin comprimir, enviados en línea, desde un archivo, un archivo temporal o memoria compartida, comprimidos o no, colocados en el cursor o con marcadores Unicode, y animados. En Windows, Brisa trae el ConPTY de Microsoft (`conpty.dll` y `OpenConsole.exe`) junto a `brisa.exe`, porque el que viene con Windows descarta estas secuencias.
- Cmd+Shift+C copia la última salida y Cmd+Shift+E repite el último comando. "Abrir salida del último comando en el editor", en la paleta de comandos, la abre en tu editor.
- Clic derecho sobre un comando para copiarlo, repetirlo, o copiar o seleccionar su salida.
- Aviso cuando termina un comando largo, y avisos que envían los programas con OSC 9 y OSC 777. Al hacer clic en uno vas a su panel.
- El progreso que informan los programas con OSC 9;4 se ve en la pestaña y en el ícono del Dock.
- Los programas que informan su estado (OSC 7501), como Claude Code, marcan su pestaña: `?` mientras te esperan, `✓` cuando terminaron y `!` cuando fallaron. Brisa te avisa cuando uno empieza a esperarte y no lo estás viendo.
- Los programas pueden preguntar qué admite Brisa (XTVERSION, DECRQSS, XTGETTCAP) y distinguir teclas como Shift+Enter (modifyOtherKeys y el protocolo de teclado de kitty).

### Pestañas, paneles y sesiones

- Pestañas, ventanas y paneles divididos (Cmd+D, Cmd+Shift+D). Salta entre paneles con Opción+Cmd+flechas y maximiza uno con Cmd+Shift+Retorno.
- Cmd+Shift+T reabre la última pestaña cerrada con sus carpetas, texto y divisiones. En Windows y Linux está en la paleta de comandos (`reopen_tab` en `keys`).
- Organiza los paneles con el teclado: Ctrl+Cmd+flechas mueve la división, Ctrl+Opción+Cmd+flechas intercambia el panel con su vecino y Ctrl+Cmd+= deja todos los paneles de la pestaña del mismo tamaño. En Windows y Linux, Ctrl+Alt+Shift+flechas mueve la división y Ctrl+Alt+= iguala los tamaños; intercambiar no tiene atajo por defecto y está en la paleta de comandos (`swap_pane_left`, `swap_pane_right`, `swap_pane_up`, `swap_pane_down` en `keybindings`).
- Escribe en todos los paneles de una pestaña a la vez con Opción+Cmd+I; esos paneles llevan un borde amarillo.
- El título de la pestaña sigue al que pone el programa, como `ssh`, `vim` o `htop`. Se marcan los comandos en ejecución, los fallos y las campanas en pestañas de fondo.
- La barra de pestañas va bajo la barra de título, o en una barra lateral con `"tab_position": "side"` que ensanchas arrastrando su borde. Arrastra las pestañas para reordenarlas, renómbralas con doble clic o Cmd+Shift+R, usa clic derecho para renombrarlas, darles color, moverlas o cerrar las demás, ciérralas con clic central, y mantén ⌘ un segundo para ver sus atajos.
- Al reabrir, Brisa restaura ventanas, pestañas con su nombre y color, divisiones y sus tamaños, carpetas, tamaño de texto y el texto que había en pantalla, que guarda cada minuto por si no puede cerrarse bien.
- Terminal rápida sobre cualquier app (Ctrl+Opción+Espacio), arriba, abajo o a los lados de la pantalla, y opcionalmente oculta al perder el foco. En Linux con Wayland, el escritorio asigna el atajo donde admite atajos globales (KDE Plasma, GNOME 48 o posterior); en los demás, asigna `brisa --toggle-quick` a una tecla en la configuración de teclado, y el escritorio decide dónde se abre la ventana.
- Pregunta antes de cerrar con un comando en ejecución.

### Buscar y abrir

- Paleta de comandos (Cmd+Shift+P) con búsqueda aproximada en acciones, temas, ajustes, snippets, perfiles, colores de pestaña, pestañas, carpetas, hosts SSH de `~/.ssh/config` y tu historial.
- Búsqueda en pantalla (Cmd+F), con expresiones regulares (`.*`, Alt+R) y distinción de mayúsculas (`Aa`, Alt+C).
- Selección rápida (Cmd+Shift+Space) etiqueta las URLs, rutas, hashes de git y direcciones IP de la pantalla. Escribe una etiqueta para copiar ese texto, o escríbela en mayúsculas para copiarlo y pegarlo en la línea de comandos.
- Cmd+clic (Ctrl+clic en Windows y Linux) abre enlaces y rutas; al mantener la tecla se subrayan. Una ruta `archivo:línea:columna` se abre en VS Code, Cursor, Zed, Sublime Text o Xcode en esa línea.
- Arrastra archivos a un panel para pegar sus rutas escapadas. Imágenes en línea con `imgcat`.

### Temas y ajustes

- Cuatro temas incluidos (Bruma, Tinta, Grafito, Papel). Sigue el modo claro u oscuro del sistema con un tema para cada uno.
- Los programas que lo piden, como Neovim y Helix, saben si el tema es claro u oscuro y se enteran cuando cambia (modo 2031).
- Importa temas de iTerm2 (`.itermcolors`), Ghostty, base16 y Brisa; se guardan en `~/.config/brisa/themes/`.
- Ajustes (Cmd+,) para tema y todos sus colores, fuente, cursor, opacidad, margen, pestañas, idioma de la interfaz (uno de nueve, que también siguen los mensajes de la shell), línea de comando, terminal rápida, campana, avisos, atajos y snippets. Todo se guarda en `~/.config/brisa/config.json` (`%APPDATA%\Brisa\config.json` en Windows), que se recarga solo al editarlo y avisa de los errores.
- Los perfiles dan a una pestaña su propio tema, fuente, tamaño de texto, comando inicial y carpeta, elegidos desde la paleta o al entrar en una carpeta.
- Los snippets son comandos guardados que lanzas desde la paleta o con un atajo. Un atajo también puede enviar texto o una secuencia de escape al programa, como `"ctrl+cmd+l": "send:\\x0c"`, con `\\e`, `\\n`, `\\r`, `\\t` y `\\xNN`.
- Opción como Meta en macOS, copiar al seleccionar y estilo de campana.
- Brisa dibuja los caracteres de cajas, bloques y Powerline a la medida de la celda, así las líneas y los segmentos del prompt se unen con cualquier fuente. Las ligaduras se apagan en Ajustes, y `font.features` activa o desactiva funciones OpenType como `ss01`.

### Seguridad

- Ningún programa lee el portapapeles (OSC 52) salvo que lo permitas con `clipboard_read`.
- Entrada de teclado segura en el menú de la app en macOS.
- Confirmación al pegar `sudo`, `rm`, caracteres de control, o varias líneas en un programa que las ejecutaría una por una.
- Los enlaces con esquemas que no son web, correo o archivos preguntan antes de abrirse.

### Otras apps y scripts

- El comando `brisa` abre pestañas, ventanas, divisiones y comandos, dentro de Brisa y, en macOS, desde cualquier terminal:

  ```bash
  brisa                     # pestaña nueva en la carpeta actual
  brisa new-window ~/code
  brisa split down
  brisa run npm test        # se ejecuta en una pestaña nueva
  brisa ssh mi-servidor
  ```

- Desde otras apps, los enlaces `brisa://` hacen lo mismo, por ejemplo `brisa://new-tab?dir=/tmp` o `brisa://run?cmd=make`. Un enlace que ejecuta un comando te pregunta antes.
- Brisa puede abrir enlaces `ssh://` y carpetas. En macOS añade el servicio "Open in Brisa" a Finder; en Windows, la opción "Abrir en Brisa" para carpetas en el Explorador.
- Los lectores de pantalla (VoiceOver, Narrador, Orca) leen las pestañas y el texto de la terminal y avisan cuando termina un comando.

## Configuración

Ajustes cubre las opciones habituales. El resto vive en `~/.config/brisa/config.json`, por ejemplo:

```json
{
  "shell": "/opt/homebrew/bin/fish",
  "font": { "family": "JetBrains Mono", "features": ["ss01", "-calt"] },
  "editor": "code",
  "option_as_meta": "left",
  "tab_position": "side",
  "follow_system_appearance": true,
  "light_theme": "Papel",
  "dark_theme": "Bruma",
  "snippets": [
    { "name": "Tests", "command": "npm test", "run": true }
  ],
  "profiles": [
    { "name": "Trabajo", "theme": "Tinta", "match_directory": "~/trabajo", "command": "git status" }
  ],
  "keys": { "ctrl+cmd+t": "snippet:Tests" }
}
```

Los paneles corren en el motor de terminal propio de Brisa, que procesa la salida varias veces más rápido que alacritty_terminal y guarda un panel en cerca de un tercio de la memoria; los números están en [terminal/BENCHMARK.md](terminal/BENCHMARK.md).

## Estructura

- `terminal/`: la app (Rust), para macOS, Windows y Linux. La integración con el shell, el comando `brisa`, las fuentes y el ícono están en `terminal/resources/`.
- `website/`: el sitio web (Astro), publicado en https://brisa.kevinarias.dev. Sus notas de producto y diseño están en `website/docs/`.

## Compilar desde el código

Requiere Rust (estable). En macOS, para compilar la app universal también hace falta el target de Intel: `rustup target add x86_64-apple-darwin`.

```bash
cd terminal
cargo run                                       # ejecutar desde el código
cargo test                                      # pruebas unitarias
BRISA_SKIP_NOTARIZE=1 ./scripts/build-app.sh   # terminal/dist/Brisa.app (Apple Silicon e Intel)
./scripts/package.sh x86_64-unknown-linux-gnu  # terminal/dist/Brisa-<versión>-linux-x86_64.tar.gz
./scripts/package.sh x86_64-pc-windows-msvc    # terminal/dist/Brisa-<versión>-windows-x86_64.zip
```

Las pruebas de la integración con los shells se saltan un shell que no está instalado o que no llega a su prompt. Pon en `BRISA_REQUIRE_SHELLS` los shells que deben correr (`zsh`, `bash`, `fish` o `powershell`, separados por espacios) y esas pruebas fallan en lugar de saltarse, como en CI: `BRISA_REQUIRE_SHELLS="zsh bash fish" cargo test`.

### Publicar una versión

```bash
./scripts/build-app.sh   # firma con "Developer ID Application" y notariza con el perfil de notarytool "brisa"
./scripts/build-dmg.sh   # terminal/dist/Brisa-<versión>.dmg firmado y notarizado
```

Primero sube `version` en `terminal/Cargo.toml`. Sube los archivos al release `v<versión>` con estos nombres exactos: `Brisa-<versión>.dmg`, `Brisa-<versión>-windows-x86_64.zip` y `Brisa-<versión>-linux-x86_64.tar.gz`. El actualizador integrado busca el archivo de su plataforma y lo compara con el SHA-256 que publica GitHub; en macOS además comprueba que la app nueva esté firmada por el mismo desarrollador. En Windows y Linux además necesita `<archivo>.minisig` junto al archivo, firmado con la clave de actualizaciones de Brisa: firma cada archivo con `./scripts/sign-release.sh dist/<archivo>` (usa `~/.minisign/brisa-update.key`, o `BRISA_SIGNING_KEY`) y sube los `.minisig` junto con los archivos. Sin una firma válida, Brisa solo enlaza a la página del release. Brisa 0.6 y posteriores se actualizan solas desde el DMG, siempre que conserve el nombre `Brisa.app` y el identificador `kevinarce98.brisa.terminal`. Después actualiza `version` y `sizeMB` en `website/src/config.ts`.

El CI corre las comprobaciones solo en los pull requests; hacer merge a `main` no corre nada. Subir la etiqueta `v<versión>` las corre una vez más y deja los archivos de Windows y Linux, y un zip de macOS sin firmar, como artefactos de esa ejecución. Para obtener los archivos de otro commit, lanza el workflow Terminal a mano desde la pestaña Actions.

Para una beta, usa una versión como `1.0.0-beta.1`, etiquétala `v1.0.0-beta.1` y marca el release de GitHub como prerelease. El último release de GitHub ignora los prereleases, así que solo la reciben quienes tienen activadas las betas (y nunca Brisa 0.6).

## Contribuir

Los issues y pull requests son bienvenidos. Para cambios grandes, abre primero un issue para hablarlo.

Si Brisa se cierra sola, adjunta `crash.log` al issue. Está en `~/Library/Application Support/Brisa` en macOS, `%APPDATA%\Brisa` en Windows y `~/.local/share/Brisa` en Linux. Brisa nunca lo envía, y no incluye el texto de la terminal.

## Licencia

Brisa se distribuye bajo la [GNU General Public License v3.0](LICENSE).

## Créditos

- [alacritty_terminal](https://github.com/alacritty/alacritty), Apache 2.0: el código de pseudoterminal de Brisa está adaptado de él
- [wgpu](https://github.com/gfx-rs/wgpu) y [glyphon](https://github.com/grovesNL/glyphon), MIT o Apache 2.0
- [winit](https://github.com/rust-windowing/winit), Apache 2.0
- [zsh-autosuggestions](https://github.com/zsh-users/zsh-autosuggestions), MIT
- [zsh-syntax-highlighting](https://github.com/zsh-users/zsh-syntax-highlighting), BSD 3-Clause
- [DM Mono](https://github.com/googlefonts/dm-mono), SIL Open Font License 1.1

Las licencias completas están en `terminal/resources/licenses/`.
