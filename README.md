<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="branding/lockup-horizontal-dark.svg">
    <img src="branding/lockup-horizontal-light.svg" alt="Tlacuache Browser" width="420">
  </picture>
</p>

<p align="center">
  Gestor de archivos para Linux con columnas Miller, doble panel, vista previa
  y <b>una terminal real integrada en cada panel</b>, sincronizada con la carpeta actual.
  <br>Dos interfaces en un solo proyecto: <b>gráfica</b> (Rust, GTK4, libadwaita y VTE)
  y <b>para la terminal</b> (Rust, ratatui).
</p>

<p align="center">
  <a href="https://github.com/RicardoMonroy/Tlacuache/actions/workflows/ci.yml"><img src="https://github.com/RicardoMonroy/Tlacuache/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
</p>

![Tlacuache con el tema Nord](docs/screenshots/nord.png)

## Qué hace

- **Columnas Miller**, **lista detallada** (nombre, extensión, tamaño, fecha y edad con color) y **cuadrícula de íconos**, por pestaña.
- **Uno o dos paneles** (F3) con pestañas, historial, barra de ruta editable y filtro rápido escribiendo directamente.
- **Terminal por panel** (F4): el panel sigue los `cd` de la terminal y la terminal sigue al panel; si hay un programa corriendo, avisa en vez de interrumpirlo.
- **Vista previa** (Espacio): imágenes con zoom, texto y código con resaltado, Markdown renderizado, PDF, video y audio, tamaño de carpetas en segundo plano, notas por carpeta y detalles del archivo; abajo o a la derecha.
- **Operaciones de archivos** en segundo plano con progreso, conflictos, deshacer (Ctrl+Z) y papelera por defecto; renombrado masivo con expresiones regulares.
- **Comprimir y extraer** desde el menú contextual: `.zip`, `.7z`, `.tar.gz`, `.tar.xz`, `.tar.zst` y `.tar` (con `bsdtar`), sin pisar nunca archivos existentes.
- **Búsqueda** (Ctrl+F) en todas las subcarpetas: por nombre con comodines, por contenido y con filtros de tipo, tamaño y fecha.
- **Carpetas siempre al día**: las descargas en curso aparecen solas y su tamaño crece; las carpetas de red o en la nube (OneDrive, sshfs…) se revisan mientras las ves. Ctrl+R recarga sin perder la selección.
- **Abrir con** cualquier aplicación, también carpetas (por ejemplo, en VS Code).
- **Copiar o mover al otro panel** con F5/F6 o desde el menú contextual, y arrastrando entre paneles o hacia otras aplicaciones.

## Tlacuache en la terminal

