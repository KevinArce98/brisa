# Brisa

Terminal ligera para macOS, escrita en Swift sobre [SwiftTerm](https://github.com/migueldeicaza/SwiftTerm). Trae integrado lo que normalmente se instala aparte: atajos de edición tipo Warp, sugerencias, resaltado de sintaxis, prompt con git y búsqueda de historial. No instala nada en el sistema ni toca tu `.zshrc`.

## Requisitos

- macOS 13 o superior
- zsh (el shell por defecto de macOS)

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
- Búsqueda en pantalla (Cmd+F), Cmd+clic para abrir rutas, imágenes en línea con `imgcat`.
- Aviso al cerrar con comandos en ejecución, confirmación al pegar texto riesgoso, notificación al terminar comandos largos.
- Ajustes (Cmd+,) para tema, fuente, cursor, opacidad y atajos. Se guardan en `~/.config/brisa/config.json`.

## Estructura

- `terminal/`: la app de macOS (Swift).
- `website/`: el sitio web.

## Compilar

```bash
cd terminal
./scripts/build-app.sh        # terminal/dist/Brisa.app
./scripts/build-dmg.sh        # terminal/dist/Brisa-<versión>.dmg firmado y notarizado
```

`build-app.sh` firma con un certificado "Developer ID Application" si lo encuentra en el Llavero y notariza con el perfil de `notarytool` llamado `brisa`. Para compilar rápido sin notarizar: `BRISA_SKIP_NOTARIZE=1 ./terminal/scripts/build-app.sh`.

## Licencia

Brisa se distribuye bajo la [GNU General Public License v3.0](LICENSE).

## Créditos

- [SwiftTerm](https://github.com/migueldeicaza/SwiftTerm), MIT
- [zsh-autosuggestions](https://github.com/zsh-users/zsh-autosuggestions), MIT
- [zsh-syntax-highlighting](https://github.com/zsh-users/zsh-syntax-highlighting), BSD 3-Clause
- [DM Mono](https://github.com/googlefonts/dm-mono), SIL Open Font License 1.1

Las licencias completas están en `terminal/Resources/licenses/`.
