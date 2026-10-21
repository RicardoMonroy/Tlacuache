# Roadmap — Tlacuache TUI

## v0.1 — "lo uso a diario en la terminal"
- [x] Workspace básico con dos crates (core y tui)
- [x] Estructura de archivos y lógica de `tlacuache-tui-core`:
  - [x] `entry.rs`, `sort.rs`, `filter.rs`, `age.rs`
  - [x] `history.rs` (atrás/adelante por pestaña)
  - [x] `config.rs` (carga TOML, defaults)
  - [x] `keymap.rs` (mapeo de acciones a atajos)
  - [x] `shell.rs` (escapado de rutas)
  - [x] `theme.rs` (parsing de temas TOML)
  - [x] `filetype.rs` (MIME → categoría/glifo)
  - [x] `ops/` (modelo de operación y cola; el journal para deshacer aún no se usa)
- [x] Lógica de sistema de archivos en `fs/`:
  - [x] `listing.rs` (listado asíncrono con gio o std::fs fallback)
  - [x] `volumes.rs` (monteo de unidades con udisks2/dbus o parsing de /proc/mounts)
  - [x] `ops_runner.rs` (ejecución de operaciones con progreso, cancelación y conflictos)
- [x] Capa TUI en `tlacuache-tui`:
  - [x] Manejo de eventos con crossterm (teclado, mouse, redimension)
  - [x] Layout inicial: header, sidebar, área de paneles (1/2)
  - [x] Widget de pestañas (tab strip)
  - [x] Barra de ruta editable (path bar) con autocompletado de carpetas (Tab / Shift+Tab)
  - [x] Vista de lista detallada
  - [x] Vistas: columnas Miller (Ctrl+1/Alt+1), íconos en cuadrícula (Ctrl+3/Alt+3)
  - [x] Panel de preview (texto con resaltado de sintaxis)
  - [x] Panel de terminal (PTY por panel con sincronización OSC 7 para bash/zsh/fish)
  - [x] Barra de estado de panel
  - [x] Sidebar con unidades, lugares, favoritos
  - [x] Sidebar: barra de uso de las unidades (aviso ≥ 80 %, error ≥ 90 %)
- [x] Operaciones básicas: copiar, mover, crear carpeta y archivo, borrar (papelera), borrado permanente, renombrar simple
- [x] Cola de operaciones con progreso y cancelación
- [x] Configuración en TOML
- [x] Recarga en vivo de la configuración (config.toml y tema de usuario)
- [x] Temas incluidos: nord, consola, claro (carga y aplicación)
- [x] Atajos de teclado configurables (`[keys]`) y ayuda con F1 (F2-F9, Ctrl+L, Ctrl+H, etc.)
- [x] Compilación y ejecución: `cargo run -p tlacuache-tui`
- [x] Instalación local: `scripts/install-local.sh` (copia binario, crea config, .desktop opcional, copia los temas incluidos)

## v0.2 — Enriquecimiento de previews y funcionalidades avanzadas
- [ ] Preview de imágenes con soporte de gráficos terminal:
  - [ ] Detección de capacidad de sixel/kitty/iTerm2/UEC
  - [ ] Renderizado de imágenes escaladas (usando crates de imagen y protocolos de terminal)
  - [ ] Fallback a metadatos cuando no hay soporte gráfico
- [ ] Preview de video/audio con metadatos (ffprobe/mediainfo)
- [ ] Preview de PDF con extracción de texto (poppler o pdftotext)
- [ ] Preview de Markdown renderizado a ANSI (negritas, listas, enlaces)
- [ ] Resaltado de sintaxis mejorado con syntect y temas derivados del UI theme
- [ ] Miniaturas (thumbnails):
  - [ ] Implementación de caché freedesktop en `~/.cache/thumbnails`
  - [ ] Generación asíncrona de thumbnails para imágenes, PDF, video
  - [ ] Uso en vista de íconos cuando el terminal lo soporta
- [ ] Notas por carpeta (`.tlacuache-notes.md`):
  - [ ] Detección automática y muestra en preview de carpeta
  - [ ] Edición con `$EDITOR` al presionar Enter en nota existente o crear nueva
  - [ ] Guardado automático al perder foco o cada 5 segundos
