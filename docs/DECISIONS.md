# Decisiones de arquitectura — Tlacuache TUI

## ADR-001: Selección de biblioteca TUI
**Estado:** Aceptado  
**Contexto:** Necesitamos construir una interfaz de texto que sea portable, eficiente y con buen soporte para widgets complejos (tablas, listas virtualizadas, paneles divididos).  
**Alternativas consideradas:**
- `ratatui` (antes `tui-rs`): maduro, activo, basado en `crossterm`, soporta listas virtualizadas, buen ecosistema.
- `iced`: enfocado en GUI aunque tiene modo experimental de terminal, menos maduro para TUI complejo.
- `orbtk`: basado en WebAssembly, overkill para TUI puro.
- `conrod`: similar a orbtk, más enfocado en GUI.
- Construir desde cero con `crossterm` + `termion`: reinventar la rueda, mucho trabajo para widgets básicos.
**Decisión:** Usar `ratatui` versión 0.28+ por su madurez, documentación activa y compatibilidad con `crossterm` para manejo de eventos de teclado, mouse y redimension.  
**Consecuencias:** 
- Dependencia de `crossterm` para entrada/salida de terminal.
- Necesidad de aprender el paradigma de widgets inmediatos de ratatui (pero con estado retenido).
- El widget de lista virtualizada (`ratatui::widgets::StatefulList` o `TableState`) será clave para manejar 10k+ entradas.

## ADR-002: Arquitectura basada en capas (core vs tui)
**Estado:** Aceptado  
**Contexto:** Queremos reutilizar la máxima lógica posible entre la versión GUI (Tlacuache Browser) y esta TUI, además de facilitar pruebas unitarias.  
**Alternativas:**
- Monorepo único donde todo esté mezclado (lógica + UI). Dificulta pruebas y reuso.
- Dos crates completamente separados sin dependencia alguna (duplicación de lógica).
- Tres crates: core, gui, tui (pero no tenemos planes de mantener la versión GUI en este repo).
**Decisión:** Dos crates:
- `tlacuache-tui-core`: lógica pura sin dependencias de TUI o GUI. Contiene: modelos de datos (FileEntry), historial, filtrado, ordenado, edad relativa, configuración, tema, operaciones de archivo, shell::quote, tipo MIME, preview renderers (lógica de extracción de texto, generación de thumbnails, etc.), búsqueda, renombrado masivo.
- `tlacuache-tui`: capa de presentación específica para ratatui/crossterm. Contiene: aplicación, layout, widgets específicos (tab bar, path bar, views, preview widget, terminal widget, sidebar, diálogo).
**Consecuencias:**
- La comunicación entre capas se hace mediante clonación de datos estructurados (ej. `Vec<FileEntry>`) o mediante interfaces de solo lectura (`&[FileEntry]`).
- Los tests unitarios pueden enfocarse en `core` sin necesidad de inicializar una terminal.
- La capa `tui` mantiene todo el estado de UI (scroll, pestañas activas, visibilidad de paneles, etc.).

## ADR-003: Gestión de terminal embebida
**Estado:** Aceptado  
**Contexto:** Queremos una terminal real por panel, sincronizada bidireccionalmente con el panel, como en la versión GUI.  
**Alternativas:**
- Usar una librería de emulación de terminal como `vte` (pero requiere GTK bindings, overkill).
- Usar `async-process` + `tokio::process::Command` y capturar stdout/stderr (no es una terminal real, no soporta aplicaciones interactivas como vim, htop, etc.).
- Usar `libtermkey` o `termios` directamente (bajo nivel, manejo complejo de secuencias de escape).
- Usar `portable-pty` (multiplataforma, pero en Linux usa PTY nativos) + un parser de secuencias ANSI/OSC nosotros mismos.
**Decisión:** Usar `portable-pty` para crear el PTY y ejecutar el shell del usuario. Implementar un parser sencillo en Rust para:
  - Detectar secuencias **OSC 7** (current directory) para sincronizar terminal → panel.
  - Aplicar colores ANSI básicos (16-colores) si se quiere que la salida de comandos como `ls --color` se vea con los colores del tema (opcional, se puede dejar al terminal real pero estamos dentro de la TUI, así que sí interpretamos).
  - Manejar el tamaño del viewport (cuando el usuario redimensiona el panel de terminal, se envía `WINCH` al proceso hijo).
