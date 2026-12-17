# Arquitectura — Tlacuache TUI

## 1. Estructura del workspace

```
tlacuache-tui/
├── Cargo.toml                  # [workspace]
├── crates/
│   ├── tlacuache-tui-core/    # lógica pura, sin TUI, 100% testeable
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── config.rs       # Config TOML (serde), defaults, merge
│   │       ├── keymap.rs       # acciones <-> atajos
│   │       ├── history.rs      # historial atrás/adelante por pestaña
│   │       ├── entry.rs        # FileEntry (nombre, tamaño, fechas, tipo, oculto)
│   │       ├── sort.rs         # ordenamiento natural, carpetas primero
│   │       ├── filter.rs       # filtro rápido (substring/fuzzy)
│   │       ├── age.rs          # edad relativa -> bucket de color
│   │       ├── ops/            # cola de operaciones (modelo, estados, progreso)
│   │       ├── shell.rs        # escapado seguro de rutas para shells
│   │       ├── theme.rs        # Theme (TOML), validación de contraste, variables de color
│   │       ├── filetype.rs     # tipo MIME → categoría de ícono/glifo
│   │       ├── preview/        # renderizadores de preview (texto, imagen, etc.)
│   │       ├── search/         # búsqueda recursiva por nombre/contenido
│   │       ├── bulk_rename/    # renombrado masivo con regex
│   │       ├── thumbnail/      # generación y caché de miniaturas
│   │       └── notes/          # notas por carpeta (.tlacuache-notes.md)
│   └── tlacuache-tui/         # binario TUI (ratatui + crossterm)
│       ├── build.rs            # (opcional) compila recursos si hace falta
│       ├── resources/          # themes/default.toml, keybindings.toml
│       └── src/
│           ├── main.rs         # ratatui::App, manejo de eventos
│           ├── app.rs          # estado global, carga de config y tema
│           ├── layout.rs       # diseño de pantalla: sidebar, paneles, header
│           ├── ui/
│           │   ├── sidebar.rs          # unidad, lugares, favoritos
│           │   ├── panel.rs            # Panel: pestañas + preview + terminal (Layout vertical)
│           │   ├── tab_page.rs         # contenido de una pestaña: ‹ › ↑ + ruta + vista; dueña del historial y atajos de navegación
│           │   ├── path_bar.rs         # breadcrumb/Input con autocompletado propio
│           │   ├── views/
│           │   │   ├── miller_view.rs  # columnas Miller
│           │   │   ├── list_view.rs    # lista detallada (tabla)
│           │   │   └── icons_view.rs   # vista de íconos (grid)
│           │   ├── preview.rs          # despachador de previews por tipo MIME
│           │   ├── details.rs          # panel de detalles del archivo
│           │   ├── terminal.rs         # wrapper de portable-pty + parser OSC 7
│           │   ├── ops_panel.rs        # progreso de la cola de operaciones
│           │   ├── theme_manager.rs    # aplica tema a ratatui::Style y genera tema syntect
│           │   └── dialogs.rs          # modales: confirmación, progreso, renombrado masivo, etc.
│           ├── fs/
│           │   ├── listing.rs          # async file listing con gio::FileMonitor (o polling fallback)
│           │   ├── ops_runner.rs       # ejecuta la cola con gio async (copiar, mover, etc.)
│           │   └── volumes.rs          # gio::VolumeMonitor + udisks2/dbus para unidades montables
│           └── event_handler.rs        # traduce eventos de crossterm a acciones de la app
```

## 2. Modelo de estado

- **AppState** (en `app.rs`): contiene `Rc<Config>`, `Theme`, estado de los paneles, modo 1/2 paneles, visibilidad de sidebar, foco actual. Vive en el `App` de ratatui como campo.
- Cada `Panel` posee sus `TabPage`s; cada `TabPage` posee: ruta actual (`gio::File`), `History` (core), modo de vista (Miller/List/Icons), filtro, selección, estado de preview/terminal.
- Comunicación entre widgets por **llamadas de métodos con `Rc<RefCell<_>>`** o **señales simplificadas** (callbacks). Evitar referencias cruzadas fuertes: usar `Rc<Weak<_>>` o clonar con `Rc::clone`.
- La config se carga al inicio en `Rc<Config>`; cambios en vivo se detectan mediante `notify` (watcher de archivo) o recarga manual (`Ctrl+,` abre editor externo o modal TOML).

## 3. Listado de directorios

