#!/bin/sh
# Instala Pdfcito para el usuario actual, sin permisos de administrador. Con «quitar» lo desinstala.
set -e
cd "$(dirname "$0")"
bin="$HOME/.local/bin"; datos="${XDG_DATA_HOME:-$HOME/.local/share}"
apps="$datos/applications"; icono="$datos/icons/hicolor/256x256/apps"; tipos="$datos/mime"
refrescar() {
    update-desktop-database "$apps" 2>/dev/null || true
    update-mime-database "$tipos" 2>/dev/null || true
}
if [ "${1:-}" = quitar ]; then
    rm -f "$bin/pdfcito" "$apps/pdfcito.desktop" "$icono/pdfcito.png" "$tipos/packages/pdfcito.xml"
    refrescar
    echo "Pdfcito desinstalado. Tus recientes y firmas siguen en $datos/Pdfcito."
    exit
fi
mkdir -p "$bin" "$apps" "$icono" "$tipos/packages"
install -m755 pdfcito "$bin/pdfcito"
install -m644 icon.png "$icono/pdfcito.png"
install -m644 pdfcito.xml "$tipos/packages/pdfcito.xml"
sed "s|^Exec=.*|Exec=\"$bin/pdfcito\" %F|" pdfcito.desktop > "$apps/pdfcito.desktop"
refrescar
echo "Listo. Buscá Pdfcito en el menú de aplicaciones."
