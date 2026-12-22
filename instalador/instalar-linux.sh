#!/bin/sh
# Instala MiFutbolGPUI para el usuario actual, en ~/.local.
# Antes: cargo build --release -p mifutbol-gpui
set -eu
raiz=$(cd "$(dirname "$0")/.." && pwd)
destino="${PREFIX:-$HOME/.local}"
install -Dm755 "$raiz/target/release/mifutbol-gpui" "$destino/bin/mifutbol-gpui"
install -Dm644 "$raiz/instalador/mifutbol-gpui.desktop" "$destino/share/applications/mifutbol-gpui.desktop"
install -Dm644 "$raiz/instalador/mifutbol-gpui.png" "$destino/share/icons/hicolor/256x256/apps/mifutbol-gpui.png"
# La ruta completa evita depender de que ~/.local/bin esté en el PATH.
sed -i "s|^Exec=.*|Exec=\"$destino/bin/mifutbol-gpui\"|" "$destino/share/applications/mifutbol-gpui.desktop"
echo "MiFutbolGPUI instalado en $destino"
