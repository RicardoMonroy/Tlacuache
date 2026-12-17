# Setup — Tlacuache TUI

Guía para compilar, instalar y ejecutar Tlacuache TUI en diferentes distribuciones Linux.

## Requisitos del sistema

### Dependencias de compilación
- **Rust** toolchain estable (≥ 1.70, recomendado 1.75+)
  - Instalar con `rustup`: `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`
- **Compilador C** y herramientas básicas (`make`, `gcc` o `clang`, `pkg-config`)
- **Dependencias de sistema** (varía por distribución):
  - `glib2` y `gio-2.0` (para monitorización de archivos y acceso a unidades)
  - `libdbus-1` y development headers (opcional, para detección de unidades vía udisks2)
  - `udisks2` (opcional, para montar/desmontar unidades desde la sidebar)
  - `poppler-glib` o `poppler-utils` (opcional, para vista previa de PDF)
  - `ffmpeg` o `avconv` (opcional, para miniaturas de video y metadatos de audio/video)
  - `libjpeg-turbo`, `libpng`, `giflib` (opcional, para generación de miniaturas de imagen)
  - `ttf-jetbrains-mono` o cualquier fuente monoespaciada Nerd Font (opcional, para glifos ricos)
  - `scdoc` (opcional, para generar páginas man)

### Dependencias de tiempo de ejecución (opcionales pero recomendadas)
- Un terminal que soporte **truecolor** y preferiblemente **códigos de posición del cursor** (casi todos los modernos lo hacen):
  - Alacritty, Kitty, WezTerm, foot, GNOME Terminal (≥ 3.28), Konsole, xterm, etc.
- Para gráficos en preview de imágenes (sixel/kitty/iTerm2/UEC):
  - **Kitty** (soporte nativo de su protocolo de gráficos)
  - **iTerm2** (en macOS, pero también hay versiones de Linux que lo soportan mediante parches)
  - **Terminales compatibles con sixel**: xterm (con parches), mlterm, certains terminales basados en libvte.
  - **UEC (Unicode Escape Code)**: todavía experimental, pocos terminales lo soportan nativamente.
- Herramientas para previsualización de contenido:
  - `w3m` o `lynx` (opcional, para vista previa de HTML en texto)
  - `highlight` o `source-highlight` (opcional, alternativa a syntect para resaltado de sintaxis)
  - `bat` (opcional, otra forma de vista previa de texto con sintaxis)

## Instalación de dependencias por distribución

### Arch Linux y derivadas (Manjaro, EndeavourOS)
```bash
sudo pacman -S --needed base-devel rustup
rustup default stable
sudo pacman -S --needed pkgconf glib2 gio udisks2 poppler ffmpeg ffmpegthumbs \
    jetbrains-mono ttf-nerd-fonts-symbols scdoc
```

### Debian, Ubuntu y derivadas
```bash
# Instalar toolchain de Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source ~/.cargo/env
rustup default stable

# Dependencias de sistema
sudo apt update
sudo apt install -y build-essential pkg-config libglib2.0-dev libgio2.0-dev \
    libudisks2-dev libdbus-1-dev libpoppler-glib-dev poppler-utils \
    ffmpeg libavcodec-dev libavformat-dev libavutil-dev \
    libjpeg-dev libpng-dev libgif-dev \
    fonts-jetbrains-mono fonts-nerd-fonts-source-code-pro \
    scdoc
```

### Fedora, RHEL, CentOS Stream
```bash
sudo dnf install @development-tools rustup
rustup default stable
sudo dnf install -y pkgconf glib2-devel gio-devel udisks2-devel poppler-glib-devel \
    poppler-utils ffmpeg ffmpeg-devel \
    libjpeg-turbo-devel libpng-devel giflib-devel \
    jetbrains-mono-fonts mozilla-fira-code-fonts \
    scdoc
```

### openSUSE
```bash
sudo zypper install -t pattern devel_basis
rustup default stable
sudo zypper install -y pkg-config glib2-devel gio-devel udisks2-devel poppler-glib-devel \
    poppler-utils ffmpeg ffmpeg-devel \
    libjpeg8-devel libpng-devel giflib-devel \
    jetbrains-mono-fonts fira-code-fonts \
    scdoc
```