- [ ] Búsqueda recursiva:
  - [ ] Por nombre (substrings, case-insensitive, acents insensitive)
  - [ ] Por contenido (grep-like, con límites de tamaño y líneas)
  - [ ] Pestaña de resultados con acciones (copiar, mover, etc.)
  - [ ] Cancelable y progreso
- [ ] Renombrado masivo:
  - [ ] Diálogo con vista previa en vivo
  - [ ] Soporte de regex con captures ($1, $2) y contadores ({n}, {n:3})
  - [ ] Detección y resolución automática de conflictos
  - [ ] Deshacer con operación inversa
- [ ] Mejoras en terminal:
  - [x] Integración automática de shell (osc 7) para bash, zsh, fish
  - [x] Indicador de desincronización visual ([↺])
  - [ ] Soporte para arrastrar-soltar de panel a terminal (pega ruta escapada)

## v0.3 — Productividad y integración profunda
- [ ] Etiquetas/colores de archivos (atributos extendidos `user.xdg.tags`):
  - [ ] Lectura/escritura de tags via `attr` (Linux xattr)
  - [ ] Columna de tags en vista detallada
  - [ ] Asignación rápida con atajos (Ctrl+1-9 para colores predefinidos)
- [ ] Comparar y sincronizar carpetas entre paneles:
  - [ ] Vista comparativa (lado a lado o diff unificado)
  - [ ] Acciones: copiar faltantes, sobrescribir más reciente, etc.
- [ ] Navegación de archivos comprimidos:
  - [ ] Tratar .zip, .tar, .gz, .bz2, .xz como carpetas virtuales
  - [ ] Listado interno sin extraer (usando crates como `zip`, `tar`)
  - [ ] Escritura de archivos dentro del compreso (crea nuevo archivo)
- [ ] Integración con git:
  - [ ] Columna de estado git (modified, staged, untracked, etc.) en vista detallada
  - [ ] Indicador en barra de ruta cuando el directorio es un repo
  - [ ] Acciones rápidas: `git status`, `git log --oneline` en modal
- [ ] Mejoras de rendimiento:
  - [ ] Cacheado de metadata de archivos (tamaño, fechas, tipo MIME)
  - [ ] Pre-carga de vistas adyacentes en columnas Miller
  - [ ] Límites configurables de resultados de búsqueda
- [ ] Empaquetado:
  - [ ] PKGBUILD para AUR (`tlacuache-tui` y `tlacuache-tui-git`)
  - [ ] Scripts de generación de man page y completados para bash/zsh/fish
  - [ ] Desktop file opcional para lanzar desde menú de aplicaciones (en entornos GUI)

## v0.4 — Pulido y estabilidad
- [ ] Pruebas de integración mejoradas (mock de terminal, sistema de archivos)
- [ ] Documentación completa de todos los atajos y opciones de config
- [ ] Traducción de UI a otros idiomas (español por defecto, estructura para i18n)
- [ ] Accesibilidad: mejor contraste, navegación solo con teclado, soporte para lectores de pantalla básicos
- [ ] Seguridad: saneado de rutas, prevención de path traversal, límites de recursión en operaciones
- [ ] Internacionalización de formatos de fecha/hora (respeto de locale)
- [ ] Soporte para protocolos de archivo remotos mediante gio (SFTP, SMB, WebDAV) - opcional, requiere gio completo

## Estado actual
**v0.1** está completa: dos paneles con pestañas; vistas de lista detallada, columnas Miller e
íconos; barra de ruta con autocompletado; vista previa de texto con resaltado; terminal integrada
por panel y sincronizada con el panel; operaciones de archivos con cola, conflictos, papelera y
borrado permanente; barra lateral con lugares, unidades (con barra de uso) y favoritos; temas nord,
consola y claro; configuración TOML con recarga en vivo; atajos configurables con ayuda en F1;
mouse; y script de instalación local.

Pendiente fuera de la lista de v0.1: el journal de operaciones (deshacer, Ctrl+Z) existe en el
modelo pero no se usa; los temas cyberpunk y talavera no tienen paleta definida en THEMES.md; el
resaltado de sintaxis sigue con base16-ocean.dark (v0.2 lo deriva del tema). La integración OSC 7
con bash/zsh/fish, listada en v0.2, ya está hecha.
