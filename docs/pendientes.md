# Brisa: qué sigue

Lista de trabajo pendiente después de la auditoría de diciembre de 2026 y del PR #42 (arreglos de bugs y vulnerabilidades, mergeado en `77f920d`). Marca cada casilla al terminarla. Lo marcado en las secciones 1 a 3 y los cuatro primeros ítems de la sección 5 salieron en la 1.1.0, publicada el 16 de diciembre de 2026; los pasos 3 a 6 del orden sugerido van en la versión siguiente.

Tamaño estimado: **S** (horas), **M** (días), **L** (semanas).

---

## 1. Seguridad pendiente

- [x] **Firmar las actualizaciones de Windows y Linux.** Hecho en el PR #45: el actualizador exige `<archivo>.minisig` firmado con la clave de Brisa (minisign 2, SLH-DSA, id `BA6B6D3E30F779AD`) y que la firma nombre el archivo exacto. Al publicar, firma con `./scripts/sign-release.sh` y sube cada `.minisig` junto a su archivo. La clave privada vive solo en `~/.minisign/brisa-update.key`, protegida con contraseña, así que el script la pide al firmar; mantén su respaldo. La 1.1.0 es el primer release con `.minisig`. La firma de código de Windows (Authenticode, SmartScreen) sigue pendiente en la sección 5.
- [x] **Correr `cargo audit` y añadirlo a CI.** Hecho: el workflow `audit.yml` corre `cargo audit` cuando cambian `Cargo.toml` o `Cargo.lock`, y cada lunes, porque salen avisos nuevos sin tocar el código. Falla solo con vulnerabilidades, y hoy no hay ninguna. `owned_ttf_parser` pasó de 0.25.1 (yanked) a 0.25.3. Quedan avisos que no hacen fallar CI: `lru` 0.16.4 es unsound en `LruCache::pop()` y llega por `glyphon` 0.12, que no tiene versión más nueva; `ttf-parser`, `zvariant`, `zvariant_derive` y `zbus_names` no tienen mantenimiento. Revisarlos cuando `glyphon`, `winit` o `accesskit` publiquen versiones nuevas. Revisado el 18 de diciembre de 2026: siguen sin versión que los quite. glyphon 0.12.0 es la última y pide `lru` 0.16, cosmic-text 0.19 sigue con `ttf-parser`, y accesskit_unix 0.24.2 sigue con zbus 5 (los otros tres crates se fusionaron en zbus 6). El aviso de `lru` no aplica a Brisa: necesita `catch_unwind` y una clave cuyo `Drop` entre en pánico dentro de `LruCache::pop()`, y glyphon solo llama `pop_lru` con claves de datos simples, mientras que la app no usa `catch_unwind` fuera de las pruebas.
- [x] **`git status` del prompt en repos hostiles.** Hecho: el prompt de zsh, bash y PowerShell desactiva los filtros `clean` y `process` que vienen de la config del repo (`local` o `worktree`) antes de `git status`, además de `core.fsmonitor`. Los filtros de la config global, como Git LFS, siguen funcionando. Si el nombre del filtro no se puede desactivar, no se muestra el estado de git.
- [x] **`OSC 133;D` falso en shells sin integración.** Hecho: SECURITY.md lo documenta como limitación conocida, con lo que puede y no puede hacer un marcador falso. Al escribir las pruebas de fish salió un problema real: fish 4 y los temas de prompt escriben su propio `133;A` junto al de Brisa, eso movía el comando a otro bloque y un `133;D` falso lo daba por terminado aunque el shell tuviera la integración. Ahora todo `133;A` antes de que empiece el comando pertenece al mismo prompt.

