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
- zsh (el shell por defecto de macOS). bash y fish también funcionan, con menos extras integrados.

## Instalación

1. Descarga `Brisa-<versión>.dmg` desde [Releases](https://github.com/KevinArce98/brisa/releases/latest).
2. Ábrelo y arrastra Brisa a Aplicaciones.

La app está firmada con Developer ID y notarizada por Apple, así que abre sin avisos.

## Funciones

- Pestañas, ventanas y paneles divididos (Cmd+D, Cmd+Shift+D), con restauración al reabrir.
- Edición de la línea de comando: Cmd/Opción + flechas, selección con Shift, Cmd+C/X/Z, clic para mover el cursor.
- Sugerencias del historial (→ para aceptar), resaltado de sintaxis y búsqueda de historial con Ctrl+R.
- Prompt de dos líneas con carpeta, rama y estado de git (calculado en segundo plano) y duración de comandos.
- Bloques por comando: Cmd+↑/↓ salta entre comandos, Cmd+Shift+C copia la última salida, marca en salidas fallidas.
- Paleta de comandos (Cmd+Shift+P), salto a carpetas frecuentes con `z`, terminal rápida global (Ctrl+Opción+Espacio).
- Escritura en todos los paneles a la vez, foco entre paneles por dirección, perfiles por pestaña o carpeta, snippets.
- Temas: seguir el modo claro/oscuro del sistema, importar de iTerm2, Ghostty o base16.
- Comando `brisa` y enlaces `brisa://` para abrir pestañas, divisiones y comandos desde scripts. Hosts SSH en la paleta.
- Búsqueda en pantalla (Cmd+F), Cmd+clic para abrir rutas (`archivo:línea` abre en tu editor), imágenes en línea con `imgcat`.
- Aviso al cerrar con comandos en ejecución, confirmación al pegar texto riesgoso, notificación al terminar comandos largos.
- Ajustes (Cmd+,) para tema, fuente, cursor, opacidad, atajos e idioma de la interfaz (español o inglés). Se guardan en `~/.config/brisa/config.json`.

## Estructura

- `terminal/`: la app de macOS (Swift).
- `website/`: el sitio web (Astro), publicado en https://brisa.kevinarias.dev. Sus notas de producto y diseño están en `website/docs/`.

## Compilar desde el código

Requiere Xcode 15 o superior (Swift 5.9).

```bash
cd terminal
BRISA_SKIP_NOTARIZE=1 ./scripts/build-app.sh   # terminal/dist/Brisa.app
```

### Publicar una versión

```bash
./scripts/build-app.sh   # firma con "Developer ID Application" y notariza con el perfil de notarytool "brisa"
./scripts/build-dmg.sh   # terminal/dist/Brisa-<versión>.dmg firmado y notarizado
```

Sube el DMG al release `v<versión>` y actualiza `version` en `website/src/config.ts`.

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
