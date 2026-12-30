Editá, juntá, convertí y firmá PDFs e imágenes sin salir de tu compu, con un gato al lado.

![Abrís, exportás y Cito se come el PDF](https://raw.githubusercontent.com/rod-br/Pdfcito/v1.0.0/docs/portada.gif)

## Descargar

| | Archivo | Cómo se usa |
|---|---|---|
| **Windows** 10 y 11 | [Pdfcito-Windows-instalador.exe](https://github.com/rod-br/Pdfcito/releases/download/v1.0.0/Pdfcito-Windows-instalador.exe) | Doble clic. No pide permiso de administrador |
| | [Pdfcito-Windows-portable.zip](https://github.com/rod-br/Pdfcito/releases/download/v1.0.0/Pdfcito-Windows-portable.zip) | Sin instalar: descomprimís y abrís |
| **Debian, Ubuntu, Mint** | [Pdfcito-Linux.deb](https://github.com/rod-br/Pdfcito/releases/download/v1.0.0/Pdfcito-Linux.deb) | Doble clic, o `sudo apt install ./Pdfcito-Linux.deb` |
| **Otras distribuciones** | [Pdfcito-Linux.tar.gz](https://github.com/rod-br/Pdfcito/releases/download/v1.0.0/Pdfcito-Linux.tar.gz) | Descomprimís y corrés `./instalar.sh` |

**Windows puede avisar que no conoce el programa**, porque no lleva una firma comercial: tocá *Más información* y *Ejecutar de todas formas*. `SHA256SUMS.txt` sirve para comprobar que la descarga llegó entera.

## Qué trae

- **Capas sobre un PDF ya hecho**: cada texto, imagen y trazo se toca por separado, con 16 modos de fusión, opacidad, sombra, carpetas, ajustes e historial.
- **Buscar y reemplazar** una palabra en todas las hojas, de a una o de una vez.
- **Cambiar textos** respetando su letra y alineación, robar colores, recortar, censurar de verdad, numerar y poner marca de agua.
- **Organizar hojas**: unir, girar, duplicar, reordenar, extraer y poner varias por carilla.
- **Firmar** a mano, con letra, con una foto o con certificado digital. Contraseña AES de 256 bits.
- **Convertir** entre HEIC, JPG, PNG, WebP, AVIF, TIFF, SVG, documentos de Office, texto y PDF, viendo el peso real antes de guardar.
- **Recientes** que se guardan solos y proyectos `.pdfcito` para seguir en otra máquina.
- **Cito**, con 47 animaciones y una escena para cada espera. Se puede callar, guardar o dejar quieto en Ajustes.

## Requisitos

- OpenGL 2.1 o más nuevo, que viene con el controlador de video.
- En Linux, glibc 2.35 o más nueva (Ubuntu 22.04, Debian 12, Fedora 36), con Wayland o X11.