**Consecuencias:**
- Dependencia de `portable-pty` y `nix` (para tcgetpgrp al verificar si el shell está en foreground antes de enviar `cd`).
- Necesidad de manejar correctamente la limpieza del PTY cuando el proceso hijo termina (evitar zombies).
- La integración de shells (para generar OSC 7 automáticamente) se hará mediante un pequeño script de inicialización inyectado al lanzar el shell (modificando brevemente su entorno de inicio).

## ADR-004: Estrategia de listado de directorios y virtualización
**Estado:** Aceptado  
**Contexto:** Debemos poder listar directorios con miles de archivos sin bloquear la UI y con uso razonable de memoria.  
**Alternativas:**
- Cargar todo el directorio en memoria (`Vec<FileEntry>`) y luego filtrar/ordenar: simple pero no escala a 100k+ archivos.
- Usar `gio::ListModel` como en GTK (DirectoryList + MapListModel + FilterListModel + SortListModel): poderoso pero implica llevar gran parte del modelo GObject a Rust o usar bindings pesados.
- Implementar nuestro propio modelo paginado: cargar en chunks de N entradas, mantener solo lo necesario para la vista actual.
- Usar una base de datos SQLite temporal para almacenar metadata y hacer consultas filtradas/ordenadas (overkill).
**Decisión:** Enfoque híbrido inspirado en el modelo GTK pero adaptado a TUI:
  - Usar `gio::File::enumerate_children_async` (o `std::fs::read_dir` + polling como fallback) para obtener un flujo asíncrono de `FileInfo`.
  - A medida que llegan los resultados, se van empujando a un `Vec<FileEntry>` **pero** se limita su crecimiento a un máximo configurable (ej. 10 000 entradas) con política de FIFO o LRU si se supera (aunque el objetivo es poder mostrar al menos lo que quepa en pantalla + buffer).
  - Sin embargo, para la **virtualización verdadera**, solo mantendremos en memoria las entradas que están actualmente visibles o cerca del viewport (ej. 20 líneas arriba y abajo). Esto implica:
    - Mantener un `Vec<FileEntry>` completo **solo** cuando el número total de archivos es pequeño (< umbral, ej. 2000).
    - Para directorios grandes, no almacenar todo el vector; en su lugar, ofrecer una interfaz que pueda recuperar la entrada i-ésima bajo demanda (llamando nuevamente al sistema de archivos o usando un caché LRU de resultados ya vistos).
  - Dado la complejidad, en v0.1 implementaremos la solución simple pero con límite superior: cargaremos hasta `max_entries` (default 10 000) y si el directorio tiene más, mostraremos un indicador `[+más]` y se podrá usar búsqueda para acotar. La virtualización completa se dejará para v0.2+ usando una crate como `async-trait` + caché LRU o una implementación de paginación manual.
**Consecuencias:**
- En v0.1, la UI podría tardar en mostrar los primeros resultados si el directorio es muy grande y estamos esperando a acumular 10k entradas antes de comenzar a renderizar. Para mitigar, comenzaremos a renderizar tan pronto como tengamos al menos una pantalla llena de entradas.
- El uso de memoria estará acotado por `max_entries * sizeof(FileEntry)`.
- Se añadirá una opción en config para ajustar `max_entries` o desactivar el límite (cargar todo, riesgo de OOM).

## ADR-005: Tema y sistema de colores
**Estado:** Aceptado  
**Contexto:** La versión GUI usa temas TOML que definen colores que se aplican a GTK y a la terminal VTE. En la TUI necesitamos traducir esos colores a atributos de `ratatui::Style` y posiblemente a paletas ANSI para la terminal embebida.  
**Alternativas:**
- Mantener los mismos archivos TOML de tema y mapear cada color a un `ratatui::Color::Rgb(r,g,b)` (soportado si el terminal tiene truecolor).
- Convertir los temas a paletas de 16 o 256 colores ANSI y usar esos índices.
- Generar un tema para `syntect` (resaltado de sintaxis) a partir de los mismos colores.
**Decisión:** 
- Mantener el formato TOML de temas idéntico al de la versión GUI para facilitar el intercambio de temas.
- Al cargar un tema, convertir cada color especificado en hex (`#RRGGBB`) o nombre CSS a:
  - `ratatui::Color::Rgb` para uso directo en widgets (soportado en la mayoría de terminals modernos que aceptan secuencias OSC 4 para truecolor o usan directamente RGB).
  - Si el terminal no soporta truecolor (se detecta mediante consulta de `COLORTERM` o respuesta a `ESC[?6c`), mapear el color RGB al más cercano de la paleta ANSI 256-colores usando una distancia euclidiana simple en espacio RGB.
  - Generar un tema para `syntect` usando las mismas couleurs RGB (syntect soporta truecolor).
  - Definir en el tema TOML variables adicionales para la TUI si fuera necesario (ej. `border_style`, `cursor_style`), pero por ahora reutilizaremos las mismas.
