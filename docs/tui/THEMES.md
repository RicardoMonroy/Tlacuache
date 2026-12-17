# Temas — Tlacuache TUI

Este archivo describe el formato de los temas usados por Tlacuache TUI (idéntico al de la versión GUI para facilitar el intercambio) y lista los temas incluidos por defecto.

## Formato del tema (TOML)

Un tema es un archivo `.toml` ubicado en:
- `/usr/share/tlacuache-tui/themes/` (temas del sistema)
- `~/.config/tlacuache-tui/themes/` (temas de usuario)

Cada tema debe contener, como mínimo, las siguientes secciones:

```toml
# Información identificativa
name = "nord"               # nombre corto, usado en config.theme.name
label = "Nord Theme"        # nombre legible para mostrar en UI

# Paleta de colores (valores en formato hexadecimal #RRGGBB o nombres CSS reconocidos)
background = "#2E3440"      # fondo de ventanas, paneles, áreas inactive
foreground = "#D8DEE9"      # color primario de texto
foreground_inactive = "#4C566A"  # texto menos prominente (líneas de separación, texto deshabilitado)

# Colores de componentes específicos
accent = "#88C0D0"          # color de énfasis (bordes activos, selección, barra de progreso)
accent_inactive = "#5E81AC" # variante menos intensa

# Estados de selección y foco
selection = {
    background = "#3B4252"  # fondo de elementos seleccionados
    foreground = "#ECEFF4"  # texto de elementos seleccionados
}
focus = {
    background = "#434C5E"  # fondo cuando el widget tiene foco (ej. barra de ruta editable)
    foreground = "#FFFFFF"
}

# Barra de título / header
header = {
    background = "#3B4252"
    foreground = "#ECEFF4"
}

# Sidebar
sidebar = {
    background = "#3B4252"
    foreground = "#D8DEE9"
    background_inactive = "#2E3440"  # cuando está colapsada o pierde foco
    foreground_inactive = "#607280"
}

# Barras de estado (panel y global)
status_bar = {
    background = "#2E3440"
    foreground = "#D8DEE9"
}

# Diálogos y modales
dialog = {
    background = "#2E3440"
    foreground = "#D8DEE9"
    border = {
        color = "#4C566A"
    }
    button = {
        background = "#3B4252"
        foreground = "#ECEFF4"
        background_hover = "#434C5E"
        foreground_hover = "#FFFFFF"
        background_active = "#2E3440"
        foreground_active = "#ECEFF4"
    }
}

# Edad relativa (buckets de tiempo)
age = {
    # colores por bucket: ahora, <1min, <1h, <1d, <1w, <1month, <1year, >=1year
    now = "#A3BE8C"         # verde suave
    minute = "#EBCB8B"      # amarillo
    hour = "#D08770"        # naranja
    day = "#BF616A"         # rojo suave
    week = "#B48EAD"        # púrpura
    month = "#88C0D0"       # azul
    year = "#8FBCBB"        # cyan
    old = "#5E81AC"         # azul más oscuro (para muy antiguo)
}

# Resaltado de sintaxis (para syntect)
# Estos colores se usan para generar un tema de syntect automáticamente.
# Se pueden override con una tabla [syntect] si se quiere afinar.
syntax = {
    # Estilos comunes
    comment = "#616E88"     # comentarios
    string = "#A3BE8C"      # literales de cadena
    variable = "#EBCB8B"    # variables
    keyword = "#BF616A"     # palabras clave
    number = "#D08770"      # números
    constant = "#8FBCBB"    # constantes
    class = "#88C0D0"       # clases
    function = "#8FBCBB"    # funciones
    # Fondo del área de resaltado (debe coincidir con el fondo del widget de preview)
    background = "#2E3440"
    foreground = "#D8DEE9"  # color por defecto del texto
}

# Estilos de borde (opcional, se derivan de accent si no se especifican)
border = {
    normal = "#4C566A"      # borde normal de widgets
    focus = "#88C0D0"       # borde cuando el widget tiene foco
}
```

### Variables de color derivadas (opcional)
Se pueden definir variables para reutilizarlas en otras secciones:

```toml
[colors]
primary = "#88C0D0"
secondary = "#BF616A"
success = "#A3BE8C"
warning = "#EBCB8B"
error = "#BF616A"
```

Luego referenciarlas como `${colors.primary}` en otras partes (el parser de tema hace la sustitución simple).

## Temas incluidos por defecto

Se instalan en `/usr/share/tlacuache-tui/themes/` (o en el directorio de recursos del crate).

### nord (default)
- Basado en el famoso [Nord theme](https://www.nordtheme.com/) de Arctic Ice Studio y Sven Greb.
- Colores fríos, azulados, diseñados para reducir la fatiga ocular.

### consola
- Inspirado en los terminales clásicos de computadoras domésticas de los 80s.
- Fondo muy oscuro, verde ámbar para texto principal, cian para acentos.

### claro
- Tema claro para entornos bien iluminados o preferencia por fondos claros.
- Base gris muy clara, texto oscuro, acentos en azul medio.

### cyberpunk
- Estilo neón oscuro: fondo negro, acentos en rosa magenta, cian y verde lima.
- Diseñado para ambientes con poca luz y estética futurista.

### talavera
- Inspired en la cerámica talavera poblana (México): fondo cálido, acentos en amarillos, naranjas y azules tradicionales.
- Busca ofrecer una alternativa cálida y alegre a los temas fríos.

## Crear tus propios temas

1. Copia un tema existente como base:
   ```bash
   cp ~/.config/tlacuache-tui/themes/nord.toml ~/.config/tlacuache-tui/themes/mitema.toml
   ```
2. Edita el archivo con tu editor favorito, cambiando los valores de color y el campo `name` (debe ser único).
3. Asegúrate de que el contraste entre texto y fondo cumple con las normas de accesibilidad (ver `docs/THEMES.md` §3 o usa el script `scripts/check-theme-contrast.py`).
4. El tema estará disponible inmediatamente en el menú de temas (F10 → Tema) tras reiniciar la aplicación o recargar la configuración (Ctrl+, → Recargar tema).

## Compatibilidad con la versión GUI

Los temas diseñados para **Tlacuache Browser** (versión GTK) funcionan sin cambios en **Tlacuache TUI** siempre que:
- El terminal donde se ejecuta la TUI soporte **truecolor** (la mayoría lo hacen: se envían secuencias OSC 4 para establecer colores RGB directamente).
- En caso de que el terminal no soporte truecolor (consultable mediante `tput colors` o respuesta a `ESC[?6c`), el tema se reducirá automáticamente a la paleta más cercana de 256 o 16 colores, intentando preservar el contraste y la intención del diseño.

## Validación de contraste

Se proporciona un script en `scripts/check-theme-contrast.py` que, dado un directorio de temas, verifica que cada par de colores críticos (texto/fondo, selección, acents) cumple con el contraste mínimo de **WCAG AA** (4.5:1 para texto normal, 3:1 para texto grande y componentes de UI).

Ejemplo de uso:
```bash
python scripts/check-theme-contrast.py ~/.config/tlacuache-tui/themes/
```

El script imprimirá los pares que fallen y sugerirá ajustes si es posible.