## Compilación y ejecución local

Desde la raíz del repositorio:
```bash
# Compilar en modo debug (rápido, para desarrollo)
cargo build

# Compilar en modo release (optimizado)
cargo build --release

# Compilar y ejecutar en un paso (los argumentos van después de --)
cargo run -p tlacuache-tui -- [CARPETA]

# Ejecutar directamente desde el directorio de target
./target/debug/tlacuache-tui   # o ./target/release/tlacuache-tui
```

Opciones de línea de comandos (`tlacuache-tui --help`):
- `CARPETA`: carpeta inicial (por defecto la carpeta personal).
- `-c, --config RUTA`: usar otro archivo de configuración.
- `--print-default-config`: imprimir la plantilla de configuración comentada y salir.

La aplicación no crea archivos al arrancar: si `~/.config/tlacuache-tui/config.toml` no existe, usa los
valores por defecto. Para tener la plantilla comentada:
```bash
mkdir -p ~/.config/tlacuache-tui
tlacuache-tui --print-default-config > ~/.config/tlacuache-tui/config.toml
```
(el script de instalación lo hace por ti si el archivo no existe).

## Instalación para usuario único (sin privilegios de root)

El script `scripts/install-local.sh` instala la aplicación en `~/.local`:

```bash
./scripts/install-local.sh             # binario y configuración
./scripts/install-local.sh --desktop   # además, lanzador para el menú de aplicaciones
```

Esto hará:
1. Compilar la versión release (`cargo build --release -p tlacuache-tui`).
2. Copiar el binario a `${PREFIX:-~/.local}/bin/tlacuache-tui`.
3. Si no existe `~/.config/tlacuache-tui/config.toml`, escribir la plantilla comentada
   (obtenida con `tlacuache-tui --print-default-config`). Un config existente **nunca** se sobrescribe.
4. Copiar los temas incluidos (`crates/tlacuache-tui-core/resources/themes/*.toml`, si los hay) a
   `~/.config/tlacuache-tui/themes/`, solo los que no existan ya ahí.
5. Con `--desktop`: instalar `~/.local/share/applications/tlacuache-tui.desktop` (`Terminal=true`,
   para lanzarlo desde el menú del escritorio dentro de una terminal).
6. Avisar si `~/.local/bin` no está en el `PATH`.

Se respetan `XDG_CONFIG_HOME` y `XDG_DATA_HOME`. Para instalar en otro prefijo:
`PREFIX=/opt/tlacuache ./scripts/install-local.sh`.

Para ejecutar después de la instalación:
```bash
tlacuache-tui   # asume que ~/.local/bin está en $PATH
```
Si no está en el PATH, agregar al shell:
```bash
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.bashrc   # o ~/.zshrc, etc.
source ~/.bashrc
```

## Instalación a nivel de sistema (requiere sudo)

Se puede empaquetar de forma manual para pruebas:

```bash
# Compilar en release
cargo build --release --locked

# Copiar binario
sudo cp target/release/tlacuache-tui /usr/local/bin/

```

Luego se ejecuta con `tlacuache-tui` en una terminal. (El repositorio todavía no incluye archivo
desktop ni íconos para una instalación de sistema; `scripts/install-local.sh --desktop` genera el
lanzador para el usuario).

## Prueba rápida después de instalar

1. Abrir una terminal compatible (Alacritty, Kitty, etc.).
2. Ejecutar `tlacuache-tui`.
3. Verificar que aparece la interfaz de dos paneles.
4. Presionar **F1** para ver la ayuda con todos los atajos.
5. Presionar **F9** para mostrar u ocultar la sidebar con unidades, lugares y favoritos.
6. Presionar **F3** para alternar entre 1 y 2 paneles.
7. Navegar con las flechas, `Enter` y `Retroceso`; usar las pestañas con `Ctrl+T` y `Ctrl+W`.
   Escribir letras activa el filtro rápido del panel (no hay atajos de una sola letra como `jk`).