**Consecuencias:**
- Los temas diseñados para la versión GUI funcionarán sin cambios en la TUI siempre que el terminal soporten truecolor (la mayoría lo hacen: xterm-256color, gnome-terminal, konsole, alacritty, kitty, wezterm, etc.).
- En terminals antiguos o conservadores (linux console, algunos SSH clients), los colores se aproximarán a la paleta 256-colores.
- Se ofrecerá un modo de "compatibilidad" que fuerce el uso de 16-colores ANSI estándar para entornos muy restrictivos.

## ADR-006: Persistencia de estado de sesión
**Estado:** Aceptado  
**Contexto:** Queremos recordar entre ejecuciones: pestañas abiertas con sus rutas, historial atrás/adelante, tamaños de paneles, posición de scroll, visibilidad de sidebar y terminal.  
**Alternatives:**
- Guardar todo en un único archivo JSON o TOML en `~/.config/tlacuache-tui/`.
- Usar una base de datos SQLite ligera.
- Guardar en `~/.local/state/` siguiendo el estándar XDG Base Directory.
**Decisión:** 
- Usar `~/.local/state/tlacuache-tui/session.toml` (creado si no existe) para guardar:
  - Lista de pestañas por panel (ruta activa, índice de scroll en la vista, modo de vista).
  - Historial atrás/adelante por pestaña (como una pila de `gio::File` o strings de ruta).
  - Tamaños relativos de los paneles (porcentaje de pantalla ocupada por sidebar, panel izquierdo, panel derecho, preview, terminal).
  - Estado de visibilidad: sidebar (colapsada o no), terminal del panel izquierdo y derecho.
  - Último tema usado.
  - Último filtro aplicado por pestaña (si se quiere persistir entre reinicios, aunque por defecto no se persiste para evitar sorprender al cambiar de directorio).
- El formato será TOML para legibilidad y facilidad de edición manual.
- Se guardará al salir de la aplicación limpiamente y se cargará al iniciar.
- Si el archivo está corrupto o contiene rutas que ya no existen, se ignorará esa entrada y se comenzará con el estado por defecto.
**Consecuencias:**
- Dependencia de la crate `serde` para (de)serialización.
- Necesidad de manejar errores de IO al leer/escribir el archivo de estado (mostrar toast pero continuar).
- Se debe tener cuidado de no guardar información sensible (rutas a directorios privados) si el usuario comparte su estado.toml; sin embargo, está en su directorio personal bajo XDG state, así que asumimos que el usuario confía en su propio entorno.

## ADR-007: Envío de operaciones a paperera y borrado permanente
**Estado:** Aceptado  
**Contexto:** En la versión GUI, las operaciones de borrado van a la papelera por defecto (usando `gio::File::trash_async`) y el borrado permanente requiere Shift+Supr y confirmación.  
**Alternatives:**
- Siempre borrar permanentemente (como `rm -rf`), más simple pero arriesgado.
- Usar únicamente la papelera y no ofrecer borrado permanente.
- Implementar nuestra propia papelera moviendo archivos a `~/.local/share/Trash` siguiendo el estándar freedesktop.
**Decisión:** 
- Reutilizar `gio::File::trash_async` cuando esté disponible (la mayoría de las distribuciones modernas de Linux tienen GVfs instalado y funcionando en sesiones de usuario).
- Como fallback, si `gio` no puede realizar la operación de trash (por ejemplo, en un entorno mínimo sin dbus), implementaremos nuestra propia lógica de trash siguiendo el estándar freedesktop:
  - Mover el archivo a `$HOME/.local/share/Trash/files/<nombre>`.
  - Crear un archivo de info en `$HOME/.local/share/Trash/info/<nombre>.trashinfo` con las rutas de origen, fecha de borrado, etc.
  - Al mostrar laPapelerada en la sidebar, leer esos .trashinfo para mostrar origen y fecha.
  - Vaciar la papelera eliminando contenido de ambas carpetas.
- El borrado permanente (Shift+Supr) mostrará un modal de confirmación con el número de archivos y su tamaño total, y requerirá confirmación explícita.
**Consecuencias:**
- Añadir lógica de fallback aumenta el tamaño del código pero garantiza funcionalidad en entornos minimalistas (contenedores, sistemas embebidos).
- Se probará tanto en sistemas con GVfs como sin él (desinstalando paquetes de gvfs comúnmente disponibles).
- El usuario podrá configurar en `config.toml` si quiere usar la papelera por defecto o no (clave `general.confirm_trash` invertiría el comportamiento, pero por defecto `confirm_trust = false` significa que ir a papelera no pide confirmación, mientras borrado permanente sí).

