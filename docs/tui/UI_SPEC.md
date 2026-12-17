# UI Spec — Tlacuache TUI

## 1. Layout general

```
┌─────────────────────────────────────────────────────────────────────────────┐
│ HeaderBar: Menú · 1/2 paneles (F3) · Filtro · Buscar · Ajustes · ?          │
├─────────────────────┬───────────────────────────────┬──────────────────────┤
│ SIDEBAR             │ PANEL IZQUIERDO               │ PANEL DERECHO        │
│ [F9: colapsable]    │ [pestaña][pestaña][+]         │ [pestaña][pestaña][+]│
│                     │ ‹ › ↑  /home/user/dev  (ruta) │ ‹ › ↑  /tmp          │
│ Unidades            │ ┌────────┬────────┬────────┐  │ ┌────────────────────┐│
│  ▸ /  79%           │ │ col 1  │ col 2  │ col 3  │  │ │ Lista detallada    ││
│  ▸ /home            │ │ Miller │ Miller │ activa │  │ │ nombre tam fecha   ││
│ Lugares             │ └────────┴────────┴────────┘  │ └────────────────────┘│
│  ▸ Inicio           │ ╞═ Vista previa ═╪═ Detalles ═╡│ ╞═ Vista previa ═╪═══╡│
│  ▸ Descargas        │ ╞══════ Terminal ════════════╡│ ╞══════ Terminal ══════╡│
│ Favoritos           │ │ $ _                            │ │ $ _              │
│  ▸ Grupo 1          │ └───────────────────────────────┘ └──────────────────┘
└─────────────────────┴───────────────────────────────┴──────────────────────┘
```

- **Sidebar**: colapsable con F9, ancho redimensionable con ←→ cuando tiene foco.
- **Área central**: `ratatui::Layout` horizontal (Split) con 1 o 2 paneles (alternar con F3). Cada panel es un `Layout` vertical anidado:
  - **Contenido** (lista/columns/grid) - toma la mayor parte del espacio
  - **Vista previa** (arriba/abajo o izquierda/derecha, configurable) - altura/ancho fijo o porcentaje
  - **Terminal** (abajo) - altura fija o porcentaje, ocultable con F4
- Posición de vista previa configurable: **abajo** (default) o **derecha** del panel.

## 2. Panel

- **Pestañas**: barra propia en la parte superior del panel (simula `adw::TabView`). Pestañas de ancho mínimo con nombre, se encogen al abrir más, desplazables con rueda o Shift+Scroll. Arrastrar con mouse (si soportado) reordena o pasa al otro panel; botón medio cierra; menú contextual (clic derecho o Menú key): Duplicar, Cerrar, Cerrar otras. Atajos: Ctrl+T nueva, Ctrl+W cerrar, Ctrl+Tab siguiente, Ctrl+Shift+Tab anterior.
- **Barra de ruta**: breadcrumb clicable (usando bloques de texto con fondo resaltado al pasar cursor). Clic en zona vacía o **Ctrl+L** la convierte en `Input` editable con autocompletado de rutas (usando `dirname` + lista de carpetas).
- **Vistas** (Cambiar con Ctrl+1/2/3 o menú Vista):
  - **Columnas Miller** (Ctrl+1): cada nivel es una columna vertical; seleccionar carpeta abre siguiente columna a la derecha y hace scroll automático. La última columna puede mostrarse como lista detallada.
  - **Lista detallada** (Ctrl+2): tabla con columnas: Nombre, Ext, Tamaño, Fecha, Edad, Permisos. Ordenable por columna (clic en encabezado).
  - **Íconos** (Ctrl+3): grid de celdas con glifo grande (Unicode o Nerd Font) + nombre en 2 líneas.
- **Panel activo**: el que tiene el foco; se indica con un borde de color de acento o barra superior. **Tab** cambia de panel activo (excepto cuando se está escribiendo en un campo de texto, donde autocompleta). Las operaciones **F5** (copiar) y **F6** (mover) usan el otro panel como destino. F3 oculta el panel derecho, conservando sus pestañas.
- **Edad relativa**: texto con color de fondo según bucket (ver THEMES.md). Formato: `ahora`, `12s`, `5m`, `2h`, `3d`, `1M`, `1a`.
- **Barra de estado** del panel (última línea del área de contenido): `⟨n⟩ items, ⟨s⟩ selected, ⟨size⟩ selected, ⟨free⟩ free on ⟨mountpoint⟩`.

## 3. Vista previa y detalles

