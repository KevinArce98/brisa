# Brisa: qué sigue

Lista de trabajo pendiente después de la auditoría de diciembre de 2026 y del PR #42 (arreglos de bugs y vulnerabilidades, mergeado en `77f920d`). Marca cada casilla al terminarla.

Tamaño estimado: **S** (horas), **M** (días), **L** (semanas).

---

## 1. Seguridad pendiente

- [x] **Firmar las actualizaciones de Windows y Linux.** Hecho en el PR #45: el actualizador exige `<archivo>.minisig` firmado con la clave de Brisa (minisign 2, SLH-DSA, id `BA6B6D3E30F779AD`) y que la firma nombre el archivo exacto. Al publicar, firma con `./scripts/sign-release.sh` y sube cada `.minisig` junto a su archivo. La clave privada vive solo en `~/.minisign/brisa-update.key`; mantén su respaldo. La firma de código de Windows (Authenticode, SmartScreen) sigue pendiente en la sección 5.
- [x] **Correr `cargo audit` y añadirlo a CI.** Hecho: el workflow `audit.yml` corre `cargo audit` cuando cambian `Cargo.toml` o `Cargo.lock`, y cada lunes, porque salen avisos nuevos sin tocar el código. Falla solo con vulnerabilidades, y hoy no hay ninguna. `owned_ttf_parser` pasó de 0.25.1 (yanked) a 0.25.3. Quedan avisos que no hacen fallar CI: `lru` 0.16.4 es unsound en `LruCache::pop()` y llega por `glyphon` 0.12, que no tiene versión más nueva; `ttf-parser`, `zvariant`, `zvariant_derive` y `zbus_names` no tienen mantenimiento. Revisarlos cuando `glyphon`, `winit` o `accesskit` publiquen versiones nuevas.
- [x] **`git status` del prompt en repos hostiles.** Hecho: el prompt de zsh, bash y PowerShell desactiva los filtros `clean` y `process` que vienen de la config del repo (`local` o `worktree`) antes de `git status`, además de `core.fsmonitor`. Los filtros de la config global, como Git LFS, siguen funcionando. Si el nombre del filtro no se puede desactivar, no se muestra el estado de git.
- [ ] **`OSC 133;D` falso en shells sin integración** (fish 4 nativo, ssh a otro host, `bash --norc`). Puede marcar un comando como terminado. Sin token no se puede autenticar; documentarlo como limitación conocida o pedir el token también ahí cuando la integración de Brisa está activa en el remoto. (S para documentar)

## 2. Calidad y CI

- [x] **Añadir a CI clippy, fmt, `--locked` y MSRV.** Hecho: clippy con `-D warnings` en macOS, Windows y Linux, `cargo fmt --check`, `cargo test --locked` y builds de release con `--locked`. `rust-version = "1.92"` es el mínimo que piden las dependencias, y un job compila con esa versión.
- [x] **Limpiar los avisos de clippy y formatear el repo.** Hecho: los 31 avisos de macOS y 5 más que solo salían al compilar para Windows. `rustfmt.toml` usa `max_width = 140` y `use_small_heuristics = "Max"` para respetar las líneas largas del repo.
- [ ] **Pruebas de fish y PowerShell en CI.** Hoy solo se prueban zsh y bash (zsh solo en Linux). Instalar fish y pwsh en los runners. (S–M)
- [ ] **Fuzzer permanente del núcleo VT** en el repo (por ejemplo `cargo fuzz` o una prueba con semillas aleatorias): bytes aleatorios, tamaños desde 2x1, resize, selección y búsqueda, buscando pánicos y bucles. Durante la auditoría se usó uno temporal. (M)
- [ ] **Recuperar cobertura de las pruebas diferenciales.** El generador dejó de producir `ESC c`, ED 1, DCH mayor que 1 y algunos casos de caracteres anchos y regiones, porque ahí Brisa ahora es correcto y alacritty no. Añadir snapshots nativos (`*.native.snap`) que cubran esos casos sin comparar con alacritty. (S–M)
- [ ] **Mover la memoria de sesión a un campo de `App`.** Hoy es un `thread_local` en `app/persistence.rs`. (S)

## 3. Funcionalidad incompleta

