#!/usr/bin/env bash
# Instala Tlacuache para el usuario actual en ~/.local (sin root): los
# binarios de release de la interfaz gráfica y de la de terminal (11.2), sus
# lanzadores .desktop, los íconos y los metadatos. Uso:
#   scripts/install-local.sh            compila e instala
#   scripts/install-local.sh --uninstall  quita lo instalado
set -euo pipefail

cd "$(dirname "$0")/.."

APP_ID="io.github.RicardoMonroy.Tlacuache"
PREFIX="${XDG_DATA_HOME:-$HOME/.local/share}"
BIN_DIR="$HOME/.local/bin"
BIN="$BIN_DIR/tlacuache"
BIN_TUI="$BIN_DIR/tlacuache-tui"
DESKTOP="$PREFIX/applications/$APP_ID.desktop"
DESKTOP_TUI="$PREFIX/applications/$APP_ID.Tui.desktop"
ICON="$PREFIX/icons/hicolor/scalable/apps/$APP_ID.svg"
ICON_SYMBOLIC="$PREFIX/icons/hicolor/symbolic/apps/$APP_ID-symbolic.svg"
METAINFO="$PREFIX/metainfo/$APP_ID.metainfo.xml"

refresh_caches() {
    if command -v gtk-update-icon-cache >/dev/null && [ -f "$PREFIX/icons/hicolor/index.theme" ]; then
        gtk-update-icon-cache -q -t "$PREFIX/icons/hicolor" || true
    fi
    if command -v update-desktop-database >/dev/null; then
        update-desktop-database -q "$PREFIX/applications" || true
    fi
}

if [[ "${1:-}" == "--uninstall" ]]; then
    rm -f "$BIN" "$BIN_TUI" "$DESKTOP" "$DESKTOP_TUI" "$ICON" "$ICON_SYMBOLIC" "$METAINFO"
    refresh_caches
    echo "Tlacuache desinstalado de ~/.local"
    exit 0
fi

cargo build --release -p tlacuache -p tlacuache-tui

install -Dm755 target/release/tlacuache "$BIN"
install -Dm755 target/release/tlacuache-tui "$BIN_TUI"
install -Dm644 "data/icons/hicolor/scalable/apps/$APP_ID.svg" "$ICON"
install -Dm644 "data/icons/hicolor/symbolic/apps/$APP_ID-symbolic.svg" "$ICON_SYMBOLIC"
install -Dm644 "data/$APP_ID.metainfo.xml" "$METAINFO"
# Ruta absoluta en Exec: el lanzador puede no tener ~/.local/bin en su PATH.
sed "s|^Exec=tlacuache |Exec=$BIN |" "data/$APP_ID.desktop" | install -Dm644 /dev/stdin "$DESKTOP"
sed "s|^Exec=tlacuache-tui |Exec=$BIN_TUI |" "data/$APP_ID.Tui.desktop" | install -Dm644 /dev/stdin "$DESKTOP_TUI"
refresh_caches

echo "Instalado: $BIN y $BIN_TUI"
echo "Lanzador:  $DESKTOP"
