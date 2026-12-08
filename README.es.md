<p align="center">
  <img src="website/src/assets/brisa-icon.png" width="128" height="128" alt="Icono de Brisa">
</p>

<h1 align="center">Brisa</h1>

<p align="center">
  La terminal para macOS que ya viene lista.<br>
  <a href="https://github.com/KevinArce98/brisa/releases/latest">Descargar</a> ·
  <a href="https://brisa.kevinarias.dev">Sitio web</a> ·
  <a href="README.md">English</a>
</p>

<p align="center">
  <a href="https://github.com/KevinArce98/brisa/releases/latest"><img alt="Versión" src="https://img.shields.io/github/v/release/KevinArce98/brisa"></a>
  <img alt="macOS 13 o superior" src="https://img.shields.io/badge/macOS-13%2B-blue">
  <a href="LICENSE"><img alt="Licencia GPL-3.0" src="https://img.shields.io/github/license/KevinArce98/brisa"></a>
</p>

<p align="center">
  <img src="docs/screenshot.png" width="800" alt="Brisa con dos paneles: un git log a la izquierda; a la derecha un comando fallido marcado en rojo, el prompt con git y una sugerencia en gris">
</p>

Terminal ligera para macOS, escrita en Swift sobre [SwiftTerm](https://github.com/migueldeicaza/SwiftTerm). Trae integrado lo que normalmente se instala aparte: atajos de edición tipo Warp, sugerencias, resaltado de sintaxis, prompt con git y búsqueda de historial. No instala nada en el sistema ni toca tu `.zshrc`.

## Requisitos

- macOS 13 o superior, Apple Silicon o Intel
- zsh, el shell por defecto de macOS, para todas las funciones. bash y fish también funcionan: tienen bloques por comando, seguimiento de carpeta y el comando `brisa`, pero no las sugerencias, el resaltado, el prompt, `z` ni los atajos de edición.

## Instalación

1. Descarga `Brisa-<versión>.dmg` desde [Releases](https://github.com/KevinArce98/brisa/releases/latest).
2. Ábrelo y arrastra Brisa a Aplicaciones.

La app está firmada con Developer ID y notarizada por Apple, así que abre sin avisos.

### Actualizaciones

Desde la 0.5.2, Brisa se actualiza sola. Brisa > Buscar actualizaciones ofrece **Descargar e instalar**: Brisa descarga el DMG nuevo, comprueba que su SHA-256 coincide con el que publica GitHub y que la app está firmada por el mismo desarrollador, y la instala al reiniciar. Si una comprobación falla, la app instalada no cambia. Brisa también busca una vez al día; se desactiva con `check_for_updates`.

## Funciones

### Línea de comando (zsh)

- Atajos de edición del Mac: Cmd/Opción + flechas, selección con Shift, Cmd+C/X/Z, clic para mover el cursor.
- Selecciona la línea de comando con el mouse: arrastra, doble clic en una palabra o triple clic en una línea, y escribe para reemplazar la selección, Borrar para quitarla o Cmd+C/X para copiarla o cortarla. Shift+clic la extiende.
- Tab abre un menú con las opciones que ofrece zsh y sus descripciones. Escribe para filtrar, Retorno para insertar y Tab sobre una carpeta para abrirla. Se desactiva con `completion_menu`.
- Sugerencias del historial (→ para aceptar), resaltado de sintaxis y búsqueda de historial con Ctrl+R.
- Prompt de dos líneas con carpeta, rama y estado de git (calculado en segundo plano) y duración de comandos.
- Salto a carpetas frecuentes con `z`.

### Comandos y salidas

- Cada comando es un bloque: Cmd+↑/↓ salta entre comandos y las salidas fallidas se marcan en rojo.
- Cmd+Shift+C copia la última salida y Cmd+Shift+E repite el último comando.
- Clic derecho sobre un comando para copiarlo, repetirlo, o copiar o seleccionar su salida.
- Aviso cuando termina un comando largo, y avisos que envían los programas con OSC 9 y OSC 777.
- El progreso que informan los programas con OSC 9;4 se ve en la pestaña y en el ícono del Dock.

### Pestañas, paneles y sesiones

- Pestañas, ventanas y paneles divididos (Cmd+D, Cmd+Shift+D). Salta entre paneles con Opción+Cmd+flechas y maximiza uno con Cmd+Shift+Retorno.
- Escribe en todos los paneles de una pestaña a la vez con Opción+Cmd+I.
- El título de la pestaña sigue al que pone el programa, como `ssh`, `vim` o `htop`. Una campana en una pestaña de fondo la marca.
- La barra de pestañas va bajo la barra de título, o en una barra lateral redimensionable con `"tab_position": "side"`. Arrastra las pestañas para reordenarlas, ciérralas con clic central, renómbralas o dales color con clic derecho, y mantén ⌘ un segundo para ver sus atajos.
- Al reabrir, Brisa restaura ventanas, pestañas, divisiones y sus tamaños, carpetas, tamaño de texto y el texto que había en pantalla.
- Terminal rápida sobre cualquier app (Ctrl+Opción+Espacio), arriba, abajo o a los lados de la pantalla, y opcionalmente oculta al perder el foco.

### Buscar y abrir

- Paleta de comandos (Cmd+Shift+P) con búsqueda aproximada en acciones, temas, ajustes, snippets, perfiles, pestañas, carpetas, hosts SSH de `~/.ssh/config` y tu historial.
- Búsqueda en pantalla (Cmd+F).
- Cmd+clic abre rutas. Una ruta `archivo:línea:columna` se abre en VS Code, Cursor, Zed, Sublime Text o Xcode en esa línea.
- Arrastra archivos a un panel para pegar sus rutas escapadas. Imágenes en línea con `imgcat`.

### Temas y ajustes

- Cuatro temas incluidos (Bruma, Tinta, Grafito, Papel). Sigue el modo claro u oscuro del sistema con un tema para cada uno.
- Importa temas de iTerm2 (`.itermcolors`), Ghostty y base16; se guardan en `~/.config/brisa/themes/`.
- Ajustes (Cmd+,) para tema, los 16 colores ANSI, fuente, cursor, opacidad, atajos, snippets e idioma de la interfaz (español o inglés), que también siguen los mensajes de la shell. Todo se guarda en `~/.config/brisa/config.json`, que se recarga solo al editarlo.
- Los perfiles dan a una pestaña su propio tema, fuente, comando inicial y carpeta, elegidos a mano o al entrar en una carpeta.
- Los snippets son comandos guardados que lanzas desde la paleta o con un atajo.
- Opción como Meta, copiar al seleccionar, estilo de campana y renderizado por GPU con Metal (experimental).

### Seguridad

- Ningún programa lee el portapapeles (OSC 52) salvo que lo permitas con `clipboard_read`.
- Entrada de teclado segura en el menú de la app.
- Aviso al cerrar con comandos en ejecución y confirmación al pegar varias líneas, `sudo` o `rm`.

### Otras apps y scripts

- Dentro de Brisa, el comando `brisa` abre pestañas, ventanas, divisiones y comandos:

  ```bash
  brisa                     # pestaña nueva en la carpeta actual
  brisa new-window ~/code
  brisa split down
  brisa run npm test        # se ejecuta en una pestaña nueva
  brisa ssh mi-servidor
  ```

- Desde otras apps, los enlaces `brisa://` hacen lo mismo, por ejemplo `brisa://new-tab?dir=/tmp` o `brisa://run?cmd=make`. Un enlace que ejecuta un comando te pregunta antes.
- Puedes elegir Brisa como la app que abre enlaces `ssh://` y carpetas. También añade el servicio "Open in Brisa" a Finder.
- VoiceOver lee el texto de la terminal y avisa cuando termina un comando.

## Configuración

Ajustes cubre las opciones habituales. El resto vive en `~/.config/brisa/config.json`, por ejemplo:

```json
{
  "shell": "/opt/homebrew/bin/fish",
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

## Estructura

- `terminal/`: la app de macOS (Swift).
- `website/`: el sitio web (Astro), publicado en https://brisa.kevinarias.dev. Sus notas de producto y diseño están en `website/docs/`.

## Compilar desde el código

Requiere Xcode 15 o superior (Swift 5.9).

```bash
cd terminal
BRISA_SKIP_NOTARIZE=1 ./scripts/build-app.sh   # terminal/dist/Brisa.app
swift test                                      # pruebas unitarias
```

### Publicar una versión

```bash
./scripts/build-app.sh   # firma con "Developer ID Application" y notariza con el perfil de notarytool "brisa"
./scripts/build-dmg.sh   # terminal/dist/Brisa-<versión>.dmg firmado y notarizado
```

Primero sube `version` en `terminal/scripts/build-app.sh`. Sube el DMG al release `v<versión>` con el nombre exacto `Brisa-<versión>.dmg`: el actualizador integrado busca ese archivo y lo compara con el SHA-256 que publica GitHub. Después actualiza `version` y `sizeMB` en `website/src/config.ts`.

## Contribuir

Los issues y pull requests son bienvenidos. Para cambios grandes, abre primero un issue para hablarlo.

## Licencia

Brisa se distribuye bajo la [GNU General Public License v3.0](LICENSE).

## Créditos

- [SwiftTerm](https://github.com/migueldeicaza/SwiftTerm), MIT
- [zsh-autosuggestions](https://github.com/zsh-users/zsh-autosuggestions), MIT
- [zsh-syntax-highlighting](https://github.com/zsh-users/zsh-syntax-highlighting), BSD 3-Clause
- [DM Mono](https://github.com/googlefonts/dm-mono), SIL Open Font License 1.1

Las licencias completas están en `terminal/Resources/licenses/`.