- Usar **gio::File::enumerate_children_async** (asíncrono, incremental) o `gio::FileMonitor` para recibir cambios en tiempo real.
- En sistemas sin gio completo (minimos), fallback a **std::fs::read_dir** + polling cada 2s (configurable).
- Atributos a solicitar (vía gio): `standard::*,time::modified,time::created,unix::mode,owner::user,standard::content-type,standard::is-hidden,standard::size`.
- Encadenar modelos (similar a GTK pero simplificado para TUI):
  - `gio::FileEnumerator` → `Vec<FileEntry>` (se va llenando a medida que llegan resultados)
  - → `FilteredList` (aplica `tlacuache-tui-core::filter` desde hilo de UI, no bloqueante gracias a `tokio::task::yield_now()` cada N entradas)
  - → `SortedList` (aplica `tlacuache-tui-core::sort`)
  - → `SelectedItems` (estado de selección múltiple).
- **Listas virtualizadas**: solo se renderizan las filas visibles en el área de contenido (usando `ratatui::widgets::ListState` o `TableState`). Requisito para 10 000+ entradas sin lag.
- **Columnas Miller**: implementadas como un `Vec<ListView>` (uno por nivel) dentro de un `Layout` horizontal. Al seleccionar carpeta, se trunca el `Vec` a la derecha y se añade un nuevo `ListView` para esa carpeta. Se reutilizan los mismos `ListState` para mantener posición de scroll.
- **Vistas por pestaña**: `TabPage` guarda la activa en el enum `ActiveView` (Miller | List | Icons). Cambiar de vista recrea la vista en la carpeta actual (se vuelve a listar si es necesario, pero se intenta reutilizar el `Vec<FileEntry>` ya cargado).
- **Historial y ocultos**: viven en `TabPage` (atrás/adelante por pestaña, estado de `show_hidden`).

## 4. Operaciones de archivo

- Igual que en la versión GTK: `tlacuache-tui-core::ops` define `Operation { kind, sources, dest, state, progress }` y la cola (FIFO, una activa por defecto; concurrencia configurable en `config.toml`).
- `fs/ops_runner.rs` ejecuta con `gio::File::copy_future` / `move_future` / `trash_future` (o fallback a `std::fs` + `std::process::Command` para `trash` si gio no disponible), reporte de progreso por callback, admite `gio::Cancellable` o `tokio::task::AbortHandle`.
- **Copia de directorios**: recorrido recursivo asíncrono (se implementa con un `VecDeque<(src, dest)>` y se van procesando en paralelo limitado).
- **Conflictos** (archivo existente): se muestra un modal con opciones: Reemplazar / Omitir / Renombrar / Aplicar a todos. El `ops_runner` se pausa y espera resolución vía `oneshot::channel` o `async-channel`.
- **Deshacer**: cada operación devuelve un `Journal` (pares origen→destino final, etc.). `undo_request` traduce a operación inversa y se muestra en toast, panel de operaciones y con **Ctrl+Z**.

## 5. Terminal embebida (PTY)

- `ui/terminal.rs` envuelve `portable-pty::Command` y crea un PTY.
- **Arranque**: se construye un `Command::new(shell)` (o `/bin/bash`), se le añaden variables de entorno (`TERM=xterm-256color`, etc.), se llama a `spawn()` yielding un `MasterPTY` y `ChildPtym`.
- **Lectura/escritura**: se spawn una tarea `tokio::task::spawn` que:
  - Lee del `MasterPTY` en chunks, lo decodifica como UTF-8 (con manejo de errores de reemplazo).
  - Busca secuencias **OSC 7** (`\e]7;`) y, si se encuentra, extrae el URI y envía una mensaje a través de un `tokio::sync::Watch<bool>` o `mpsc::UnboundedSender` al hilo de UI para actualizar la ruta del panel.
  - El resto del texto se envía a través de un `mpsc::UnboundedSender<String>` al widget de terminal para ser mostrado (con interpretación básica de ANSI colors si se quiere, o se deja al terminal real — aquí estamos dentro de la TUI, así que sí interpretamos ANSI básicos para colores).
  - Escritura: cuando el panel envía un `cd`, se escribe la cadena al `MasterPTY` vía `write_all()`.
- **Panel → terminal**: antes de enviar `cd`, se verifica que el shell esté en foreground leyendo el fd del PTY y usando `nix::unistd::tcgetpgrp()` (requiere habilitar la feature `nix` con `termios`). Si el PGID no coincide con el PID del hijo, no se envía y se marca desincronizado.
- **Integración de shell**: al crear el PTY, se le pasa un pequeño script de inicialización (inyectado vía `-c` para bash/zsh o mediante `fish -c` para fish) que:
  - Define una función que imprime `printf '\e]7;file://%s\e\\' "$PWD"`.
  - La agrega a `PROMPT_COMMAND` (bash), `precmd_functions` (zsh) o `fish_prompt` (fish).
  - Se asegura de que se ejecute antes de cada prompt.
