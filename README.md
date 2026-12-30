<div align="center">

```text
 ██████╗ ██████╗ ███████╗ ██████╗██╗████████╗ ██████╗        ┌────────╲
 ██╔══██╗██╔══██╗██╔════╝██╔════╝██║╚══██╔══╝██╔═══██╗       │         ╲
 ██████╔╝██║  ██║█████╗  ██║     ██║   ██║   ██║   ██║       │  ◉   ◉  │
 ██╔═══╝ ██║  ██║██╔══╝  ██║     ██║   ██║   ██║   ██║       │         │
 ██║     ██████╔╝██║     ╚██████╗██║   ██║   ╚██████╔╝       │   ╰─╯   │
 ╚═╝     ╚═════╝ ╚═╝      ╚═════╝╚═╝   ╚═╝    ╚═════╝        └──┬───┬──┘
                                                               ─╯   ╰─
```

**Editá, juntá, convertí y firmá PDFs e imágenes. Todo en tu compu.**

Rust puro · interfaz propia con egui · Linux y Windows · sin internet, sin cuentas

</div>

![Soltás archivos y se los come](docs/soltar.gif)

## Qué hace

### Cambiar un PDF que ya está hecho

Doble clic sobre un texto y escribís. También podés mover, agrandar, recolorear o borrar cualquier texto, imagen o trazo que ya venía en el archivo.

![Editar el texto original de un PDF](docs/editar.gif)

- Texto nuevo, lápiz, resaltador que se acomoda a los renglones, formas, flechas, tildes para formularios e imágenes
- Censura real: lo tapado no se puede recuperar del archivo exportado
- Recortar, cambiar el tamaño de hoja, color de fondo
- Numerar páginas, marca de agua, título y autor

### Organizar las hojas

Las hojas vuelan de la lectura a la mesa. Las arrastrás, girás, duplicás, borrás o extraés, de a una o varias juntas.

![Organizar páginas arrastrando](docs/organizar.gif)

- Unir PDFs, fotos y documentos en uno solo
- 2, 4, 6 o 9 hojas por carilla para imprimir

### Firmar

Dibujada con el mouse, escrita con letra manuscrita o sacada de la foto de un papel. Queda guardada para la próxima.

![Dibujar una firma y ponerla en la hoja](docs/firmar.gif)

- Firma digital con certificado: Pdfcito te crea uno o usa tu `.p12`
- Contraseña con cifrado AES de 256 bits

### Convertir imágenes

En tanda, con vista previa de antes y después y el peso final medido de verdad.

![Convertir imágenes con vista previa](docs/imagenes.gif)

- Tamaño, giro, recorte, brillo, contraste, saturación, nitidez, fondo blanco transparente
- De imágenes a PDF y de PDF a imágenes

## Formatos

```text
  ENTRA                                                    SALE
 ┌─────────────────────────────────────┐          ┌──────────────────────┐
 │ PDF                                 │          │ PDF · SVG · TXT      │
 │ JPG PNG HEIC WebP AVIF JXL SVG      │   ◉ ◉    │ JPG PNG WebP HEIC    │
 │ GIF BMP TIFF ICO TGA QOI PPM        │ ─▶ ◡ ─▶  │ AVIF GIF TIFF BMP    │
 │ DOCX ODT RTF HTML MD TXT y código   │          │ ICO TGA QOI PPM      │
 │ XLSX XLS ODS CSV TSV                │          │ .pdfcito             │
 └─────────────────────────────────────┘          └──────────────────────┘
```

## Proyectos y recientes

Todo lo que abrís aparece en **Seguir con…** y se guarda solo mientras trabajás. Volvés, hacés clic y seguís con tus cambios todavía editables.

No hace falta crear nada: abrís, tocás y exportás. Si querés llevarte el trabajo a otra máquina, <kbd>Ctrl</kbd> <kbd>S</kbd> lo guarda en un `.pdfcito` con los originales adentro. Tus archivos nunca se pisan.

| Claro | Oscuro |
|---|---|
| ![Inicio](docs/inicio.png) | ![Editor en tema oscuro](docs/oscuro.png) |

## Instalar

Cada compilación deja los ejecutables de Linux y Windows en la pestaña **Actions**. Es un solo archivo, con las fuentes adentro.

Para compilarlo vos hacen falta [Rust](https://rustup.rs) y [NASM](https://nasm.us) (`sudo apt install nasm` o `winget install nasm`, con su carpeta en el PATH):

```sh
git clone https://github.com/rod-br/Pdfcito
cd Pdfcito
cargo run --release
```

En Linux, `paquete/instalar.sh` lo suma al menú de aplicaciones cuando está junto al ejecutable y al ícono, como en la descarga.

## Atajos

| Tecla | Qué hace |
|---|---|
| <kbd>Ctrl</kbd> <kbd>O</kbd> · <kbd>S</kbd> · <kbd>E</kbd> | Abrir, guardar proyecto, exportar |
| <kbd>Ctrl</kbd> <kbd>Z</kbd> · <kbd>Y</kbd> | Deshacer, rehacer |
| <kbd>Ctrl</kbd> <kbd>D</kbd> · <kbd>Supr</kbd> | Duplicar, borrar |
| <kbd>Ctrl</kbd> rueda · <kbd>Ctrl</kbd> <kbd>0</kbd> | Zoom, ajustar a la ventana |
| <kbd>V</kbd> <kbd>T</kbd> <kbd>P</kbd> <kbd>M</kbd> | Elegir, texto, lápiz, resaltador |
| <kbd>R</kbd> <kbd>O</kbd> <kbd>A</kbd> <kbd>L</kbd> | Rectángulo, elipse, flecha, línea |
| <kbd>X</kbd> <kbd>K</kbd> | Censurar, recortar |
| <kbd>Espacio</kbd> arrastrando | Mover la vista |

En **Ajustes** hay tema oscuro y «Menos movimiento», que apaga las animaciones.

## Lo que todavía no hace

- **Texto escaneado**: no reconoce letras dentro de una foto (OCR).
- **Fuentes incompletas**: si el PDF no trae una letra que escribís, usa la fuente más parecida.
- **Documentos de Office**: conserva texto, tablas e imágenes, no el diseño exacto.
- **Índice y enlaces internos** del PDF original no pasan al exportado. Los enlaces web sí.
- **Volver a exportar un PDF con firma digital** invalida esa firma, como en cualquier editor.
- **WebP** se guarda sin pérdida. **SVG** entra como imagen.
- **Certificado propio**: prueba que el archivo no cambió, no quién sos. Para valor legal usá el `.p12` de una entidad certificante. Sólo RSA.

## Por dentro

```text
 src/
 ├── core/            sin interfaz, con pruebas
 │   ├── model        documento, páginas, elementos y ediciones
 │   ├── content      intérprete del contenido de cada PDF
 │   ├── export       arma el PDF final
 │   ├── render       dibuja páginas con hayro
 │   ├── images       formatos y retoques
 │   ├── flow         Office, Markdown, HTML y texto a PDF
 │   ├── sign         certificados y firma digital
 │   └── store        proyectos, recientes y ajustes
 └── ui/              egui: lienzo, resortes, mascota y ventanas
```

```sh
cargo test
```

Código bajo [MIT](LICENSE). Las fuentes incluidas tienen [sus licencias](LICENCIAS.md).
