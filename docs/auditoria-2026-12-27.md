# Auditoría de Brisa, 27 de diciembre de 2026

Revisión de `main` en `5b7660a` (después del PR #68), de los archivos publicados de la 1.2.0, de los paquetes, de la web y de CI. En `main` pasan las 446 pruebas, y clippy y fmt no dan avisos, así que ninguna prueba actual detecta lo que sigue.

Tamaño estimado, como en `pendientes.md`: **S** (horas), **M** (días), **L** (semanas).

Cada punto dice cómo se comprobó:

- **Reproducido:** falló en una prueba propia o corriendo el shell de verdad.
- **Código:** confirmado leyendo el código o el paquete publicado.
- **Reportado:** salió de la revisión por zonas y nadie lo repitió. Confírmalo antes de arreglarlo.

Nada se probó en Windows ni en un escritorio Linux reales. Las rutas son relativas a `terminal/`.

**Estado:** los 18 puntos con ★ que faltaban están arreglados en la rama `fix/release-1.2.1`, con 25 pruebas nuevas (una necesita fish y dos solo corren en Windows). La suite pasa en macOS y en Ubuntu 22.04, y el código compila sin avisos para Windows. En la app real, con dos pestañas corriendo `sleep`, el uso de CPU bajó de 100 % a 1,4 %. Falta correr las pruebas en Windows, publicar la 1.2.1 y corregir el manifiesto en el PR de winget-pkgs, que sigue con la 1.1.0.

---

## Orden sugerido

1. **1.2.1:** lo marcado con ★. Son arreglos chicos, y varios los nota cualquier usuario el primer día.
2. **Web:** desplegarla después de publicar la 1.2.1, no antes. Hoy ofrece la 1.1.0, y los dos cierres de la 1.2.0 no existen en esa versión.
3. **Lo mediano:** el redimensionado con prompts largos, el registro de fallos y el arranque sin GPU.
4. **Difusión,** cuando lo anterior esté publicado.

---

## 1. Cierres y pérdida de datos

- [ ] ★ **Publicar lo que ya está arreglado en `main`.** El cierre con un menú abierto encima de la terminal (PR #67, desde la 1.2.0) y las marcas falsas de git en el prompt de zsh (PR #68, desde la 1.0.0). (S)
- [x] ★ **Quick Select cierra la app si el panel se angosta.** `Hints::prune` vuelve a leer las posiciones sin compararlas con el número nuevo de columnas. Pasa al dividir el panel con Cmd+D en macOS o al arrastrar el borde de la ventana con las etiquetas a la vista. Desde la 1.2.0. `src/hints.rs:197`. **Reproducido:** `index out of bounds: the len is 50 but the index is 70`. (S)
- [x] ★ **Abrir Brisa con una carpeta reemplaza la sesión guardada.** Con cualquier argumento no se restaura la sesión, y dos segundos después se guarda encima la nueva, de una sola pestaña. En Windows basta "Abrir en Brisa" con la app cerrada; en Linux, `brisa ~/code`. En macOS pasa algo parecido al cerrar la última ventana y volver a abrir desde el Dock. `src/app/mod.rs:287`, `src/app/mod.rs:371`, `src/app/persistence.rs:79`. **Código.** Idea: restaurar primero y abrir la carpeta en una pestaña nueva. (S–M)
- [x] ★ **Un arranque fallido borra la sesión guardada.** Si no hay GPU utilizable o el shell no arranca, Brisa sale y guarda una sesión vacía. En Windows no hay shell de respaldo si el configurado ya no existe. `src/app/tabs.rs:16`, `src/app/tabs.rs:69`, `src/session.rs:213`, `src/shell.rs:208`. **Código.** (S para no borrar, M para avisar y usar otro shell)
- [x] ★ **El actualizador de Linux y Windows reemplaza la carpeta entera donde está `brisa`.** Si alguien copia `brisa` y `resources` a `~/.local/bin`, la actualización borra los demás programas de esa carpeta. En Scoop quitaría `install.json` y `manifest.json`. `src/update.rs:317`, `src/update.rs:449`. **Código;** la revisión corrió el script real en una carpeta de prueba y solo quedaron `brisa` y `resources`. (S)
- [x] ★ **Minimizar en Windows borra casi todo el historial.** Windows informa un tamaño de 0x0 y Brisa lleva el panel a 2x1. `src/app/mod.rs:411`, `src/pane.rs:67`. **Reproducido** con la misma secuencia de tamaños: 8961 líneas quedaron en 265. Idea: ignorar los tamaños en cero. (S)
- [ ] **Cambiar el ancho de un panel borra salida o duplica el prompt.** Si el comando que se escribe, o el prompt de Brisa, ocupa más de una fila, el núcleo une las filas y el shell borra de más. `src/emulator/vt/mod.rs:1585`, `src/emulator/vt/resize.rs:132`, `src/terminal.rs:135`. **Reproducido** con zsh 5.9 y bash 3.2: al pasar de 50 a 100 columnas desaparece la última línea de la salida. Idea: limpiar desde la marca OSC 133 del prompt antes de recalcular. (M)
- [x] **El texto de la pantalla solo se guarda al salir bien.** Arreglado en la 1.3.0: se guarda cada minuto, en segundo plano, si cambió. Tras un cierre forzado o un reinicio de Windows vuelve el texto de la salida anterior. `src/app/mod.rs:544`, `src/app/persistence.rs:79`. **Código.** (M)
- [x] **Un fallo no deja rastro.** Arreglado en la 1.3.0 con `crash.log` (`src/crash.rs`). No hay panic hook ni archivo de registro, y en Windows la salida de error se pierde. Quien sufra un cierre no tiene nada que adjuntar. `src/main.rs`. **Código.** (S–M)

## 2. Consumo

- [x] ★ **Redibuja sin parar mientras corre un comando.** `about_to_wait` pide un cuadro en cada vuelta, así que el límite de 120 ms nunca se aplica. En macOS hace falta tener dos pestañas; en Windows y Linux basta una. Con la ventana tapada nada frena el bucle. `src/app/mod.rs:629`. **Código;** la revisión midió 100 % de un núcleo con un programa mínimo que usa la misma lógica. (S)
- [x] ★ **Cambiar de pestaña con salida corriendo deja un bucle de redibujado.** Los plazos pendientes de un panel oculto (marcas, salida sincronizada, campana visual) solo se limpian al dibujarlo. `src/app/mod.rs:620`, `src/scrollbar.rs:72`. **Reproducido:** el plazo queda vencido para siempre. (S)
- [ ] **Redimensionar es caro.** Cada paso convierte todo el historial, aunque solo cambie la altura. La revisión midió de 7 a 23 ms por paso con 10 000 líneas, y hasta 420 ms y 2,4 GB con 100 000, el máximo de Ajustes. `src/emulator/vt/resize.rs:347`. **Reportado.** (S si solo cambia la altura, M el resto)
- [x] **Demasiados reportes de ratón.** Arreglado en la 1.3.0. Una muesca de la rueda manda tres reportes, así que vim avanza 9 líneas en vez de 3. `src/app/pointer.rs:532`. **Código.** (S)

## 3. Shell

- [x] ★ **En zsh, `cd` dentro de `$(...)`, una tubería o una redirección ensucia la salida.** Los hooks de `chpwd` también corren en subshells e imprimen la OSC 7. `resources/zsh/brisa.zsh:19`, `resources/zsh/directories.zsh:10`. **Reproducido:** `ls $(cd /usr/share/dict && pwd)` falla con `ls: \033]7;file:///usr/share/dict\a/usr/share/dict: No such file or directory`. (S)
- [x] ★ **Ctrl+R falla en zsh con la línea vacía y con caracteres especiales.** Con la línea vacía la búsqueda empieza con un `1`, porque `$query` va sin comillas. Buscar `|`, `*` o `~` no encuentra nada, porque `(b)` escapa dos veces. `resources/zsh/history-search.zsh:67`, `resources/zsh/history-search.zsh:9`, y lo mismo para `z` en `resources/zsh/directories.zsh:59`. **Reproducido.** (S)
- [x] ★ **En una Mac sin herramientas de desarrollo, el prompt llama a git en cada línea.** Ahí `/usr/bin/git` es el aviso de Apple para instalarlas, así que el diálogo puede salir antes de escribir nada y repetirse. bash ya busca `.git` primero. `resources/zsh/prompt.zsh:68`. **Reproducidas** las llamadas fuera de un repositorio; el diálogo no se vio. (S)
- [x] ★ **"Ejecutar el último comando otra vez" puede correr otro.** Los comandos de varias líneas no guardan su texto, y entonces se usa el de un bloque anterior, sin confirmar. El texto también se corta a 2000 caracteres. `src/blocks.rs:88`, `resources/zsh/markers.zsh:8`. **Código.** (S)
- [x] ★ **El prompt oculta el entorno de Python activo.** `source venv/bin/activate` muestra `(venv)` en zsh y bash normales, y nada en Brisa. `resources/zsh/prompt.zsh:94`, `resources/shell/brisa.bash:399`. **Reproducido** en zsh. (S)
- [x] **`brisa run` y `brisa ssh` pierden argumentos.** Arreglado en la 1.3.0; sigue pendiente que en Linux el comando necesite zsh. `brisa run git commit -m "my message"` pide `git commit -m my message`, y `brisa ssh host -p 2222` pide `ssh host`. En Linux sin zsh el comando no arranca, porque es un script de zsh. `resources/bin/brisa:31`. **Reproducido.** (S–M)
- [ ] **El menú de Tab se detiene en 400 opciones,** y escribir solo filtra esas. `resources/zsh/completion-menu.zsh:5`, `resources/shell/brisa.bash:720`, `resources/shell/brisa.ps1:524`. **Código.** (M)
- [ ] **Se pisan prompts y estilos del usuario.** Los prompts armados en un hook (powerline-go, `__git_ps1` en `PROMPT_COMMAND`) se reemplazan, igual que valores de `ZSH_HIGHLIGHT_STYLES`. `resources/zsh/brisa.zsh:12`, `resources/shell/brisa.bash:371`. **Código** para los estilos, **reportado** para los prompts. (M)
- [ ] **Con teclas vi,** Cmd+← y otros atajos insertan caracteres de control, y Retroceso ignora la selección. `src/keymap.rs:273`, `resources/zsh/selection.zsh:115`. **Reportado.** (S)
- [ ] **`omz reload` o un alias de `exec zsh` quitan la integración.** `resources/zsh/brisa.zsh:48`. **Reportado.** (S–M)
- [ ] **En bash 3.2, `${PIPESTATUS[@]}` siempre da 0.** `resources/shell/brisa.bash:502`. **Reportado.** (M)
- [x] **"Copiar la última salida" incluye líneas del propio comando** (arreglado en la 1.3.0) cuando tiene varias. `src/blocks.rs:118`. **Reportado.** (M)
- [ ] **PowerShell:** revisar si repetir el mismo comando deja el segundo sin bloque ni estado. Es una sospecha, sin probar.

## 4. Windows y Linux

- [x] ★ **`brisa.exe` necesita `VCRUNTIME140.dll` y el zip no la trae.** En un PC sin el redistribuible de Visual C++ no abre. `scripts/package.sh`. **Código:** está entre las importaciones del exe publicado. Idea: enlazar el runtime de forma estática (`crt-static`). (S)
- [x] ★ **El actualizador de Windows no puede renombrar su carpeta.** El PowerShell que instala hereda como carpeta actual la de Brisa, y Windows no deja renombrar una carpeta en uso. Reabre la versión vieja sin avisar. Además, `canonicalize()` devuelve `\\?\C:\...`, y el filtro que espera a `OpenConsole.exe` nunca coincide. `src/update.rs:473`, `src/update.rs:493`. **Código.** (S)
- [x] ★ **La salida masiva puede congelarse en Windows hasta presionar una tecla.** Al llegar al límite de 64 KiB por lote nadie vuelve a armar el aviso de lectura. `src/emulator/event_loop.rs:185`, `src/emulator/tty/windows/blocking.rs:117`. **Reproducido** en una simulación con el código sin cambios, cuando el dibujo retiene el candado 3 ms o más. No se sabe qué tan seguido pasa en Windows real. (S)
- [x] ★ **Ctrl+←, Ctrl+→, Ctrl+Supr y F3 se interceptan dentro de programas de pantalla completa.** En vim salen del modo de inserción, y F3 en htop abre la búsqueda de Brisa. `src/keymap.rs:354`, `src/keymap.rs:367`. **Código.** Idea: usarlos solo en el prompt. (S)
- [x] ★ **winget:** añadir `ArchiveBinariesDependOnPath: true` antes de que aprueben el paquete. Si winget crea un enlace simbólico, `resources_directory()` busca junto al enlace y no encuentra `resources` ni `conpty.dll`. `packaging/winget/KevinArias.Brisa.installer.yaml`, `src/shell.rs:169`. **Código,** sin probar con winget. (S)
- [ ] **En Linux no hay icono ni identificador de app en Wayland.** El `.desktop` no lleva `Icon=` y se reescribe en cada arranque. `src/instance.rs:230`, `src/titlebar.rs:25`. **Código.** (S)
- [ ] **Buscar actualizaciones necesita `curl`,** que el README no menciona entre los requisitos de Linux. `src/update.rs:196`. **Código.** (S)
- [ ] **"Ejecutar como administrador" se une a la instancia normal, y al revés.** `src/main.rs:72`. **Reportado.** (M)
- [ ] **Las notificaciones salen como "Windows PowerShell".** `src/notify.rs:107`. **Reportado.** (S–M)
- [ ] **Con monitores de escalas distintas, la ventana restaurada puede quedar fuera de la pantalla.** `src/app/persistence.rs:29`. **Reportado.** (S–M)

## 5. Interfaz

- [x] ★ **Los diálogos de Pegar, Ejecutar y Abrir enlace no se aceptan con el teclado.** Enter y Escape cancelan, y Tab y las flechas no hacen nada. Pegar dos líneas obliga a usar el ratón, también en programas que activan el pegado entre corchetes. `src/app/typing.rs:454`. **Código.** (S)
- [ ] **La entrada atraviesa los menús abiertos.** El pegado en la búsqueda y en la paleta se arregló en la 1.3.0; faltan la rueda y los campos de Ajustes. En Windows y Linux, pegar en la búsqueda o en la paleta pega en el shell. La rueda sobre un menú mueve la terminal de atrás. Los campos de Ajustes no aceptan pegar. `src/app/typing.rs:522`, `src/app/pointer.rs:494`, `src/app/preferences.rs:352`. **Código** para el pegado, **reportado** para el resto. (S)
- [x] **"Reiniciar ahora" no avisa si hay un comando corriendo** (arreglado en la 1.3.0), aunque el README dice que Brisa pregunta. `src/app/updating.rs:172`. **Código.** (S)
- [x] **La búsqueda diaria de actualizaciones solo ocurre al abrir la app.** Arreglado en la 1.3.0. Quien la deja abierta no se entera. `src/app/mod.rs:295`. **Código.** (S)
- [ ] **Los permisos de macOS salen siempre en español.** `scripts/build-app.sh:80`. **Código.** (S)
- [x] **Paneles ampliados** (arreglado en la 1.3.0): los ocultos siguen recibiendo clics en su barra, y pasar al siguiente panel no lo redimensiona. `src/window.rs:340`, `src/app/tabs.rs:443`. **Código** para lo primero, **reportado** para lo segundo. (S)
- [ ] **Soltar un archivo puede ir al panel equivocado.** `src/app/mod.rs:520`. **Reportado.** (S)

## 6. GPU

- [ ] **Sin GPU utilizable, la ventana parpadea y se cierra sin mensaje.** Responde a lo que `pendientes.md` pedía verificar sobre el render por software. Los límites que pide Brisa también rechazan GPUs modestas. `src/app/tabs.rs:69`, `src/render.rs:357`. **Código.** (S para el aviso, S–M para los límites)
- [ ] **Perder el dispositivo de GPU congela las ventanas,** y abrir otra cierra la app. `src/render.rs:1011`. **Reportado.** (M)
- [ ] **Una ventana de más de 8192 píxeles cierra la app.** `src/render.rs:885`. **Reportado.** (S)

## 7. Núcleo, prioridad baja

Todo esto es **reportado**.

- [ ] Angostar manda texto al historial aunque queden filas vacías. `src/emulator/vt/resize.rs:280`. (M)
- [ ] Las campanas y los títulos se encolan sin límite. `src/emulator/vt/mod.rs:1635`. (S)
- [ ] En macOS, Opción se pierde en teclas que no escriben texto, como Opción+↑. `src/input.rs:165`. (S)
- [ ] Con el flag 8 del teclado kitty, presionar solo un modificador borra la selección. `src/kitty_keyboard.rs:334`. (S)
- [ ] `CSI K` y `CSI J` sobre la mitad derecha de un carácter ancho lo dejan en pantalla. `src/emulator/vt/mod.rs:1070`. (S)
- [ ] El reflujo a veces parte el final de la línea del cursor si tiene caracteres anchos. `src/emulator/vt/resize.rs:158`. (S–M)
- [ ] Diferencias chicas con xterm.js: LF y el salto pendiente, `CSI ?6n`, modo 1048, modo origen, tabulador tras línea llena, IL y DL. (S cada una)

## 8. Configuración

Todo esto es **reportado**.

- [ ] Guardar desde Ajustes ordena las claves, cambia los permisos de 0600 a 0644 y quita campos desconocidos de `snippets`.
- [ ] Un BOM de UTF-8 invalida todo el archivo.
- [x] Apagar la restauración deja en disco el texto de la última sesión. Arreglado en la 1.3.0.

## 9. CI, publicación y web

- [ ] **Nada comprueba el paquete final.** Ningún PR empaqueta, revisa qué librerías pide el ejecutable ni corre los scripts del actualizador. Eso ocultó varios puntos de arriba. Bajo costo: probar los scripts de instalación en los trabajos de Linux y Windows que ya existen, y revisar las importaciones al etiquetar. (S)
- [ ] **Desplegar la web no está en los pasos de publicación.** Es manual y se olvidó en la 1.2.0. (S)
- [ ] **El botón de descarga siempre baja el DMG,** también para quien entra desde Windows o Linux. La web tampoco menciona Homebrew ni Scoop, ni muestra una captura real de la app. (S–M)
- [ ] **Los números de rendimiento de la web son del 3 de diciembre,** de la versión en Swift. Hay que medir de nuevo con la versión en Rust, después de arreglar el redibujado. (S)
- [ ] **winget tardará semanas, no días.** `packaging/README.md` dice "a few days", pero 100 paquetes nuevos aprobados desde el 13 de diciembre esperaron 35 días de mediana. (S)
- [ ] **Limpieza local:** los tres worktrees de `.claude/worktrees` ocupan 7,6 GB y todo su contenido ya está en `main`. `terminal/target` ocupa 9,3 GB.

---

## Revisado y en buen estado

- El núcleo coincidió con xterm.js en 121 puntos de control con vim, nano, less, man, top y `screen`, y pasó 40 000 casos aleatorios sin fallos.
- El renderizador pasó 3900 cuadros aleatorios sin errores.
- 25 estados de git en el prompt coinciden con `git status`.
- Los archivos publicados de la 1.2.0 pasan la verificación de firma de la app, y la app de macOS está firmada y notarizada.
- Un `config.json` inválido nunca se sobrescribe, y todos los idiomas tienen los mismos textos.
- El arranque de zsh con Brisa toma unos 52 ms, contra unos 22 ms sin ella.
