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

# Ejecutar directamente desde el directorio de target
./target/debug/tlacuache-tui   # o ./target/release/tlacuache-tui
```

La primera vez que se ejecuta, se creará:
- `~/.config/tlacuache-tui/config.toml` (plantilla comentada)
- `~/.local/state/tlacuache-tui/session.toml` (estado inicial vacío)

## Instalación para usuario único (sin privilegios de root)

El script `scripts/install-local.sh` instala la aplicación en `~/.local`:

```bash
chmod +x scripts/install-local.sh
./scripts/install-local.sh
```

Esto hará:
1. Compilar la versión release.
2. Copiar el binario a `~/.local/bin/tlacuache-tui`.
3. Instalar el archivo desktop `tlacuache-tui.desktop` en `~/.local/share/applications/` (opcional, útil si se ejecuta un entorno de escritorio y se quiere lanzar desde el menú).
4. Instalar el ícono de la aplicación en `~/.local/share/icons/hicolor/scalable/apps/`.
5. Crear un tema de ejemplo en `~/.config/tlacuache-tui/themes/` si no existe ninguno.
6. Mostrar un mensaje de éxito con la ubicación de los archivos instalados.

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

# Copiar archivo desktop (opcional)
sudo cp resources/tlacuache-tui.desktop /usr/local/share/applications/

# Copiar íconos (escalables)
sudo mkdir -p /usr/local/share/icons/hicolor/scalable/apps/
sudo cp resources/icons/scalable/apps/io.github.RicardoMonroy.Tlacuache.svg \
    /usr/local/share/icons/hicolor/scalable/apps/tlacuache-tui.icon
sudo gtk-update-icon-cache /usr/local/share/icons/hicolor  # si se tiene gtk3 instalado

# Actualizar base de datos de aplicaciones desktop
sudo update-desktop-database /usr/local/share/applications/
```

Luego se puede lanzar desde el menú de aplicaciones o ejecutando `tlacuache-tui` en una terminal.

## Prueba rápida después de instalar

1. Abrir una terminal compatible (Alacritty, Kitty, etc.).
2. Ejecutar `tlacuache-tui`.
3. Verificar que aparece la interfaz con el tema nord por defecto.
4. Presionar **F9** para mostrar la sidebar y ver unidades, lugares y favoritos.
5. Presionar **F3** para alternar entre 1 y 2 paneles.
6. Navegar con las flechas o `jk` (si se configura así) o usar las pestañas con `Ctrl+T` y `Ctrl+W`.
7. Probar la vista previa con **Espacio** sobre un archivo de texto o imagen.
8. Abrir la terminal del panel con **F4** y ejecutar algunos comandos (`ls`, `cd`, etc.).
9. Probar operaciones: crear carpeta (`F7`), copiar (`F5`), mover (`F6`), borrar (`Supr`).
10. Abrir preferencias con **Ctrl+,** y cambiar tema, posición de preview, etc.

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
Luego reinstala con `scripts/install-local.sh` o copia el nuevo binario sobre el viejo.

## Desinstalación

### Instalación local (scripts/install-local.sh)
```bash
rm -f ~/.local/bin/tlacuache-tui
rm -f ~/.local/share/applications/tlacuache-tui.desktop
rm -f ~/.local/share/icons/hicolor/scalable/apps/tlacuache-tui.*
# Opcional: dejar los archivos de configuración y estado si planeas reinstallar
# rm -rf ~/.config/tlacuache-tui
# rm -rf ~/.local/state/tlacuache-tui
```

### Instalación manual a nivel de sistema
```bash
sudo rm -f /usr/local/bin/tlacuache-tui
sudo rm -f /usr/local/share/applications/tlacuache-tui.desktop
sudo rm -f /usr/local/share/icons/hicolor/scalable/apps/tlacuache-tui.*
sudo gtk-update-icon-cache /usr/local/share/icons/hicolor   # si corresponde
sudo update-desktop-database /usr/local/share/applications/
```