- [x] **Rutas de red en Windows.** Hecho en la 1.3.0: la salida de un programa (gráficos kitty con `t=f` o `t=t`) y los enlaces `brisa://` podían nombrar `\\servidor\recurso`, y Windows se identifica ante ese servidor al mirar la ruta. `opener::is_network_path` reconoce ahora también `\??\UNC\`. Cualquier ruta que llegue de la salida de un programa debe pasar por ahí antes de tocar el disco. Falta comprobarlo a mano en Windows; la prueba de CI usa `\\localhost\C$`.
- [x] **Secuencias de escape en el nombre de una carpeta.** Hecho en la 1.3.0 para el prompt de bash; zsh ya las neutralizaba.
- [ ] **`CSI 65535 b` sin límite.** Nueve bytes escriben 65 535 celdas, así que un archivo de 1 MB ocupa la CPU cerca de un minuto. Limitarlo a una pantalla. (S)
- [ ] **Salida pequeña que ocupa mucha memoria.** `CSI 22 t` + `CSI 23 t` encola una copia del título (hasta 4 KB) por cada 10 bytes, y las respuestas a consultas se acumulan si el programa no las lee. (S)

## 2. Calidad y CI

- [x] **Añadir a CI clippy, fmt, `--locked` y MSRV.** Hecho: clippy con `-D warnings` en macOS, Windows y Linux, `cargo fmt --check`, `cargo test --locked` y builds de release con `--locked`. `rust-version = "1.92"` es el mínimo que piden las dependencias, y un job compila con esa versión.
- [x] **Limpiar los avisos de clippy y formatear el repo.** Hecho: los 31 avisos de macOS y 5 más que solo salían al compilar para Windows. `rustfmt.toml` usa `max_width = 140` y `use_small_heuristics = "Max"` para respetar las líneas largas del repo.
- [x] **Pruebas de fish y PowerShell en CI.** Hecho: pruebas de fish en `shell_tests.rs` (marcas y estado de los comandos, carpeta actual, marcadores falsos, `brisa` en el PATH y teclas privadas), con fish instalado en el runner de Linux. PowerShell ya corría en Windows (28 pruebas). Quedan fuera fish en macOS (instalarlo con Homebrew cuesta minutos de CI) y PowerShell en Linux y macOS (las pruebas usan rutas de Windows).
- [x] **Fuzzer permanente del núcleo VT.** Hecho: `random_input_never_panics_or_hangs` en `src/emulator/fuzz.rs`, con 150 casos por defecto y `BRISA_FUZZ_CASES` y `BRISA_FUZZ_SEED` para más casos o para repetir uno. 50 000 casos no encontraron pánicos ni bucles.
- [x] **Recuperar cobertura de las pruebas diferenciales.** Hecho: siete casos nuevos con `*.native.snap` y `BRISA_UPDATE_NATIVE_SNAPSHOTS=1` para escribirlos. La lista está en `tests/vt/README.md`.
- [x] **Mover la memoria de sesión a un campo de `App`.** Hecho: `App::session_memory`.
- [x] **Búsqueda lenta en líneas partidas muy largas.** Hecho: la búsqueda hacia arriba que copiamos de alacritty usaba dos DFA inversos y devolvía coincidencias solapadas que se acortaban de a una celda, así que cada paso volvía a recorrer la línea lógica entera. Ahora busca hacia arriba con las mismas coincidencias hacia adelante que se resaltan: recorre cada línea lógica una vez y se queda con la última antes del origen, así que desde dentro de una palabra va a la coincidencia anterior entera y no a un pedazo. `RegexSearch` construye dos autómatas en vez de cuatro. Además, una vez encontrada una coincidencia, el DFA sigue a lo sumo 256 celdas buscando una más larga o de mayor prioridad, lo que acota patrones como `d+e|d` sobre una racha larga de `d`. Ya no seguimos a alacritty en esos dos puntos; hacia abajo y en el resaltado las pruebas siguen comparando con alacritty, y hacia arriba comparan con la última coincidencia por línea lógica. El caso de `CSI 65535 b` baja de 23 a 63 s a 30 ms en debug; en una línea de 2 millones de celdas (200 columnas por 10 000 líneas) los patrones comunes tardan menos de 60 ms en release, sin memoria extra, y `d+e|d` 1,4 s en el peor caso. El fuzzer pasa con 30 000 casos y con las semillas 16947 y 2635. De paso se corrigieron errores heredados de alacritty: `^`, `\A` y `\b` ya no valen al comienzo de cada recorrido del DFA sino solo al inicio de la línea lógica (`^.` resaltaba todo lo que seguía a una coincidencia), y `$` ya no vale al final de un rango que corta la línea; no se detectaba el salto de línea cuando la línea siguiente empieza con un carácter ancho, ni en terminales de 2 columnas; y una coincidencia que acababa en la mitad derecha de un carácter ancho pasaba el final del rango y daba la vuelta al búfer. Las pruebas comparan ahora con el regex de regex-automata sobre el texto de cada línea lógica, y con alacritty solo los patrones que pueden coincidir vacíos. (M)

## 3. Funcionalidad incompleta

- [x] **Protocolo de teclado kitty completo.** Hecho en `src/kitty_keyboard.rs`: flags 2, 4, 8 y 16, con eventos de soltar enviados al panel que recibió la tecla. No se reportan los bits de Caps Lock y Num Lock (winit no da su estado), y las teclas del teclado numérico solo usan sus códigos propios con el flag 8.
- [x] **Dibujar los subrayados curly, dotted y dashed.** Hecho, y la sesión guardada los conserva. Falta verlos en pantalla en las tres plataformas.
- [x] **Avisar cuando una imagen no se puede decodificar.** Hecho: queda un aviso en la terminal, en el idioma de la app.
- [x] **Menú de completado en bash con nombres que no son UTF-8.** Hecho: los bytes que no son ASCII viajan como `%XX`. La prueba corre en CI con bash 5.
- [x] **Restaurar la sesión al cerrar la última pestaña con un atajo.** Hecho: cerrar la última pestaña cuenta como cerrar la ventana. Si los shells salen solos, no se restaura.
- [x] **Diálogos de Run y Open Link.** Hecho: el texto se vuelve a partir al cambiar el tamaño, la escala o la fuente. Si ya no cabe entero, la acción se sigue rechazando.

## 4. Probar en vivo

- [ ] IME con chino, japonés y coreano (texto en composición y ventana de candidatos).
- [ ] La app real en Windows: arrastrar archivos con PowerShell y cmd, actualizador y su rollback, rutas UNC, `match_directory`.
- [ ] La app real en Linux: Wayland, X11, `xdg-mime`, enlaces de `ls --hyperlink`.
- [ ] Integración de fish (no estaba instalado durante la auditoría).
- [ ] zsh-vi-mode y otros plugins que rehacen keymaps (limpiar la línea, Ctrl+R, widgets).
- [ ] bash 5 con `HISTCONTROL=ignoredups` y `set -E` con trap ERR (CI lo cubre en Linux; probar también a mano).
- [ ] Actualizar de 1.0.0 a 1.1.0 desde la app en macOS, Windows y Linux. La 1.0.0 solo comprueba el SHA-256; la primera actualización que exige la firma minisign es la siguiente a 1.1.0, así que probarla en Windows y Linux al publicar esa.
- [ ] Subrayados curly, dotted y dashed en pantalla en las tres plataformas, con Neovim o Helix.
- [ ] Ligaduras con Fira Code o JetBrains Mono (no había ninguna instalada al probar), con `"ligatures": false` y con `features`, en las tres plataformas.
- [ ] Encabezado fijo, quick select y glifos propios de box-drawing en Windows y Linux, con escala 1x y 2x. En macOS se vieron bien en la build de desarrollo.
- [ ] Gráficos kitty con yazi, ranger, `kitten icat` (también con un GIF animado), `chafa -f kitty`, `timg` y fzf. El demo propio se vio bien en macOS (2x) y Linux (1x, Xvfb con GL); con Vulkan por software (lavapipe) en Xvfb la ventana quedó negra.
- [ ] Intercambiar e igualar paneles con el teclado en Windows y Linux (en macOS se probó en la app).
- [ ] De la 1.3.0, en Windows y Linux: pegar en la paleta y en la búsqueda, seleccionar arrastrando fuera del panel, las marcas de estado en las pestañas y abrir la última salida en el editor.
- [x] `brew install --cask kevinarce98/brisa/brisa` desde `main` (con `brew trust`) y `scoop install brisa/brisa` en Windows: instalan, enlazan `brisa` y Scoop crea el atajo del menú Inicio.
- [ ] Emoji con VS16 en modo 2027: la celda ya mide 2, pero ❤️ se dibuja con el corazón de texto porque la fuente de respaldo no respeta VS16. Ver si cosmic-text puede elegir la fuente de emoji en ese caso.

---

## 5. Funciones nuevas: prioridad alta

Comparación con Ghostty 1.4, kitty 0.51, WezTerm, iTerm2 3.7, Warp, Alacritty 0.17, Windows Terminal 1.25, foot, Rio y Wave.

- [x] **Búsqueda con regex y opción de mayúsculas/minúsculas.** Hecho: botones `.*` y `Aa` en la barra de búsqueda, y Alt+R y Alt+C mientras se escribe. Un patrón inválido muestra "inválida" en lugar del conteo, y la siguiente búsqueda empieza con las mismas opciones.
- [x] **Notificación de cambio claro/oscuro, modo 2031 y `CSI ?996n`.** Hecho: el tema cuenta como oscuro según el brillo de su fondo, y el aviso llega a todos los paneles de la ventana cuando cambia el tema.
- [x] **Salida sincronizada, modo 2026.** Hecho: cada panel muestra su último cuadro completo mientras el modo está activo, con un límite de 150 ms, y DECRQM informa el modo.
- [x] **Barra de desplazamiento con marcas.** Hecho: en el borde derecho de cada panel con historial, con una marca por prompt y una roja por comando fallido; clic o arrastre para moverse. Las marcas se recalculan cuando cambia la pantalla, como mucho cada 250 ms.
- [x] **Encabezado de comando fijo.** Hecho: cuando el prompt sale de la vista, una barra arriba del panel muestra el comando de la salida que está debajo, con marca roja si falló; un clic lleva al prompt. Ajuste "Fijar el comando sobre su salida" (`sticky_command_header`). Tapa la primera fila de la salida.
- [x] **Modo hints / quick select.** Hecho en `src/hints.rs`: Cmd+Shift+Space (Ctrl+Shift+Space en Windows y Linux) etiqueta URLs, rutas, hashes de git e IPs visibles; la letra copia y la mayúscula copia y pega. Usa la regex del núcleo, no la detección de enlaces, para seguir las filas partidas.
- [x] **Agrupación de grafemas, modo 2027.** Hecho en el núcleo con `unicode-segmentation`: con el modo activo, ZWJ, banderas, keycaps, tonos de piel y VS16 van en una celda del ancho correcto. Apagado por defecto (`grapheme_clustering` lo enciende); DECRQM lo informa. VS15 no angosta la celda, y un grafema que se ensancha en la última columna queda angosto.
- [x] **Glifos propios de box-drawing, bloques y Powerline.** Hecho en `src/boxdraw.rs`: U+2500–U+259F y U+E0B0–U+E0BF se rasterizan al tamaño exacto de la celda como glifos propios de glyphon. Braille y Legacy Computing siguen saliendo de la fuente.
- [x] **Ligaduras y `font-features` configurables.** Hecho: `"font": {"ligatures": false, "features": ["ss01", "cv05=2", "-zero"]}` y casilla "Ligaduras" en Ajustes. Un tramo cuyos glifos se salen de la grilla se dibuja celda por celda, y la celda del cursor se forma sola. `set_monospace_width` de cosmic-text 0.19 no sirve para esto: mezcla píxeles con em y no redondea a múltiplos de la celda.
- [x] **Gráficos kitty.** Hecho en `src/kitty_graphics.rs`: el filtro del stream captura `ESC _ G`, guarda las imágenes por pantalla (principal y alterna) y manda al núcleo una OSC privada (7771) que marca las celdas con la imagen sin borrar el texto ni tocar el cursor guardado del programa. Formatos PNG, RGB y RGBA, zlib, envío en trozos, archivo, archivo temporal y memoria compartida (no en Windows), `a=t/T/p/q/d`, recorte, tamaño en celdas, desplazamiento dentro de la celda, `C=1`, borrado por id, número, rango e índice z, y marcadores Unicode (`U=1`). Las respuestas salen como `ShellEvent::Reply` antes que la de DA1, así la detección de yazi y ranger funciona. Animaciones (`a=f/a/c`) hechas el 18 de diciembre de 2026: cada imagen guarda sus cuadros (el 1 es la imagen original), `a=f` pinta un cuadro nuevo sobre un color de fondo o sobre otro cuadro, o edita uno existente, `a=c` copia un rectángulo de un cuadro a otro, y `a=a` cambia el estado (detenida, cargando, en marcha), las vueltas, la duración de un cuadro y el cuadro actual. Como en kitty, el cuadro raíz empieza sin duración y los nuevos duran 40 ms. El registro kitty vive ahora junto al `ImageStore` en `images::Images`, bajo el mismo lock, y la app avanza los cuadros desde `about_to_wait`, solo en paneles visibles; cada cambio de cuadro vuelve a componer las colocaciones con el mismo id de imagen, y el renderer vuelve a subir la textura cuando cambia el `Arc`. Borrado por posición (`d=c/p/q/x/y` y mayúsculas) hecho el mismo día: el filtro no ve la grilla, así que manda al núcleo otra OSC privada (7772) con las colocaciones candidatas; el núcleo busca cuáles marcan la celda, columna o fila y lo informa con `Event::DeleteImages`, que `terminal.rs` aplica antes de mandar el evento a la app. Falta borrar cuadros sueltos (`d=f/F`), y probar las animaciones con `kitten icat` sobre un GIF real; un demo propio se vio bien en macOS. Probado en macOS y en Linux (Docker con Xvfb). En Windows el ConPTY del sistema descarta las secuencias APC (visto el 17 de diciembre de 2026 en un runner con Windows build 26100), así que el zip trae el `conpty.dll` y `OpenConsole.exe` de Microsoft (paquete NuGet Microsoft.Windows.Console.ConPTY 1.25.261109001, MIT), que sí las dejan pasar. También responde `CSI 16 t`.
- [x] **Paneles con el teclado.** Redimensionar ya existía (Ctrl+Cmd+flechas). Ahora `swap_pane_*` (Ctrl+Opción+Cmd+flechas en macOS, sin atajo en Windows y Linux) y `equalize_panes` (Ctrl+Cmd+= y Ctrl+Alt+=), en la paleta, el menú Shell y Ajustes.
- [x] **Distribución.** El repo sirve de tap de Homebrew (`Casks/brisa.rb`) y de bucket de Scoop (`bucket/brisa.json`); los manifiestos de winget están en `packaging/winget`. `terminal/scripts/update-packages.sh <versión>` los pone al día con los SHA-256 del release publicado. La guía está en `packaging/README.md`. Homebrew oficial y Scoop Extras piden más estrellas, así que por ahora van en el repo.
- [x] **Gráficos kitty en Windows.** `scripts/package.sh` mete en el zip el `conpty.dll` y `OpenConsole.exe` de Microsoft, verificados contra el SHA-512 que publica NuGet, y `conpty.rs` los carga. El actualizador espera a que se cierren esos `OpenConsole.exe` antes de cambiar la carpeta. Para subir de versión, cambia `conpty_version` y `conpty_sha512` en el script (el hash está en el catálogo de NuGet).
- [x] **Paquete en winget-pkgs.** Hecho: microsoft/winget-pkgs#509834 (Brisa 1.1.0, desde el fork `KevinArce98/winget-pkgs`) se fusionó el 1 de enero de 2027. Hasta enviar otra versión, winget ofrece la 1.1.0. Envía la 1.3.0 directamente, no la 1.2.1, que tiene el problema de seguridad en Windows descrito abajo. Las versiones siguientes se envían con `komac submit packaging/winget` o `wingetcreate submit`. (S)
- [ ] **Firma de código en Windows** para que SmartScreen no avise. SignPath Foundation rechazó la solicitud el 18 de diciembre de 2026 por falta de visibilidad pública (estrellas, forks, artículos); aceptan otra cuando el proyecto sea más conocido. Por ahora Brisa no firma en Windows. Los pasos de SignPath siguen en el workflow, apagados hasta que exista la variable `SIGNPATH_ORGANIZATION_ID`, y sirven también con un plan pago de SignPath. Otras opciones evaluadas: el certificado Open Source de Certum (€69, tarjeta física, se firma en local) y Azure Artifact Signing (en la nube, de pago mensual). (S + costo o nueva solicitud)

## 6. Funciones nuevas: prioridad media

- [ ] **Modo vi / copia:** seleccionar y copiar solo con el teclado. (M)
- [ ] **Sixel.** (M)
- [x] **modifyOtherKeys.** Hecho en la 1.3.0, niveles 1 y 2. Comprobado con Vim 9.1; falta probarlo dentro de tmux.
- [x] **Consultas de capacidades:** XTVERSION, XTGETTCAP y DECRQSS. Hecho en la 1.3.0. Las respuestas nunca repiten lo que envió el programa. Falta DA3, y probar Neovim (subrayado curvo, color y portapapeles por ssh).
- [ ] **Terminfo propio** (`xterm-brisa`) que anuncie undercurl, truecolor y salida sincronizada, y que se envíe por ssh. Mantener `xterm-256color` como respaldo. (S–M)
- [ ] **Integración ssh:** prompt, bloques y carpeta actual en el servidor remoto. (M)
- [ ] **Otros modos:** 2048 (redimensión en banda), ratón 1016 (coordenadas en píxeles), pantalla alterna 47 y 1047, DECSTR, DECSLRM, overline y blink. (S cada uno)
- [x] **Atenuar los paneles sin foco.** Ya existía (`dim_unfocused`, 28 %), sin ajuste para cambiarlo.
- [ ] **Mover paneles y pestañas entre ventanas** arrastrando. (M)
- [ ] **Espacios de trabajo con nombre** y layouts guardados por proyecto. (M)
- [ ] **Atajos encadenados o tecla líder**, al estilo tmux. (M)
- [x] **Atajo que envía texto o una secuencia de escape.** Ya existía como `send:`; documentado en la 1.3.0.
- [ ] **CLI más amplia:** enviar texto a un panel, leer su salida y listar paneles, útil para scripts y agentes. (M)
- [x] **Abrir la última salida en el editor.** Hecho en la 1.3.0 (`open_last_output`). Falta el scrollback entero.
- [ ] **Guardar la sesión en un archivo y exportar a HTML o ANSI.** (S)
- [ ] **Snippets con parámetros**, que piden valores antes de ejecutarse. (S)
- [x] **Estado de agentes en las pestañas** (OSC 7501, revisión 0.4). Hecho en la 1.3.0 en `src/program_status.rs`. Avisa solo cuando un programa empieza a esperar. Falta verlo con Claude Code 2.1.295 o posterior.
- [x] **Reabrir la pestaña cerrada.** Hecho en la 1.3.0 (`src/app/closed_tabs.rs`).
- [ ] **Más temas incluidos** y **contraste mínimo**. (S)
- [ ] **Builds ARM64** para Windows y Linux. (S–M)
- [ ] **Paquetes Linux:** .deb, .rpm, AppImage, Flatpak y AUR. (M)
- [ ] **Integración con nushell** y paridad completa en fish (sugerencias, resaltado, prompt). (M)
- [ ] **Render por software sin GPU** (máquinas virtuales, escritorio remoto): verificar qué pasa hoy y añadir respaldo. (S–M)
- [ ] **Confirmar enlaces OSC 8 cuyo texto no coincide con el destino**, y avisar de dominios con caracteres engañosos. (S)

### Defectos encontrados el 1 de enero de 2027, sin arreglar

Salieron de leer el código; confírmalos antes de tocarlos.

- [ ] En PowerShell, repetir el mismo comando quizá deja el segundo sin bloque ni estado, porque PSReadLine no llama a `AddToHistoryHandler` con una línea repetida. (S–M)
- [ ] En Windows y Linux, cerrar la última ventana normal cierra la terminal rápida sin preguntar, aunque tenga un comando corriendo. (S)
- [ ] El aviso de una terminal rápida oculta la muestra fuera de la pantalla (`reveal_pane` no llama a `show_quick`). (S)
- [ ] La coincidencia actual de la búsqueda se corre mientras llega salida. (S–M)
- [ ] Shift+Inicio, Fin, RePág y AvPág no llegan a los programas de pantalla completa. (S)
- [ ] En Linux no hay selección primaria ni pegado con el botón central. (S–M)
- [ ] El movimiento del ratón se informa aunque no cambie de celda. (S)
- [ ] Un snippet que no se puede ejecutar no avisa, y no respeta "Escribir en todos los paneles". (S)
- [ ] Limpiar la pantalla no libera las imágenes. (S–M)
- [ ] `OSC 4` con 8 colores o más se descarta entera. (S)
- [ ] La paleta usa el historial del primer shell que encuentra, no el del shell en uso. (S)
- [ ] El primer arranque escribe todos los valores por defecto en `config.json`, así que cambiarlos después no llega a quien ya usa Brisa. (S + migración)
- [ ] En zsh, Brisa pisa `menu`, `matcher-list`, `list-colors` y el formato de las descripciones que ponga `.zshrc`. (S)
- [ ] Un `session.json` ilegible se descarta y se reemplaza a los 2 segundos; guardar una copia. (S)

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
2. Búsqueda con regex, modos 2031 y 2026, barra de desplazamiento con marcas. Hecho, en la 1.1.0.
3. Encabezado de comando fijo y modo hints. Hecho.
4. Grafemas, box-drawing y ligaduras. Hecho.
5. Distribución (Homebrew, winget, Scoop). Hecho; falta enviar la 1.3.0 a winget. La firma de Windows está lista en CI y espera la solicitud a SignPath.
6. Gráficos kitty. Hecho, con animaciones y borrado por posición.

## Lo que Brisa ya hace mejor que la mayoría

Para no perderlo de vista al priorizar:

- Edición de línea, sugerencias y resaltado sin tocar los dotfiles, en zsh, bash y PowerShell; solo Warp es comparable.
- Selección y edición de la línea de comandos con el ratón.
- Notificación al terminar un comando y soporte de lector de pantalla en los tres sistemas.
- Abrir `archivo:línea:columna` en el editor.
- Hosts SSH e historial en la paleta, y enlaces `brisa://` con confirmación.
- Ajustes con interfaz y JSON que se recarga solo (Ghostty y Alacritty no tienen interfaz).
- Rendimiento y memoria: el núcleo propio va entre 2.3x y 6x más rápido que alacritty_terminal en las mediciones de diciembre, con unos 16.6 MB por panel con el scrollback lleno.
