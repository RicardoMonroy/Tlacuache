# 002 — Terminal integrada básica (F4)

**Modelo sugerido:** gpt-6.1-sol, esfuerzo high (PTY, hilos, emulación y varios módulos).

## Objetivo

Cada panel puede mostrar una terminal real (PTY) debajo de su contenido (UI_SPEC §4). Hoy
`F4` solo cambia `Panel.terminal_visible` y `TabPage::render_terminal` dibuja un texto fijo.
Esta tarea crea la terminal funcional. **La sincronización de carpetas (cd automático, OSC 7,
integración de shells, indicador `[↺]`) es la tarea 003 y queda fuera de alcance.**

Dependencias disponibles (ya están en `Cargo.toml` y en el registro local): `portable-pty 0.9`
para el PTY y `vt100 0.16` para emular la pantalla (`Parser::new(rows, cols, scrollback)`,
`process`, `screen()`, `Screen::cell/cursor_position/hide_cursor/application_cursor/
bracketed_paste/set_size/set_scrollback`). No uses `vte` directamente.

## Diseño

1. **Módulo nuevo `crates/tlacuache-tui/src/ui/terminal.rs`** con `struct EmbeddedTerminal`:
   - `spawn(cwd, shell, rows, cols)`: abre un PTY con `portable-pty`, lanza el shell en `cwd`
     con `TERM=xterm-256color` y `COLORTERM=truecolor`. Shell: `config.terminal.shell` si no
     está vacío, si no `$SHELL`, si no `/bin/bash`.
   - Un hilo lector lee del master y alimenta un `Arc<Mutex<vt100::Parser>>`; al recibir EOF o
     un error marca la terminal como terminada (`AtomicBool`). Scrollback de 1000 líneas.
   - `write(&[u8])` al PTY; `resize(rows, cols)` redimensiona PTY y parser solo si cambió el
     tamaño; `has_exited()`.
   - `Drop`: mata el proceso hijo y no deja procesos zombi ni hilos colgados.
   - `render(frame, area, focused)`: copia las celdas visibles de `vt100` al buffer de ratatui
     (colores por defecto/índice/RGB, negrita, cursiva, subrayado, inverso; celdas anchas); si
     está enfocada y el cursor no está oculto, coloca el cursor (`frame.set_cursor_position`).
     Mientras hay scrollback desplazado, muestra un aviso discreto (p. ej. `↑ 24`) y no el cursor.
2. **Codificación de teclas** (función pura con pruebas, en `terminal.rs` o `keys.rs`):
   `KeyEvent` → bytes. Caracteres (UTF-8), Ctrl+letra (código de control), Ctrl+Espacio (`\0`),
   Alt+X (prefijo ESC), Enter `\r`, Backspace `\x7f`, Tab `\t`, Shift+Tab `\x1b[Z`, Esc,
   flechas (`\x1b[A`… o `\x1bOA`… si `application_cursor`), Inicio/Fin, RePág/AvPág, Supr,
   Insertar, F1–F12, y flechas con modificadores (`\x1b[1;5C` para Ctrl+→, etc.).
3. **Estado en `Panel`** (`app.rs`): la terminal es **por panel**, no por pestaña:
   `terminal: Option<EmbeddedTerminal>`. Se crea de forma perezosa la primera vez que se
   muestra, en la carpeta actual de la pestaña activa. Quita `TabPage::render_terminal` y dibuja
   desde el panel.
4. **Foco y teclas**:
   - `F4` (`toggle_terminal`): oculta → la muestra y la enfoca; visible sin foco → la enfoca;
     visible con foco → la oculta y regresa el foco al panel.
   - Con `FocusArea::Terminal` casi todas las teclas van al shell (Tab incluido). Solo se capturan
     las acciones `toggle_terminal`, `leave_terminal` (nueva, por defecto `Ctrl+Shift+Tab`, regresa
     el foco al panel sin ocultarla), `focus_left_panel`, `focus_right_panel`, `focus_sidebar`
     (Alt+L/Alt+R/Alt+D: así siempre hay salida aunque la terminal no reporte Ctrl+Shift+Tab) y
     `Shift+RePág`/`Shift+AvPág` para desplazar el scrollback (media pantalla). Cualquier otra
     tecla regresa el scrollback al fondo.
   - `Ctrl+Q` va al shell cuando la terminal tiene el foco (UI_SPEC: las teclas pasan al shell).
   - Pegado: activa bracketed paste en `init_terminal`/`restore_terminal` (`lib.rs`) y, con la
     terminal enfocada, reenvía `Event::Paste` al shell (envuelto en `\x1b[200~…\x1b[201~` si
     `bracketed_paste()`); con otro foco, ignóralo como hoy.
   - Clic del mouse dentro del área de la terminal la enfoca (usa `panel_areas(...).terminal`).
   - La terminal enfocada se distingue: título del bloque ` Terminal ` resaltado.
5. **Fin del shell**: si `has_exited()`, en `App::update` se descarta la terminal del panel, se
   oculta, el foco vuelve al panel y se muestra «La terminal terminó». El siguiente `F4` crea una
   nueva en la carpeta actual.
6. **Keymap**: `Action::LeaveTerminal` (`leave_terminal`, «Salir de la terminal», grupo de la
   ayuda junto a `ToggleTerminal`). Recuerda la regla de AGENTS.md sobre letras sueltas.

## Criterios de aceptación

- `F4` en un panel abre un shell en la carpeta de la pestaña activa; `ls`, `vim`/`less`
  (pantalla alternativa), colores y `Ctrl+C` funcionan; redimensionar la ventana ajusta la
  terminal (`tput cols` refleja el ancho).
- Las dos terminales (una por panel) son independientes.
- `exit` en el shell cierra la terminal sin bloquear la app ni dejar procesos.
- Salir de la app con terminales abiertas no deja procesos del shell vivos.
- Nada escrito por el shell puede romper el dibujo fuera del área de la terminal.

## Pruebas requeridas

- Codificación de teclas: tabla de casos (incluye modo application cursor y Alt/Ctrl).
- Integración con PTY real (con timeouts, sin colgarse): lanzar `/bin/sh`, escribir
  `echo hola\n`, esperar a que `hola` aparezca en `screen().contents()`; luego `exit` y
  verificar `has_exited()`.
- Render: un `vt100::Parser` alimentado con texto con colores se dibuja en un `TestBackend` con
  los estilos correctos.
- Lógica de `F4`/foco en `App` (oculta → visible+foco → sin foco → oculta).
- `cargo test --offline` en verde.
