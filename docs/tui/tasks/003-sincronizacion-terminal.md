# 003 — Sincronización de carpetas entre panel y terminal

**Modelo sugerido:** gpt-6.1-sol, esfuerzo high (tres shells, control de procesos y estado
entre hilos).

## Objetivo

La terminal de cada panel (tarea 002, `crates/tlacuache-tui/src/ui/terminal.rs`) debe seguir a su
panel y viceversa (UI_SPEC §4):

- **Panel → terminal**: cuando la carpeta de la pestaña activa del panel cambia, el shell hace
  `cd` a esa carpeta, pero **solo si el shell está en primer plano** (no hay `vim`, `less`,
  `sleep`… corriendo).
- **Terminal → panel**: cuando el usuario hace `cd` en el shell, el panel navega a esa carpeta,
  gracias a secuencias **OSC 7** emitidas en cada prompt.

Opciones existentes en `TerminalConfig` (`config.rs`): `sync_panel_to_terminal` y
`sync_terminal_to_panel` (ambas `true` por defecto). Con `false`, esa dirección se desactiva.

## Diseño

1. **Core — `crates/tlacuache-tui-core/src/shell.rs`** (lógica pura, con pruebas):
   - `Shell::from_executable(path) -> Shell` por nombre del binario (`bash`, `zsh`, `sh`,
     `dash` → `Posix`; `fish`; `nu`; desconocido → `Posix`).
   - Comando de cambio de carpeta para inyectar: `Shell::sync_cd_command(path) -> String`, con
     forma ` cd -- <ruta citada>` para POSIX (espacio inicial para que bash/zsh no lo guarden en
     el historial con `ignorespace`; `--` para rutas que empiezan con `-`) y ` cd <ruta citada>`
     en fish. Usa el citado existente; verifica con pruebas rutas con espacios, comillas
     simples, `$`, `-inicial` y acentos.
   - `parse_osc7(payload: &str) -> Option<PathBuf>`: acepta `file://HOST/ruta` con host vacío,
     `localhost` o el nombre del equipo (`nix::unistd::gethostname` requiere activar la feature
     `hostname` de `nix`, que funciona sin red; o lee `/proc/sys/kernel/hostname`); decodifica
     `%XX` (incluye UTF-8 multibyte); rechaza otros esquemas, hosts remotos y rutas relativas.
   - Reemplaza `osc7_prompt_command`/`init_script` (hoy sin usar y con bugs) por scripts
     correctos para bash, zsh y fish (ver punto 3). Puedes cambiar sus firmas.
2. **OSC 7 en el emulador**: usa `vt100::Parser::new_with_callbacks` con un tipo propio que
   implemente `vt100::Callbacks::unhandled_osc`. Para `params[0] == b"7"`, une el resto de
   parámetros con `;` (una ruta puede contener `;`) y guarda la última ruta reportada en estado
   compartido (`Arc<Mutex<Option<PathBuf>>>` o similar) que la app consulta. Ignora todo OSC
   que no sea 7.
3. **Integración de shells** al lanzar el PTY (`EmbeddedTerminal::spawn`), sin tocar los archivos
   del usuario. Escribe los scripts en un `tempfile::TempDir` que vive mientras viva la terminal:
   - **bash**: `bash --rcfile <tmp>/bashrc -i`; el script carga `~/.bashrc` si existe y luego
     agrega la función OSC 7 a `PROMPT_COMMAND` respetando que sea arreglo (bash ≥ 5.1:
     `declare -p PROMPT_COMMAND` empieza con `declare -a`) o cadena.
   - **zsh**: `ZDOTDIR=<tmp>` con `.zshenv` y `.zshrc` que restauran el `ZDOTDIR` original (o
     `$HOME`), cargan los archivos del usuario y agregan un hook `precmd` (`add-zsh-hook`).
   - **fish**: `fish --init-command 'source <tmp>/init.fish'` con una función `--on-event
     fish_prompt`.
   - Otros shells: sin integración (la dirección panel → terminal sigue funcionando).
   - El OSC 7 emitido debe incluir el host (`file://$HOSTNAME$PWD`) y percent-encode al menos `%`,
     espacios y caracteres de control, o bien `parse_osc7` debe tolerar rutas sin codificar; elige
     uno y pruébalo con una ruta con espacios y acentos.
