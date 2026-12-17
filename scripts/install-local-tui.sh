#!/usr/bin/env bash
# Instala Tlacuache TUI para el usuario actual (sin root).
#
# Uso:
#   scripts/install-local.sh              compila e instala el binario y la configuración
#   scripts/install-local.sh --desktop    además instala el lanzador .desktop
#   scripts/install-local.sh --uninstall  quita el binario y el .desktop (no la configuración)
#
# Variables: PREFIX (por defecto ~/.local), XDG_CONFIG_HOME, XDG_DATA_HOME.
set -euo pipefail

usage() {
    sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'
}

desktop=0
uninstall=0
for arg in "$@"; do
    case "$arg" in
        --desktop) desktop=1 ;;
        --uninstall) uninstall=1 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "Opción desconocida: $arg" >&2; usage >&2; exit 2 ;;
    esac
done

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
prefix="${PREFIX:-$HOME/.local}"
bin_dir="$prefix/bin"
bin_path="$bin_dir/tlacuache-tui"
# Same locations the app uses (dirs::config_dir / dirs::data_dir honor XDG_*)
config_dir="${XDG_CONFIG_HOME:-$HOME/.config}/tlacuache-tui"
desktop_path="${XDG_DATA_HOME:-$HOME/.local/share}/applications/tlacuache-tui.desktop"

if [[ $uninstall -eq 1 ]]; then
    for f in "$bin_path" "$desktop_path"; do
        if [[ -e "$f" ]]; then
            rm -f "$f"
            echo "Eliminado: $f"
        else
            echo "No existe (se omite): $f"
        fi
    done
    echo "La configuración en $config_dir no se borró; elimínala a mano si ya no la quieres."
    exit 0
fi

echo "==> Compilando la versión release…"
cargo build --release -p tlacuache-tui --manifest-path "$repo_root/Cargo.toml"
built="$repo_root/target/release/tlacuache-tui"

echo "==> Instalando el binario en $bin_path"
mkdir -p "$bin_dir"
install -m 755 "$built" "$bin_path"

mkdir -p "$config_dir"
if [[ -e "$config_dir/config.toml" ]]; then
    echo "==> Se conserva la configuración existente: $config_dir/config.toml"
else
    "$built" --print-default-config > "$config_dir/config.toml"
    echo "==> Configuración de ejemplo creada: $config_dir/config.toml"
fi

shopt -s nullglob
themes=("$repo_root"/crates/tlacuache-tui-core/resources/themes/*.toml)
shopt -u nullglob
if [[ ${#themes[@]} -gt 0 ]]; then
    mkdir -p "$config_dir/themes"
    for theme in "${themes[@]}"; do
        dest="$config_dir/themes/$(basename "$theme")"
        if [[ -e "$dest" ]]; then
            echo "==> Se conserva el tema existente: $dest"
        else
            cp "$theme" "$dest"
            echo "==> Tema instalado: $dest"
        fi
    done
fi

if [[ $desktop -eq 1 ]]; then
    mkdir -p "$(dirname "$desktop_path")"
    cat > "$desktop_path" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Tlacuache TUI
Comment=Gestor de archivos para la terminal
Exec=$bin_path
Terminal=true
Categories=System;FileTools;FileManager;
Keywords=archivos;carpetas;files;
DESKTOP
    echo "==> Lanzador instalado: $desktop_path"
fi

echo "Listo. Ejecuta: tlacuache-tui"
case ":$PATH:" in
    *":$bin_dir:"*) ;;
    *)
        echo "Aviso: $bin_dir no está en tu PATH. Agrega a tu ~/.bashrc o ~/.zshrc:"
        echo "    export PATH=\"$bin_dir:\$PATH\""
        ;;
esac