- **Paleta**: se pueden enviar secuencias OSC 4/ para definir colores ANSI del tema (opcional, muchos terminals los ignoran si ya tienen una paleta de colores definida).
- **Fuente**: no se puede cambiar desde dentro de la TUI; se muestra un toast con la recomendación de usar la fuente monoespaciada del tema (ej. JetBrains Mono, Fira Code, etc.).

## 6. Vista previa

- `ui/preview.rs` recibe el `FileEntry` seleccionado (con debounce de ~120 ms) y elige un renderer por tipo MIME:
  - `image/*`: intenta cargar como textura y renderizar en el área de preview usando **sixel** (si el terminal reporta soporte vía respuesta a `ESC[?6c` o se asume en conocidos: xterm, linux console). Si no hay sixel, intenta **kitty** protocol (` ESC_G` + datos binarios base64), luego **iTerm2** (` OSC 1337; File=` ), finalmente **UEC** (` ESC[?96;1;2;3;4;5;6;7;8;9;10;11;12;13;14;15;16;17;18;19;20;21;22;23;24;25;26;27;28;29;30;31;32;33;34;35;36;37;38;39;40;41;42;43;44;45;46;47;48;49;50;51;52;53;54;55;56;57;58;59;60;61;62;63;64;65;66;67;68;69;70;71;72;73;74;75;76;77;78;79;80;81;82;83;84;85;86;87;88;89;90;91;92;93;94;95;96;97;98;99` — simplificado: se envía los píxeles como caracteres de bloque Unicode si el terminal soporta gráficos de bloques).
  - En ausencia de gráficos, muestra: `[IMG] <ancho>x<alto> <tipo MIME>` y tamaño en disco.
  - `texto/*` y `codigo/*`: se lee el archivo (límite configurable, default 1 MiB) en un `tokio::task::spawn_blocking`, se pasa a `syntect::highlighting::Theme` y `syntect::html::highlighted_html_for_string` (o directamente a `syntect::easy::HighlightLines` para obtener líneas con estilos), se convierte a `ratatui::Spans` con colores del tema.
  - `text/markdown`: se lee (límite 1 MiB), se convierte a AST con `pulldown-cmark`, se renderiza a ANSI usando una gema similar a `mdcat` (negrita=`\x1b[1m`, itálica=`\x1b[3m`, tachado=`\x1b[9m`, subrayado=`\x1b[4m`, colores básicos de encabezado, etc.), enlaces se vuelven clicables (al presionar Enter se abre con `xdg-open` o se copia).
  - `application/pdf`: se usa `poppler` (si está disponible vía `poppler-sys` o se llama a `pdftotext` de poppler-utils) para extraer texto de la primera página (o todas, configurable) y se muestra como texto sin formato; botón Enter para abrir con visor externo.
  - `video/*`, `audio/*`: se ejecuta `ffprobe -v error -show_format -show_streams -of json` (si ffmpeg está disponible) o `mediainfo --Output=JSON` para obtener duración, códec, bitrate, canales, tasa de muestreo, etc.; se muestra en formato de tabla.
  - `inode/directory`: se calcula número de elementos y tamaño total en background (con `gio::File::enumerate_children_async` recursivo, cancellable), se muestra como `📁 ⟨n⟩ items, ⟨size⟩`.
  - `resto`: se muestra un glifo grande (desde Nerd Font o Unicode) + nombre + detalles.

## 7. Miniaturas (thumbnails)

- `fs/thumbnails.rs` + `core::thumbnail`: implementa el estándar freedesktop de thumbnails.
- Ubicación de caché: `$HOME/.cache/thumbnails/<tamaño>/<md5(uri)>.png` (tamaño: normal=128, large=256).
- Validez: compara `mtime` del archivo original con el campo `Thumb::MTime` del PNG (si se puede leer; se intenta cargar el chunk tIME del PNG, sino asume válido si el archivo existe).
- Generación: se encarga a un `tokio::task::spawn_blocking` que:
  - Para imágenes: usa `image` crate para cargar, escalar a miniatura, guardar como PNG.
  - Para PDF: si `poppler` disponible, renderiza primera página a superficie y la guarda como PNG; sino, usa el glifo de PDF.
  - Para video: extrae frame a los 10% de duración con `ffmpeg -i input -vf "thumbnail,scale=128:128" -frames:v 1 out.png` (si ffmpeg disponible).