4. **Primer plano**: el shell está en primer plano si `master.process_group_leader()` es igual al
   PID del shell (`child.process_id()`). Expón `EmbeddedTerminal::shell_in_foreground()`.
5. **Estado de sincronización por panel** (`app.rs`): guarda la última carpeta conocida del shell
   (`shell_cwd`), actualizada al recibir OSC 7 **y** al inyectar un `cd`. En `App::update` (y tras
   cualquier navegación del panel), para cada panel con terminal viva:
   - Terminal → panel: si llegó un OSC 7 nuevo, con `sync_terminal_to_panel` y si es carpeta y
     difiere de la carpeta de la pestaña activa, navega esa pestaña (con historial, como
     `navigate_to`) y actualiza `shell_cwd`.
   - Panel → terminal: si `sync_panel_to_terminal` y la carpeta de la pestaña activa difiere de
     `shell_cwd`:
     - shell en primer plano → escribe `\x05\x15` (Ctrl+E, Ctrl+U: borra lo que el usuario haya
       dejado escrito en el prompt) seguido de `sync_cd_command(...)` y `\r`; actualiza
       `shell_cwd`;
     - si no → marca la terminal como **desincronizada**; se reintenta sola en cada `update` y se
       aplica en cuanto el shell vuelve a primer plano.
   - Evita bucles: una navegación causada por OSC 7 no debe provocar un `cd` de vuelta (ya
     coinciden `shell_cwd` y la pestaña).
   - El `cd` inicial no hace falta: el shell nace en la carpeta del panel (inicializa `shell_cwd`
     con ella).
6. **Indicador**: mientras esté desincronizada, el título del bloque muestra ` Terminal [↺] `
   (en amarillo). Cambiar de pestaña también cuenta como cambio de carpeta.

## Fuera de alcance

Copiar y pegar con el portapapeles del sistema, arrastrar y soltar, terminales remotas, modo vi de
los shells (documenta en el resumen que `Ctrl+E Ctrl+U` asume modo emacs).

## Criterios de aceptación

- Con bash, zsh y fish: `cd /tmp` en la terminal hace que el panel muestre `/tmp`; navegar en el
  panel (Enter, Backspace, barra de ruta, favoritos, cambiar de pestaña) hace `cd` en el shell.
- Con `less archivo` abierto en la terminal, navegar en el panel no escribe nada en `less`; aparece
  `[↺]`; al salir de `less` el shell hace `cd` y el indicador desaparece.
- Rutas con espacios, comillas simples, `$`, acentos y `-` inicial funcionan en ambas direcciones.
- El `.bashrc`/`.zshrc` del usuario se sigue cargando (su prompt y alias funcionan) y no se
  modifica ningún archivo del usuario.
- Con `sync_panel_to_terminal = false` o `sync_terminal_to_panel = false` esa dirección no ocurre.

## Pruebas requeridas

- Core: `parse_osc7` (hosts válidos/inválidos, `%XX`, UTF-8, `;` en la ruta), `from_executable`,
  `sync_cd_command` con rutas difíciles.
- Callback OSC 7: alimentar el parser con `\x1b]7;file://host/a%20b\x07` y con terminador `ESC \`.
- Integración con PTY real para **bash** y, si están instalados (si no, la prueba se omite),
  **zsh** y **fish**: con un `HOME` temporal (con su propio `.bashrc`/`.zshrc` que defina una
  variable marcador para comprobar que se cargó), `cd` en el shell produce el OSC 7 esperado.
- App: navegar el panel produce `cd` en el shell (verifica con un archivo marcador creado con ruta
  relativa); con `sleep 2` corriendo no se escribe nada y queda desincronizada, y se sincroniza al
  terminar; OSC 7 navega la pestaña activa sin `cd` de vuelta.
- Usa timeouts en todas las esperas. `cargo test --offline` en verde.
