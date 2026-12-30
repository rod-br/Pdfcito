#!/bin/sh
# Instala Pdfcito para el usuario actual, sin permisos de administrador.
set -e
cd "$(dirname "$0")"
bin="$HOME/.local/bin"; apps="$HOME/.local/share/applications"; ico="$HOME/.local/share/icons/hicolor/256x256/apps"
mkdir -p "$bin" "$apps" "$ico"
install -m755 pdfcito "$bin/pdfcito"
install -m644 icon.png "$ico/pdfcito.png"
sed "s|^Exec=.*|Exec=\"$bin/pdfcito\" %F|" pdfcito.desktop > "$apps/pdfcito.desktop"
echo "Listo. Buscá Pdfcito en el menú de aplicaciones."