- Las miniaturas se usan **solo** en la vista de íconos si el terminal soporta mostrar imágenes (sixel/kitty/etc.). De lo contrario, se muestra el glifo de tipo de archivo + nombre.

## 8. Búsqueda recursiva (8.6)

- Igual que en GTK: `core::search` recorre en profundidad (sin seguir symlinks por defecto, ocultos opcionales, tope de resultados configurable, cancellable con `AtomicBool`).
- `ui/search_page.rs`: pestaña especial dentro del `adw::TabView`-like del panel. Un `tokio::task::spawn` recorre y envía lotes por `async-channel`; cada búsqueda tiene un número de generación para ignorar mensajes de una anterior.
- El panel trata su selección como una `TabPage` normal (copiar, mover, etc.); no se guarda en la sesión.

## 9. Renombrado masivo (8.7)

- `core::bulk_rename`: regla (regex con `$1`, contador `{n}`/`{n:3}`, buscar vacío = nombre completo, extensión opcional) y plan por elemento con su estado.
- `OpKind::RenameMany`: si algún destino es el nombre actual de otro origen, primero pasa todo por nombres temporales ocultos (`.tlacuache-rename-<uuid>`); si algo falla revierte lo posible.
- Deshace con otra `RenameMany` al revés (usa el `Journal` de la operación forward).
- `ui/dialogs/bulk_rename_dialog.rs`: se lanza con F2 cuando hay varios seleccionados; muestra una vista previa en vivo (lista de origen → destino) y permite ajustar la regex; solo acepta si no hay conflictos.

## 10. Configuración

`~/.config/tlacuache-tui/config.toml` (ruta vía `dirs::config_dir()`):

```toml
[general]
show_hidden = false
dual_pane = true
confirm_trash = false
default_view = "columns"   # columns | list | icons
show_thumbnails = true     # solo si el terminal lo soporta

[preview]
position = "bottom"        # bottom | right
max_text_bytes = 1048576
max_preview_width = 80     # en caracteres, 0 = usar todo el ancho disponible
max_preview_height = 24    # en líneas, 0 = usar todo el alto disponible

[terminal]
shell = ""                 # vacío = $SHELL
font = ""                  # vacío = se sugiere usar la fuente monoespaciada del tema
font_size = 11             # informativo, no se usa en TUI
sync_panel_to_terminal = true
sync_terminal_to_panel = true
bell_style = "none"        # none | visual | audible

[theme]
name = "nord"              # tema fijo
follow_system = false      # true: usa light/dark según la preferencia del sistema
light = "claro"
dark = "nord"

[[favorites]]
group = "Proyectos"
paths = ["~/dev", "~/Documentos/clases"]

[keys]
# Sobrescribe los atajos defaults (ver UI_SPEC.md)
toggle_terminal = "F4"
leave_terminal = "Ctrl+Shift+Tab"
new_tab = "Ctrl+T"
close_tab = "Ctrl+W"
focus_left_panel = "Alt+L"
focus_right_panel = "Alt+R"
focus_sidebar = "Alt+D"
# ... etc.
```

- Todas las claves son opcionales (`#[serde(default)]`): un archivo parcial se combina con los defaults y las claves desconocidas se ignoran.
- Si no existe, se escribe la plantilla comentada `tlacuache-tui-core/src/config_default.toml`.
- Si el TOML es inválido, se usan defaults y se avisa con un toast.
- Estado de sesión (pestañas abiertas, tamaños de paneles, scroll) en `~/.local/state/tlacuache-tui/session.toml`.

## 11. Errores y logging

- `tracing` + `tracing-subscriber`; nivel por `RUST_LOG` (ej. `RUST_LOG=info,tlacuache_tui=debug`).
- Errores visibles para el usuario: 
  - `ratatui::widgets::Paragraph` con estilo de error (fondo rojo, texto blanco) en un toast temporal (3s por defecto).
  - Para decisiones: modal con botones Aceptar/Cancelar (Enter/Esc).
- Los errores de E/S (permisos, disco lleno, etc.) se traducen a mensajes amigables.

## 12. Pruebas

- `tlacuache-tui-core`: pruebas unitarias para sort, filter, age, history, shell::quote, config, cola de ops, preview renderers, search, bulk_rename, thumbnail.
- Pruebas de integración de `fs/ops_runner` con `tempfile` y `gio::Mock` (o usando un directorio temporal real).
- TUI: debido a la naturaleza interactiva, se depende de pruebas manuales por hito en `ROADMAP.md`. Se pueden escribir pruebas de integración usando `crossterm` en modo mock o WezTerm's test harness (futuro).