- [ ] **Protocolo de teclado kitty completo:** flag 2 (eventos de soltar y repetir), flag 4 (teclas alternativas), flag 8 (todas las teclas como escape) y flag 16 (texto asociado). Hoy solo se codifica el flag 1, y se reporta solo ese. (M)
- [ ] **Dibujar los subrayados curly, dotted y dashed.** Se parsean (SGR 4:3, 4:4, 4:5) pero se dibujan como subrayado simple. Lo usan Neovim y helix para errores. (S–M)
- [ ] **Avisar cuando una imagen no se puede decodificar**, en vez de descartarla sin decir nada. (S)
- [ ] **Menú de completado en bash con nombres que no son UTF-8:** aplicar la misma codificación que ya tiene zsh. (S)
- [ ] **Restaurar la sesión al cerrar la última pestaña con un atajo.** Hoy cuenta como terminar la sesión; cerrar la ventana con el botón sí se restaura. Decidir el comportamiento y unificarlo. (S)
- [ ] **Diálogos de Run y Open Link:** si la ventana se achica, hoy se rechaza la acción. Mejor volver a partir el texto en líneas y redibujar. (S)

## 4. Probar en vivo

- [ ] IME con chino, japonés y coreano (texto en composición y ventana de candidatos).
- [ ] La app real en Windows: arrastrar archivos con PowerShell y cmd, actualizador y su rollback, rutas UNC, `match_directory`.
- [ ] La app real en Linux: Wayland, X11, `xdg-mime`, enlaces de `ls --hyperlink`.
- [ ] Integración de fish (no estaba instalado durante la auditoría).
- [ ] zsh-vi-mode y otros plugins que rehacen keymaps (limpiar la línea, Ctrl+R, widgets).
- [ ] bash 5 con `HISTCONTROL=ignoredups` y `set -E` con trap ERR (CI lo cubre en Linux; probar también a mano).

---

## 5. Funciones nuevas: prioridad alta

Comparación con Ghostty 1.4, kitty 0.51, WezTerm, iTerm2 3.7, Warp, Alacritty 0.17, Windows Terminal 1.25, foot, Rio y Wave.

- [ ] **Búsqueda con regex** y opción de mayúsculas/minúsculas. Ya hay motor de regex en el proyecto. (S)
- [ ] **Notificación de cambio claro/oscuro**, modo 2031 y `CSI ?996n`. Neovim y helix cambian de tema solos; Brisa ya sigue la apariencia del sistema. (S)
- [ ] **Salida sincronizada, modo 2026:** diferir el dibujo mientras el modo está activo, con un tiempo máximo. Hoy DECRQM responde 2 (no soportado). (S–M)
- [ ] **Barra de desplazamiento con marcas** de comandos fallidos y de prompts. (S)
- [ ] **Encabezado de comando fijo** al desplazar una salida larga, para ver qué comando la produjo. Los bloques ya existen. (S–M)
- [ ] **Modo hints / quick select:** copiar con el teclado una URL, ruta, hash de git o IP que esté en pantalla. Reutiliza la detección de enlaces. (M)
- [ ] **Agrupación de grafemas, modo 2027:** ancho correcto de emoji con ZWJ, VS16 y banderas. Hoy cada código se mide por separado. (M)
- [ ] **Glifos propios de box-drawing, bloques y Powerline**, sin huecos con cualquier fuente o interlineado. (M)
- [ ] **Ligaduras y `font-features` configurables** (`calt`, `ss01`…), con forma de dibujado consciente de las celdas. (M)
- [ ] **Gráficos kitty:** imágenes para yazi, previsualizaciones de fzf, ranger y gráficos en la terminal. Hoy solo OSC 1337 de iTerm2. (L)
- [ ] **Paneles con el teclado:** redimensionar, intercambiar e igualar tamaños (verificar qué existe ya). (S)
- [ ] **Distribución:** Homebrew cask, winget y scoop. (S)
- [ ] **Firma de código en Windows** para que SmartScreen no avise. Requiere un certificado a tu nombre; revisar SignPath Foundation, que firma gratis proyectos de código abierto. (S + costo o solicitud)

## 6. Funciones nuevas: prioridad media