- **Imagen**: si el terminal soporta **sixel**, **kitty**, **iTerm2** o **UEC**, se renderiza escalada al área de preview. Si no, se muestra: `[IMG] ancho×alto tipo` y botón `Enter` para abrir con visor externo (`xdg-open`).
- **Texto/código**: área de solo lectura con resaltado de sintaxis vía `syntect` + tema de colores del UI. Límite configurável (default 1 MiB); si supera, muestra `Primeras N líneas` + indicador `[truncado]`.
- **Markdown**: se convierte a ANSI (negritas, subrayado, colores básicos) usando una gema similar a `mdcat`; enlaces `http(s)://` y `mailto:` son clicables (abren con `xdg-open` o copian).
- **PDF**: se extrae texto con `pdftotext` (poppler-utils) y se muestra como texto sin formato; botón `Enter` para abrir con visor externo.
- **Video/Audio**: se muestra metadatos (duración, códec, bitrate, dimensiones) vía `ffprobe` (si está instalado) o `mediainfo`; botón `Enter` para abrir con reproductor externo.
- **Carpeta**: número de elementos y tamaño total (calculado en background, cancelable). Se muestra un icono de carpeta con un lápiz si existe nota (`.tlacuache-notes.md`).
- **Detalles** (área lateral a la preview o debajo): Nombre, Tipo MIME, Tamaño, Creado, Modificado, Edad, Permisos, Propietario:Grupo, Octales, Inode (si aplica), Dimensiones (para imágenes/video).
- **Actualización de preview**: debounce ~120ms al cambiar selección. Cada solicitud lleva un `Cancellable`; al cambiar selección se cancela la anterior.
- **Qué se muestra**:
  - Un elemento → su preview + detalles.
  - Varios seleccionados → resumen: `⟨n⟩ files, ⟨m⟩ dirs, ⟨size⟩ total`.
  - Ninguno → preview de la carpeta actual (conteo/tamaño).

## 4. Terminal por panel

- **Widget**: PTY real usando `portable-pty` (fork + exec del shell del usuario: `$SHELL` o `/bin/bash`). Se crea de forma perezosa al primer **F4**.
- **Panel → terminal**: al cambiar carpeta en el panel, si la terminal está inactiva (sin proceso en foreground distinto al shell) se envía `cd -- <ruta escapada>\n` con `write()` al PTY. El escapado usa comillas simples POSIX: `'` → `'\''` (maneja espacios, comillas, saltos de línea, `-` inicial).
  - Antes de enviar, se verifica que el shell esté en foreground: se compara el PGID del PTY (`tcgetpgrp(fd)`) con el PID del shell. Si difieren (ej. se está viendo `vim` o `htop`), no se envía y se muestra indicador `[↺]` (desincronizado) con botón `[Sinc]` (Enter) para forzar sync.
- **Terminal → panel**: se habilita un `delegate` que escanea la salida del PTY en busca de secuencias **OSC 7** (`\e]7;file://... \e\\`). Si se detecta y la opción `sync_terminal_to_panel` está activa, el panel navega a esa carpeta.
  - Integración automática de shells: al crear el PTY, se lanza el shell con un pequeño script de inicialización (similar a bashrc/zshrc) que antepone un `PROMPT_COMMAND`/`precmd` para emitir OSC 7 en cada prompt. Se respaldan: **bash**, **zsh**, **fish**. En fish ya lo emite nativamente.
  - Se evita bucle: si el panel navegó por OSC 7, se marca y no se reenvía `cd` hasta que el usuario mueva explícitamente el panel.
- **Paleta y fuente**: se aplican los colores del tema activo al PTY (ansi colors) y se sugiere la fuente monoespaciada del tema (se muestra en un toast si no está disponible).
- **Copiar/pegar**: **Ctrl+Shift+C** / **Ctrl+Shift+V** (lee/escribe clipboard del sistema vía `arcane` o `wl-clipboard`/`xclip` dependiendo del session type).
- **Arrastrar-soltar**: al arrastrar un archivo del panel a la terminal, se pega su ruta escapada (lista de comando: `cp "<ruta1>" "<ruta2>"` o simplemente la ruta si se suelta sobre el prompt).
- **Ocultar/mostrar**: **F4** alterna la visibilidad de la terminal y recuerda su altura/ratio. Si el shell termina (`exit`), la terminal se descarta; el siguiente F4 lanza uno nuevo en la carpeta actual del panel.
- **Dentro de la terminal**: la tecla **Tab** pertenece al shell (autocompletado). Para salir de la terminal sin cerrarla: **Ctrl+Shift+Tab** (configurable en `[keys]` → `leave_terminal`). Para alternar visibilidad: **F4** (configurable → `toggle_terminal`).

## 5. Sidebar

- **Ancho**: mínimo 20 columnas, máximo 50% de la pantalla, default 30.
- **Lugares** (arriba): 
  - Inicio (`$HOME`)
  - Carpetas XDG (`$XDG_DOWNLOAD`, `$XDG_DOCUMENTS`, etc., se omiten si no existen o apuntan a `$HOME`)
  - Papelera (`trash:///` vía `gio` si está disponible, sinonimo `$HOME/.local/share/Trash`)
- **Unidades** (medio): 
  - `"Sistema"` (`/`) + todos los `mountpoints` de `/proc/self/mounts` o `gio::VolumeMonitor` (si `udisks2` + `dbus` disponible).
  - Para cada unidad: barra de uso (`[███░░░░░░░ 45%]`) con color según umbrales (≥80% amarillo, ≥90% rojo). Tooltip (al pasar cursor o presionar Enter) muestra: `total, usado, libre, porcentaje, sistema de archivos`.
  - Botones: `⏏` (expulsar/desmontar) y menú contextual (Abrir, Montar, Desmontar, Expulsar) — si la unidad no está montada, Abrir la monta primero.