`tlacuache-tui` lleva la misma idea a la terminal, para trabajar por SSH o sin escritorio: doble panel con pestañas, columnas Miller, detalles e íconos, vista previa con resaltado de sintaxis, **terminal por panel** sincronizada con la carpeta (bash, zsh y fish), operaciones con cola, conflictos y deshacer, renombrado masivo, búsqueda recursiva, ratón y una barra lateral con **Lugares, Unidades, Nubes y Favoritos**. Los íconos usan una [Nerd Font](https://www.nerdfonts.com).

![Tlacuache en la terminal](docs/screenshots/tui.png)

F1 muestra todos los atajos dentro de la app. Su documentación está en [`docs/tui/`](docs/tui/).
- **Favoritos agrupados**, unidades con su uso de disco y arrastrar y soltar entre paneles.
- **Cinco temas** que cambian en vivo, y temas propios en TOML.

## Temas

Se eligen en Preferencias (Ctrl+,) o en el menú principal (F10), y se aplican al instante a la interfaz, la terminal y el resaltado de código.

| Nord | Consola | Claro |
|---|---|---|
| ![Nord](docs/screenshots/nord.png) | ![Consola](docs/screenshots/consola.png) | ![Claro](docs/screenshots/claro.png) |
| **Cyberpunk** | **Talavera** | |
| ![Cyberpunk](docs/screenshots/cyberpunk.png) | ![Talavera](docs/screenshots/talavera.png) | |

Para crear el tuyo, copia `crates/tlacuache-core/themes/nord.toml` a `~/.config/tlacuache/themes/mitema.toml`, cambia `id` y `name`, y ajusta los colores. Si el tema no alcanza el contraste mínimo, Tlacuache lo aplica igual y te dice qué pares fallan. Guía completa en [`docs/THEMES.md`](docs/THEMES.md).

## Compilar e instalar

Requiere GTK ≥ 4.18, libadwaita ≥ 1.7, VTE ≥ 0.80, GtkSourceView ≥ 5.16 y Rust ≥ 1.92: Arch, Debian 13, Ubuntu 26.04 LTS y Fedora 43 o posteriores. Dependencias por distribución en [`docs/SETUP_ARCH.md`](docs/SETUP_ARCH.md). En Arch:

```bash
sudo pacman -S --needed rustup base-devel pkgconf gtk4 libadwaita vte4 gtksourceview5 ttf-jetbrains-mono
rustup default stable
cargo run -p tlacuache          # interfaz gráfica
cargo run -p tlacuache-tui      # interfaz de terminal
```

**Debian 13, Ubuntu 26.04 y Fedora 43/44:** descarga el `.deb` o el `.rpm` de la [última versión](https://github.com/RicardoMonroy/Tlacuache/releases/latest) e instálalo con tu gestor de paquetes, que resuelve las dependencias:

```bash
sudo apt install ./tlacuache-browser_*.deb     # Debian / Ubuntu
sudo dnf install ./tlacuache-browser-*.rpm     # Fedora
```

**Arch Linux:** con el PKGBUILD del repositorio (la publicación en AUR está pendiente):

```bash
cd packaging/aur/tlacuache-browser-git && makepkg -si
```

Ver [`packaging/aur/README.md`](packaging/aur/README.md).

Para instalar solo para tu usuario, sin paquete, en `~/.local`:

```bash
scripts/install-local.sh        # interfaz gráfica
scripts/install-local-tui.sh    # interfaz de terminal (--desktop añade su lanzador)
```

Por ahora los paquetes instalan solo la interfaz gráfica; incluir también la de terminal es la tarea 11.2 del [roadmap](docs/ROADMAP.md).

## Atajos de teclado

Los atajos se cambian en la sección `[keys]` de la configuración. Escribir letras directamente filtra la carpeta (Esc limpia el filtro); mientras el filtro tiene texto, Backspace y Espacio lo editan.

### Interfaz gráfica

| Acción | Atajo |
|---|---|
| Abrir o entrar | Enter, doble clic |
| Subir de nivel | Backspace, Alt+↑ |
| Atrás / adelante | Alt+← / Alt+→ |
| Ir a una ruta | Ctrl+L |
| Recargar la carpeta (conserva la selección) | Ctrl+R |
| Buscar desde la carpeta actual (nombre, contenido y filtros) | Ctrl+F; Esc detiene |
| Vista columnas / detalles / íconos | Ctrl+1 / Ctrl+2 / Ctrl+3 |
| Mostrar ocultos | Ctrl+H |
| Nueva pestaña / cerrar | Ctrl+T / Ctrl+W |
| Pestaña siguiente / anterior | Ctrl+Tab, Ctrl+AvPág / Ctrl+RePág |
| Uno o dos paneles | F3 |
| Cambiar de panel | Tab |
| Terminal del panel | F4 |
| Salir de la terminal sin cerrarla | Ctrl+Shift+Tab |
| Vista previa | Espacio |
| Barra lateral | F9 |
| Menú principal | F10 |
| Preferencias | Ctrl+, |
| Copiar / mover al otro panel | F5 / F6 |
| Copiar / cortar / pegar archivos | Ctrl+C / Ctrl+X / Ctrl+V |
| Renombrar (con varios: renombrado masivo) | F2 |
| Nueva carpeta | F7, Ctrl+Shift+N |
| Nuevo archivo vacío | Ctrl+Alt+N |
| Mandar a la papelera | Supr |
| Borrar permanentemente (con confirmación) | Shift+Supr |
| Deshacer la última operación | Ctrl+Z |
| Añadir a favoritos | Ctrl+D |
| Abrir una terminal externa aquí | Ctrl+Alt+T |

Comprimir, extraer, «Abrir con», copiar la ruta y propiedades están en el menú contextual (clic derecho).

### Interfaz de terminal

| Acción | Atajo |
|---|---|
| Ayuda con todos los atajos | F1 |
| Abrir o entrar | Enter, doble clic |
| Subir de nivel | Backspace, Alt+↑ |
| Atrás / adelante | Alt+← / Alt+→ |
| Ir a una ruta | Ctrl+L, Alt+P |
| Recargar la carpeta | Ctrl+R |
| Buscar desde la carpeta actual | Ctrl+F |
| Vista columnas / detalles / íconos | Ctrl+1 / Ctrl+2 / Ctrl+3 (o Alt+1/2/3) |
| Mostrar ocultos | Ctrl+H, Alt+. |
| Nueva pestaña / cerrar | Ctrl+T / Ctrl+W |
| Pestaña siguiente / anterior | Ctrl+AvPág / Ctrl+RePág |
| Uno o dos paneles | F3 |
| Cambiar de panel | Tab |
| Ir al panel izquierdo / derecho / barra lateral | Alt+L / Alt+R / Alt+D |
| Terminal del panel | F4 |
| Salir de la terminal sin cerrarla | Ctrl+Shift+Tab |
| Vista previa | Espacio |
| Barra lateral / más angosta / más ancha | F9 / Alt+Shift+← / Alt+Shift+→ |
| Marcar y bajar / marcar y subir | Ins, Shift+↓ / Shift+↑ |
| Marcar todo / invertir marcas | Ctrl+A / Ctrl+I, Alt+I |
| Copiar / mover al otro panel | F5 / F6 |
| Copiar / cortar / pegar archivos | Ctrl+C / Ctrl+X / Ctrl+V |
| Renombrar | F2 |
| Nueva carpeta / nuevo archivo vacío | F7 / Ctrl+Alt+N |
| Mandar a la papelera / borrar permanentemente | Supr / Shift+Supr |
| Deshacer la última operación | Ctrl+Z |
| Abrir una terminal externa aquí | Ctrl+Alt+T |
| Salir | Ctrl+Q |

En la barra lateral de la terminal, ↑/↓ recorren los lugares, ←/→ saltan entre secciones y Enter abre.

## Configuración

`~/.config/tlacuache/config.toml` se crea con comentarios la primera vez que abres la app. Por ejemplo:

```toml
[theme]
name = "nord"            # nord | consola | claro | cyberpunk | talavera | tus temas
follow_system = false    # true: usa `light` o `dark` según el modo del sistema

[terminal]
font = ""                # vacío = la fuente monoespaciada del tema
font_size = 11

[preview]
position = "bottom"      # bottom | right
```

## Documentación

- [`docs/PRD.md`](docs/PRD.md): qué es y qué no es Tlacuache.
- [`docs/ROADMAP.md`](docs/ROADMAP.md): hitos y estado.
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) y [`docs/DECISIONS.md`](docs/DECISIONS.md): cómo está hecho y por qué.
- [`docs/BRAND.md`](docs/BRAND.md): logo, paleta e íconos.
- [`docs/tui/`](docs/tui/): especificación, arquitectura y decisiones de la interfaz de terminal.

## Contribuir

Issues, temas y pull requests son bienvenidos. Lee [`CONTRIBUTING.md`](CONTRIBUTING.md): para fusionar un PR hay que firmar una vez el [CLA](CLA.md).

## Licencia

Tlacuache Browser es software libre y gratuito bajo la [GNU General Public License v3.0 o posterior](LICENSE) (`GPL-3.0-or-later`): puedes usarlo, estudiarlo, modificarlo y compartirlo; si distribuyes una versión modificada, también debe ser libre.

## Créditos

- La paleta de marca y el tema **Nord** derivan de [Nord](https://www.nordtheme.com) de Arctic Ice Studio y Sven Greb (licencia MIT).
- Tipografía monoespaciada y wordmark: [JetBrains Mono](https://www.jetbrains.com/lp/mono/) (SIL Open Font License 1.1).
- Íconos genéricos de [Adwaita](https://gitlab.gnome.org/GNOME/adwaita-icon-theme); los íconos `tl-*` y el logo son propios del proyecto.
