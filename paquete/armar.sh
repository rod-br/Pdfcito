#!/bin/sh
# Arma lo que se descarga: instalador y zip para Windows, .deb y .tar.gz para Linux, y las sumas para comprobarlos.
# uso: armar.sh pdfcito pdfcito.exe carpeta-de-salida     (hacen falta nsis, zip y dpkg-deb)
set -eu
elf=$(realpath "$1"); exe=$(realpath "$2"); mkdir -p "$3"; salida=$(realpath "$3")
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
fecha=$(git log -1 --format=%cs 2>/dev/null || date +%F)
obra=$(mktemp -d); trap 'rm -rf "$obra"' EXIT

windows() (
    mkdir -p "$obra/win/Pdfcito"
    install -m755 "$exe" "$obra/win/Pdfcito/pdfcito.exe"
    cp LICENSE LICENCIAS.md "$obra/win/Pdfcito"
    (cd paquete/windows && makensis -V2 -INPUTCHARSET UTF8 -DVERSION="$version" -DORIGEN="$obra/win/Pdfcito" -DSALIDA="$salida/Pdfcito-Windows-instalador.exe" instalador.nsi)
    rm -f "$salida/Pdfcito-Windows-portable.zip"
    (cd "$obra/win" && zip -qr9 "$salida/Pdfcito-Windows-portable.zip" Pdfcito)
)

# Para cualquier distribución
linux() (
    mkdir -p "$obra/tar/pdfcito"
    install -m755 "$elf" "$obra/tar/pdfcito/pdfcito"
    install -m755 paquete/linux/instalar.sh "$obra/tar/pdfcito"
    install -m644 paquete/linux/pdfcito.desktop paquete/linux/pdfcito.xml assets/icon.png LICENSE LICENCIAS.md "$obra/tar/pdfcito"
    tar -C "$obra/tar" --owner=0 --group=0 --sort=name -czf "$salida/Pdfcito-Linux.tar.gz" pdfcito
)

# Debian, Ubuntu, Mint y parientes
debian() (
    deb="$obra/deb"; compartido="$deb/usr/share"
    install -Dm755 "$elf" "$deb/usr/bin/pdfcito"
    install -Dm644 paquete/linux/pdfcito.desktop "$compartido/applications/pdfcito.desktop"
    install -Dm644 paquete/linux/pdfcito.xml "$compartido/mime/packages/pdfcito.xml"
    install -Dm644 assets/icon.png "$compartido/icons/hicolor/256x256/apps/pdfcito.png"
    install -Dm644 LICENSE "$compartido/doc/pdfcito/copyright"
    install -Dm644 LICENCIAS.md "$compartido/doc/pdfcito/LICENCIAS.md"
    ficha=io.github.rod_br.Pdfcito.metainfo.xml
    mkdir -p "$compartido/metainfo" "$deb/DEBIAN"
    sed "s/@VERSION@/$version/g; s/@FECHA@/$fecha/g" "paquete/linux/$ficha" > "$compartido/metainfo/$ficha"
    chmod 644 "$compartido/metainfo/$ficha"
    # Las bibliotecas de ventana y video se abren al arrancar: ninguna herramienta las descubre sola.
    cat > "$deb/DEBIAN/control" <<FIN
Package: pdfcito
Version: $version
Architecture: amd64
Maintainer: rod-br <rod-br@users.noreply.github.com>
Installed-Size: $(du -ks "$deb/usr" | cut -f1)
Depends: libc6 (>= 2.35), libgcc-s1, libegl1, libgl1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-egl1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libdbus-1-3
Recommends: libgl1-mesa-dri, xdg-desktop-portal | zenity, xdg-utils, desktop-file-utils, shared-mime-info
Section: graphics
Priority: optional
Homepage: https://github.com/rod-br/Pdfcito
Description: Editar, convertir y firmar PDFs e imágenes
 Trabaja por capas sobre PDFs ya hechos: cambia textos, colores e imágenes,
 une y reordena hojas, firma a mano o con certificado y convierte entre
 formatos de imagen, documentos de Office y PDF.
 .
 Todo pasa en la computadora: sin internet, sin cuentas y sin telemetría.
FIN
    dpkg-deb --root-owner-group -Zxz --build "$deb" "$salida/Pdfcito-Linux.deb" >/dev/null
)

windows & w=$!; linux & l=$!; debian & d=$!
wait $w; wait $l; wait $d

cd "$salida"
sha256sum Pdfcito-Windows-instalador.exe Pdfcito-Windows-portable.zip Pdfcito-Linux.deb Pdfcito-Linux.tar.gz > SHA256SUMS.txt
ls -l