- **Favoritos** (abajo): 
  - Lista de grupos nombrados. Cada grupo contiene rutas (se muestran con icono de carpeta). 
  - Arrastrar una carpeta desde cualquier panel al grupo la añade (se guarda la ruta absoluta o con `$HOME`).
  - Reordenar grupos y entradas dentro de grupo con arrastrar (si mouse soportado) o con **Alt+↑/↓** cuando el foco está en el favorito.
  - Persistidos en `config.toml` bajo `[[favorites]]`.
- **Barra de estado de sidebar**: `⟨n⟩ lugares, ⟨m⟩ unidades, ⟨k⟩ favoritos`.

## 6. Atajos de teclado (por defecto, remapeables en `[keys]` de config)

| Acción | Atajo |
|--------|-------|
| Abrir / entrar | Enter, doble clic (mouse) |
| Subir nivel | Backspace, Alt+↑ |
| Atrás / Adelante | Alt+← / Alt→ |
| Cambiar panel activo | Tab |
| Alternar 1/2 paneles | F3 |
| Mostrar/ocultar terminal del panel | F4 |
| Copiar a otro panel | F5 |
| Mover a otro panel | F6 |
| Nueva carpeta | F7 / Ctrl+Shift+N |
| Nuevo archivo vacío | Ctrl+Alt+N |
| Papelera | Supr |
| Borrado permanente | Shift+Supr (con confirmación) |
| Renombrar (varios → masivo con regex + vista previa) | F2 |
| Copiar / cortar / pegar archivos | Ctrl+C / Ctrl+X / Ctrl+V |
| Deshacer última operación | Ctrl+Z |
| Vista previa | Espacio (alternar) |
| Preferencias | Ctrl+, |
| Menú principal (tema, preferencias) | F10 |
| Sidebar | F9 |
| Sidebar más angosta / más ancha | Alt+Shift+← / Alt+Shift+→ |
| Ayuda (todos los atajos) | F1 |
| Filtro rápido | escribir directamente; Esc limpia |
| Mostrar ocultos | Ctrl+H |
| Ruta editable | Ctrl+L |
| Buscar desde carpeta actual (pestaña de resultados) | Ctrl+F; Esc detiene |
| Vista columnas / detalles / íconos | Ctrl+1 / Ctrl+2 / Ctrl+3 |
| Nueva pestaña / cerrar | Ctrl+T / Ctrl+W |
| Abrir terminal externa aquí | Ctrl+Alt+T |
| Enfocar sidebar (si visible) | Alt+D |
| Enfocar panel izquierdo | Alt+L |
| Enfocar panel derecho | Alt+R |
| Select all / invert selection | Ctrl+A / Ctrl+I |
| Enfocar filtro rápido | Alt+F |
| Enfocar barra de ruta | Alt+P |

### Modo filtro activo
- Mientras el filtro tiene texto:
  - Backspace borra un carácter del filtro.
  - Espacio inserta un espacio.
  - Esc limpia el filtro y muestra nuevamente el total de elementos.
- Sin filtro activo:
  - Backspace sube de nivel (mismo que Alt+↑).
  - Espacio alterna la vista previa (mismo que barra espaciadora).

### En terminal (foco en PTY)
- La mayoría de teclas pasan al shell.
- Dos excepciones capturadas por el panel (configurable):
  - `toggle_terminal` (default F4) → alterna visibilidad de terminal.
  - `leave_terminal` (default Ctrl+Shift+Tab) → mueve foco de vuelta al panel sin cerrar terminal.
- Los atajos de pestañas (Ctrl+T, Ctrl+W, Ctrl+Tab, etc.) solo están activos cuando el foco está en el panel activo y la terminal no tiene el foco.

## 7. Tema y estilo

- Ver `docs/THEMES.md` para definición de colores y variables CSS-equivalente.
- El tema se define en TOML y se carga al iniciar; se pueden crear temas propios en `~/.config/tlacuache-tui/themes/`.
- Los temas afectan a:
  - Colores de texto y fondo de cada widget (lista, barra de ruta, preview, terminal, sidebar, barra de estado, header, pestañas).
  - Colores de edad relativa (buckets).
  - Colores de barra de progreso de operaciones.
  - Colores de resaltado de sintaxis (se genera un tema para `syntect` a partir del mismo).
  - Colores de cursor y selección.
  - Estilo de bordes (simple, doble, rounded) y grosor.
- El tema por defecto es `nord` (derivado de Nord theme). Otros incluidos: `consola`, `claro`, `cyberpunk`, `talavera`.
- Se puede seguir el modo del sistema (`follow_system = true`) usando `dark` y `light` temas mapeados (ej. dark → `nord`, light → `claro`).
- Los íconos usan **Nerd Fonts** o glifos Unicode de respaldo (ej.  carpeta,  texto,  audio,  video,  imagen,  código,  archivo,  configuración).