- [ ] **Modo vi / copia:** seleccionar y copiar solo con el teclado. (M)
- [ ] **Sixel.** (M)
- [ ] **modifyOtherKeys.** (S)
- [ ] **Consultas de capacidades:** XTVERSION, XTGETTCAP, DA3 y DECRQSS. (S)
- [ ] **Terminfo propio** (`xterm-brisa`) que anuncie undercurl, truecolor y salida sincronizada, y que se envíe por ssh. Mantener `xterm-256color` como respaldo. (S–M)
- [ ] **Integración ssh:** prompt, bloques y carpeta actual en el servidor remoto. (M)
- [ ] **Otros modos:** 2048 (redimensión en banda), ratón 1016 (coordenadas en píxeles), pantalla alterna 47 y 1047, DECSTR, DECSLRM, overline y blink. (S cada uno)
- [ ] **Atenuar los paneles sin foco.** (S)
- [ ] **Mover paneles y pestañas entre ventanas** arrastrando. (M)
- [ ] **Espacios de trabajo con nombre** y layouts guardados por proyecto. (M)
- [ ] **Atajos encadenados o tecla líder**, al estilo tmux. (M)
- [ ] **Atajo que envía texto o una secuencia de escape** arbitraria (verificar si ya cubre `snippet:`). (S)
- [ ] **CLI más amplia:** enviar texto a un panel, leer su salida y listar paneles, útil para scripts y agentes. (M)
- [ ] **Abrir el scrollback o la última salida en el editor o pager.** (S)
- [ ] **Guardar la sesión en un archivo y exportar a HTML o ANSI.** (S)
- [ ] **Snippets con parámetros**, que piden valores antes de ejecutarse. (S)
- [ ] **Estado de agentes en las pestañas**, como iTerm2 3.7 y el OSC 7501 de Ghostty. (S)
- [ ] **Más temas incluidos** y **contraste mínimo**. (S)
- [ ] **Builds ARM64** para Windows y Linux. (S–M)
- [ ] **Paquetes Linux:** .deb, .rpm, AppImage, Flatpak y AUR. (M)
- [ ] **Integración con nushell** y paridad completa en fish (sugerencias, resaltado, prompt). (M)
- [ ] **Render por software sin GPU** (máquinas virtuales, escritorio remoto): verificar qué pasa hoy y añadir respaldo. (S–M)
- [ ] **Confirmar enlaces OSC 8 cuyo texto no coincide con el destino**, y avisar de dominios con caracteres engañosos. (S)

## 7. Funciones nuevas: prioridad baja

- [ ] Shaders personalizados, estela de cursor y scroll suave.
- [ ] Imagen o desenfoque de fondo.
- [ ] Texto de derecha a izquierda (BiDi).
- [ ] Color de gama amplia (P3).
- [ ] OSC 22 (forma del puntero), OSC 99 (notificaciones de kitty) y OSC 66 (tamaño de texto).
- [ ] Modo control de tmux (`tmux -CC`).
- [ ] Triggers: regex que resalta o ejecuta una acción.
- [ ] Grupos de pestañas.
- [ ] Plugins o scripting (Lua).
- [ ] Fuera del enfoque de Brisa: IA, notebooks y sincronización en la nube.

---

## Orden sugerido

1. CI con clippy, fmt, `--locked` y `cargo audit`, y la limpieza de avisos. Hecho.
2. Búsqueda con regex, modos 2031 y 2026, barra de desplazamiento con marcas.
3. Encabezado de comando fijo y modo hints.
4. Grafemas, box-drawing y ligaduras.
5. Distribución (Homebrew, winget) y firma de código en Windows. La firma de actualizaciones ya está hecha.
6. Gráficos kitty.

## Lo que Brisa ya hace mejor que la mayoría

Para no perderlo de vista al priorizar:

- Edición de línea, sugerencias y resaltado sin tocar los dotfiles, en zsh, bash y PowerShell; solo Warp es comparable.
- Selección y edición de la línea de comandos con el ratón.
- Notificación al terminar un comando y soporte de lector de pantalla en los tres sistemas.
- Abrir `archivo:línea:columna` en el editor.
- Hosts SSH e historial en la paleta, y enlaces `brisa://` con confirmación.
- Ajustes con interfaz y JSON que se recarga solo (Ghostty y Alacritty no tienen interfaz).
- Rendimiento y memoria: el núcleo propio va entre 2.3x y 6x más rápido que alacritty_terminal en las mediciones de diciembre, con unos 16.6 MB por panel con el scrollback lleno.