## ADR-008: Soporte de mouse en la TUI
**Estado:** Aceptado  
**Contexto:** Muchos terminals modernos soportan informes de eventos de mouse (clic, rueda, arrastrar). Queremos aprovecharlo para mejorar la usabilidad sin sacrificar la orientación al teclado.  
**Alternatives:**
- Desactivar completamente el mouse (teclado únicamente).
- Habilitarlo solo para acciones específicas (seleccionar texto en preview, cambiar tamaño de paneles).
- Habilitarlo ampliamente donde tenga sentido (clic en elementos para seleccionar, arrastrar para reordenar pestañas o mover archivos entre paneles, rueda para scroll).
**Decisión:** 
- Habilitar el reporteo de eventos de mouse mediante `crossterm` (`EnableMouseCapture`).
- Interpretar los eventos de la siguiente manera:
  - **Clic izquierdo**:
    - En barra de ruta: si se clic en un breadcrumb, navegar a esa carpeta.
    - En header: clic en botones de menú (icono de hamburguesa, etc.) para activarlos.
    - En área de lista/columnas/icons: seleccionar el archivo bajo el cursor (si no había selección, iniciar selección simple; si había selección con Ctrl o Shift, modificar según modéificador).
    - En sidebar: activar lugar/unidad/favorito bajo el cursor.
    - En pestañas: clic en nombre de pestaña para activarla; clic en botón de cierre (x) para cerrarla; arrastre de nombre de pestaña a otro panel para moverla.
    - En barra de estado: ignorar o mostrar tooltip.
    - En preview: si se soporta selección de texto (en preview de texto/markdown), iniciar selección de texto; si se hace doble clic, seleccionar palabra; triple clic, línea.
    - En terminal: pasar el evento al shell (muchos shells pueden usar mouse para selección de texto si se habilita en su configuración, pero por ahora lo pasaremos tal cual; el usuario puede querer desactivar el reporteo de mouse dentro de la terminal si interfere con aplicaciones como vim o mc).
  - **Rueda (scroll up/down)**:
    - Cuando el foco está en un área desplazable (lista, columnas, icons, preview de texto, sidebar, etc.): scroll de esa área.
    - Cuando el foco está en la terminal: pasar al shell (muchos shells usan rueda para scroll del historial de comandos).
    - En caso de que el área bajo el cursor no sea scrollable, intentar propagar el evento al contenedor padre (ej. si está en el header pero el header no scrollea, no hacer nada).
  - **Arrastrar con botón izquierdo presionado**:
    - Desde un archivo en el panel hacia otro panel: iniciar operación de copiar (si se mantiene Ctrl) o mover (si no) al soltar sobre el área de contenido del otro panel.
    - Desde un archivo hacia la terminal: al soltar, pegar la ruta escapada del archivo (como si se hubiera escrito con el teclado).
    - Desde la barra de título de un panel hacia otro lado: redimensionar el panel (si estamos en el borde).
    - Desde el separador entre sidebar y área central: redimensionar ancho de sidebar.
    - Desde el separador entre panel y preview/terminal: redimensionar esa división.
    - Desde una pestaña arrastra hacia fuera del tab strip: crear una nueva ventana (no implementado en v0.1, pero se reservará la acción para futuro multi-ventana o détach).
- El mouse se puede desactivar completamente mediante una opción en config (`general.enable_mouse = false`) o temporalmente manteniendo presionada la tecla `Shift` al hacer clic (muchos terminals liberan el mouse a la aplicación cuando se mantiene Shift).
**Consecuencias:**
- Añadir lógica de manejo de mouse aumentará ligeramente el tamaño del código de widgets.
- Mejorará la experiencia de usuario para aquellos que vienen de entornos GUI y están acostumbrados al mouse para tareas simples.
- No afectará negativamente a usuarios de teclado únicamente, ya que el mouse es opcional y se puede desactivar.
- Se deben tener en cuenta problemas de rendimiento si se procesan muchos eventos de mouse en áreas de alta densidad (ej. mover el mouse rápidamente sobre una lista grande): se limitará la frecuencia de actualización mediante debouncing o simplemente actualizando a la velocidad de renderizado de la TUI ( típicamente 60fps máximo, pero limitado por la tasa de eventos del terminal).