# PRD — Tlacuache TUI

## 1. Visión

Un gestor de archivos para Linux, rápido y orientado a teclado, que lleve la experiencia de **Tlacuache Browser** (columnas Miller, doble panel, vista previa, terminal integrada por panel) a una **interfaz de texto (TUI)** que funcione en cualquier terminal moderno (Alacritty, Kitty, WezTerm, foot, GNOME Terminal, Konsole, etc.) y en sesiones SSH.

Mismo flujo de trabajo, misma lógica de núcleo (`tlacuache-tui-core`), misma configuración, misma filosofía: **teclado primero, ratón opcional**.

## 2. Problema

- No existe un gestor de archivos TUI en Linux que combine **columnas Miller + doble panel + vista previa rica + terminal integrada por panel** sincronizada.
- `ranger`, `lf`, `nnn`, `yazi` son excelentes pero: nada de columnas Miller reales, terminal integrada limitada o inexistente, vista previa solo texto/imágenes básicas.
- `midnight commander` es doble panel clásico, sin columnas Miller, sin vista previa moderna, sin terminal integrada real.
- Desarrolladores que viven en la terminal (SSH, contenedores, servidores headless) pierden la productividad de Tlacuache Browser.

## 3. Usuario objetivo

- Primario: el autor (desarrollador, Arch + Wayland/Hyprland, usa terminal como entorno principal).
- Secundario: administradores de sistemas, desarrolladores remotos, usuarios de tiling window managers que prefieren TUI sobre GUI.

## 4. Alcance

### MVP (v0.1) — "lo uso a diario en la terminal"

- Ventana TUI con **barra lateral** + **área central con 1 o 2 paneles** (alternar con **F3**).
- Por panel: **pestañas**, barra de ruta (breadcrumb editable, **Ctrl+L**), **vistas**: Columnas Miller, Lista detallada, Íconos (glifos Unicode).
- Navegación completa con teclado; historial atrás/adelante por pestaña.
- Columnas de detalle: nombre, extensión, tamaño, fecha, **edad relativa con color** (horas/días/meses).
- Operaciones: copiar, mover, renombrar (**F2**), crear carpeta/archivo, enviar a papelera, **F5/F6** copiar/mover al otro panel.
- **Cola de operaciones** con progreso y cancelación (no bloquea la UI).
- **Vista previa por panel** (Espacio): imágenes (sixel/kitty/ITerm2 si el terminal lo soporta, sino metadatos), texto/código con resaltado (syntect), Markdown renderizado a texto/ANSI, PDF (texto extraído), video/audio (metadatos), carpetas (conteo/tamaño en background).
- **Terminal por panel** (**F4**): PTY real (`portable-pty` + `vte` parser) con sincronización bidireccional (panel→terminal `cd` cuando inactiva; terminal→panel via OSC 7).
- **Barra lateral**: unidades (montaje/desmontaje con `gio`/`udisks2` via `dbus`), lugares XDG (Inicio, Descargas, Documentos…), favoritos agrupados.
- Filtro rápido de la carpeta actual (escribir para filtrar).
- Archivos ocultos (mostrar/ocultar con **Ctrl+H**).
- Configuración en TOML (`~/.config/tlacuache-tui/config.toml`) y temas en TOML (`~/.config/tlacuache-tui/themes/`).
- **Ratón opcional**: clic para seleccionar, rueda para scroll, arrastrar-soltar entre paneles (si el terminal lo reporta via crossterm).

### v0.2

- Búsqueda recursiva (nombre y contenido) en background con pestaña de resultados.
- Renombrado masivo con regex y vista previa del resultado (**F2** con varios seleccionados).
- Miniaturas: generación en background, caché freedesktop, muestra solo en terminales con gráficos (sixel/kitty).
- Notas/pendientes por carpeta (archivo oculto `.tlacuache-notes.md`).
- Iconos de carpeta personalizables (glifos Nerd Font).

### v0.3+

- Etiquetas/colores de archivos (atributos extendidos `user.xdg.tags`).
- Comparar/sincronizar carpetas entre paneles.
- Archivos comprimidos navegables (zip/tar) como carpetas.
- Integración con git (estado en columna).
- Paquete en AUR (`tlacuache-tui` y `tlacuache-tui-git`).

## 5. No-objetivos

- Soporte para Windows o macOS (solo Linux; `portable-pty` usa PTY nativos de Linux).
- Acceso remoto (SFTP/SMB) en MVP; `gio` + GVfs puede llegar después.
- Ser un reemplazo del escritorio.
- GUI de cualquier tipo (ni GTK, ni WebView, ni Electron).

## 6. Requisitos no funcionales

- Arranque en frío < **300 ms** en hardware moderno (sin GTK, más ligero).
- Abrir carpeta de **10 000 archivos** sin congelar la UI (listado incremental + listas virtualizadas en ratatui).
- Funcionar en **Wayland, X11, TTY, SSH** (cualquier terminal con soporte ANSI básico; gráficos solo si el terminal los soporta).
- Memoria en reposo < **80 MB** con dos paneles y una terminal abierta.
- 100% Rust, sin dependencias de sistema pesadas (solo `libdbus`/`udisks2` para unidades, opcional).

## 7. Métrica de éxito

El autor lo usa como gestor de archivos principal en terminal durante **2 semanas** sin volver a `yazi`/`ranger`/`lf` ni a la versión GUI.