8. Probar la vista previa con **Espacio** sobre un archivo de texto.
9. Abrir la terminal del panel con **F4** y ejecutar algunos comandos (`ls`, `cd`, etc.).
10. Probar operaciones: renombrar (`F2`), copiar (`F5`), mover (`F6`), crear carpeta (`F7`),
    enviar a la papelera (`Supr`), borrar permanentemente (`Shift+Supr`).
11. Ajustar opciones y atajos editando `~/.config/tlacuache-tui/config.toml` (se leen al arrancar).

## Solución de problemas comunes

### La aplicación no muestra colores o se ve distorsionada
- Asegúrate de que tu terminal esté declarada como `xterm-256color` o similar (`echo $TERM`).
- Algunos terminals antiguos o conservadores (como el de Linux en modo consola) pueden no soportar truecolor; la aplicación intentará reducir a 256-colores, pero si sigue viéndose mal, prueba forzando 16-colores ANSI estándar en `config.toml`:
  ```toml
  [theme]
  force_standard_ansi = true   # añadir esta línea
  ```
- Verifica que la fuente monoespaciada esté instalada y sea la que espera el terminal.

### La sidebar no muestra unidades o no permite montar
- Asegúrate de que `udisks2` esté instalado y que el servicio `udisks2.service` esté ejecutándose (`systemctl --user status udisks2` o `systemctl status udisks2`).
- En sistemas sin `udisks2`, la aplicación mostrará únicamente las unidades parseadas de `/proc/self/mounts` (solo lectura, sin opciones de montar).
- Si usas contenedores (Docker, Podman, etc.), puede que no tengas permisos para acceder a `dbus` o a `udisks2`; en ese caso, la sidebar mostrará lugares y favoritos pero no unidades montables.

### La terminal del panel no se synchroniza con el panel (no cambia de carpeta al navegar)
- Verifica que el shell que se está usando (echo $SHELL) sea compatible con la integración OSC 7 (bash, zsh, fish).
- Si usas un shell raro o personalizado, la integración puede no funcionar; desactiva `sync_terminal_to_panel` en `config.toml` y usa manualmente `cd` en la terminal seguido de un `[Sinc]` (Enter) cuando veas el indicador `[↺]`.
- Asegúrate de que la opción `sync_panel_to_terminal` esté activada (por defecto lo está).

### El rendimiento es lento al listar directorios grandes
- En v0.1, la aplicación carga hasta 10 000 entradas antes de comenzar a renderizar (para asegurar que tiene suficiente para mostrar una pantalla completa). Puedes ajustar este límite en `config.toml`:
  ```toml
  [general]
  max_list_entries = 5000   # reducir para directorios muy grandes
  ```
- Considera usar la búsqueda (`Ctrl+F`) para acotar los resultados si solo necesitas un subconjunto.
- En v0.2+, se implementará verdadera virtualización que solo cargará lo necesario para el viewport.

### La aplicación se cierra inesperadamente o muestra un panic
- Ejecuta con `RUST_LOG=debug` para ver más información antes del crash:
  ```bash
  RUST_LOG=debug,tlacuache_tui=debug tlacuache-tui
  ```
- Reporta el error en el issue tracker de GitHub incluyendo:
  - La versión de Rust (`rustc --version`)
  - La versión de tu terminal (`echo $TERM` y nombre del emulator)
  - Los pasos exactos para reproducir el panic.
  - El backtrace completo (si se muestra).

## Actualización

Si clonaste el repositorio y quieres actualizar a la última versión del ramo principal:
```bash
git pull origin main   # o la rama que estés siguiendo
cargo clean            # opcional, pero recomendado si hubo cambios en dependencias
cargo build --release  # recompilar
```
Luego reinstala con `scripts/install-local.sh` (conserva tu configuración) o copia el nuevo binario sobre el viejo.

## Desinstalación

### Instalación local (scripts/install-local.sh)
```bash
./scripts/install-local.sh --uninstall   # usa el mismo PREFIX que al instalar
```
Borra el binario y el archivo `.desktop`; la configuración no se toca. Para borrarla también:
```bash
rm -rf ~/.config/tlacuache-tui
```

### Instalación manual a nivel de sistema
```bash
sudo rm -f /usr/local/bin/tlacuache-tui
```