; Instalador de Windows. Es por usuario: no pide permiso de administrador.
; makensis -DVERSION=1.0.0 -DORIGEN=carpeta-con-pdfcito.exe -DSALIDA=instalador.exe instalador.nsi
Unicode true
Target amd64-unicode
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh

!define EXE "$INSTDIR\pdfcito.exe"
!define BAJA "Software\Microsoft\Windows\CurrentVersion\Uninstall\Pdfcito"
!define CLASES "Software\Classes"

Name "Pdfcito"
OutFile "${SALIDA}"
InstallDir "$LOCALAPPDATA\Programs\Pdfcito"
InstallDirRegKey HKCU "${BAJA}" "InstallLocation"
BrandingText "Pdfcito ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=0 "ProductName" "Pdfcito"
VIAddVersionKey /LANG=0 "FileDescription" "Instalador de Pdfcito"
VIAddVersionKey /LANG=0 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "LegalCopyright" "Licencia MIT"

!define MUI_ICON "..\..\assets\icon.ico"
!define MUI_UNICON "..\..\assets\icon.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "costado.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "costado.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "encabezado.bmp"
!define MUI_HEADERIMAGE_UNBITMAP "encabezado.bmp"

!define MUI_WELCOMEPAGE_TITLE "¡Hola! Soy Cito"
!define MUI_WELCOMEPAGE_TEXT "Te dejo Pdfcito listo para abrir, cambiar, firmar y convertir tus PDFs e imágenes.$\r$\n$\r$\nTodo pasa en tu compu: sin internet, sin cuentas y sin permiso de administrador.$\r$\n$\r$\nTocá Instalar y en unos segundos estamos."
!define MUI_WELCOMEPAGE_TITLE_3LINES
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_HEADER_TEXT "Instalando"
!define MUI_PAGE_HEADER_SUBTEXT "Un momento, ya casi estamos."
!define MUI_INSTFILESPAGE_FINISHHEADER_TEXT "Instalado"
!define MUI_INSTFILESPAGE_FINISHHEADER_SUBTEXT "Todo en su lugar."
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "¡Listo!"
!define MUI_FINISHPAGE_TEXT "Pdfcito ya está en el menú Inicio.$\r$\n$\r$\nTambién aparece con clic derecho sobre un PDF o una foto, en Abrir con."
!define MUI_FINISHPAGE_RUN "${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Abrir Pdfcito"
!define MUI_FINISHPAGE_SHOWREADME ""
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Dejar un acceso en el escritorio"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION escritorio
!insertmacro MUI_PAGE_FINISH

!define MUI_PAGE_HEADER_TEXT "Desinstalar Pdfcito"
!define MUI_PAGE_HEADER_SUBTEXT "Cito guarda sus libros y se va."
!define MUI_UNCONFIRMPAGE_TEXT_TOP "Tocá Desinstalar para sacar Pdfcito de esta compu. Tus PDFs y proyectos no se tocan."
!define MUI_UNCONFIRMPAGE_TEXT_LOCATION "Está en:"
!insertmacro MUI_UNPAGE_CONFIRM
!define MUI_PAGE_HEADER_TEXT "Desinstalando"
!define MUI_PAGE_HEADER_SUBTEXT "Un momento."
!define MUI_INSTFILESPAGE_FINISHHEADER_TEXT "Listo"
!define MUI_INSTFILESPAGE_FINISHHEADER_SUBTEXT "Pdfcito ya no está. Gracias por probarlo."
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Spanish"

; Las extensiones que ofrecen Pdfcito en Abrir con.
!macro CADA_TIPO QUE
  !insertmacro ${QUE} pdf
  !insertmacro ${QUE} jpg
  !insertmacro ${QUE} jpeg
  !insertmacro ${QUE} png
  !insertmacro ${QUE} webp
  !insertmacro ${QUE} heic
  !insertmacro ${QUE} heif
  !insertmacro ${QUE} avif
  !insertmacro ${QUE} jxl
  !insertmacro ${QUE} gif
  !insertmacro ${QUE} bmp
  !insertmacro ${QUE} tif
  !insertmacro ${QUE} tiff
  !insertmacro ${QUE} svg
  !insertmacro ${QUE} docx
  !insertmacro ${QUE} odt
  !insertmacro ${QUE} rtf
  !insertmacro ${QUE} md
!macroend
!macro ANOTAR EXT
  WriteRegStr HKCU "${CLASES}\Applications\pdfcito.exe\SupportedTypes" ".${EXT}" ""
  WriteRegStr HKCU "${CLASES}\.${EXT}\OpenWithProgids" "Pdfcito.Documento" ""
  WriteRegStr HKCU "Software\Pdfcito\Capabilities\FileAssociations" ".${EXT}" "Pdfcito.Documento"
!macroend
!macro BORRAR EXT
  DeleteRegValue HKCU "${CLASES}\.${EXT}\OpenWithProgids" "Pdfcito.Documento"
!macroend

; Mientras está abierto, Windows no deja reemplazar ni borrar el programa.
!macro ESPERAR_CIERRE
  ${Do}
    ${IfNot} ${FileExists} "${EXE}"
      ${ExitDo}
    ${EndIf}
    ClearErrors
    FileOpen $0 "${EXE}" a
    ${IfNot} ${Errors}
      FileClose $0
      ${ExitDo}
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Pdfcito está abierto. Cerralo y tocá Reintentar." /SD IDCANCEL IDRETRY +2
    Abort "Pdfcito estaba abierto."
  ${Loop}
!macroend
!macro AVISAR_AL_EXPLORADOR
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

Section
  !insertmacro ESPERAR_CIERRE
  SetOutPath "$INSTDIR"
  File "${ORIGEN}\pdfcito.exe"
  File "..\..\LICENSE"
  File "..\..\LICENCIAS.md"
  WriteUninstaller "$INSTDIR\desinstalar.exe"
  CreateShortCut "$SMPROGRAMS\Pdfcito.lnk" "${EXE}"

  ; Los proyectos .pdfcito se abren con doble clic.
  WriteRegStr HKCU "${CLASES}\.pdfcito" "" "Pdfcito.Proyecto"
  WriteRegStr HKCU "${CLASES}\Pdfcito.Proyecto" "" "Proyecto de Pdfcito"
  WriteRegStr HKCU "${CLASES}\Pdfcito.Proyecto\DefaultIcon" "" "${EXE},0"
  WriteRegStr HKCU "${CLASES}\Pdfcito.Proyecto\shell\open\command" "" '"${EXE}" "%1"'
  ; Para el resto se ofrece, sin sacarle el lugar al programa de siempre.
  WriteRegStr HKCU "${CLASES}\Pdfcito.Documento" "" "Documento"
  WriteRegStr HKCU "${CLASES}\Pdfcito.Documento\shell\open\command" "" '"${EXE}" "%1"'
  WriteRegStr HKCU "${CLASES}\Applications\pdfcito.exe" "FriendlyAppName" "Pdfcito"
  WriteRegStr HKCU "${CLASES}\Applications\pdfcito.exe\shell\open\command" "" '"${EXE}" "%1"'
  WriteRegStr HKCU "Software\Pdfcito\Capabilities" "ApplicationName" "Pdfcito"
  WriteRegStr HKCU "Software\Pdfcito\Capabilities" "ApplicationDescription" "Editar, convertir y firmar PDFs e imágenes"
  WriteRegStr HKCU "Software\Pdfcito\Capabilities\FileAssociations" ".pdfcito" "Pdfcito.Proyecto"
  WriteRegStr HKCU "Software\RegisteredApplications" "Pdfcito" "Software\Pdfcito\Capabilities"
  !insertmacro CADA_TIPO ANOTAR

  WriteRegStr HKCU "${BAJA}" "DisplayName" "Pdfcito"
  WriteRegStr HKCU "${BAJA}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${BAJA}" "DisplayIcon" "${EXE},0"
  WriteRegStr HKCU "${BAJA}" "Publisher" "rod-br"
  WriteRegStr HKCU "${BAJA}" "URLInfoAbout" "https://github.com/rod-br/Pdfcito"
  WriteRegStr HKCU "${BAJA}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${BAJA}" "UninstallString" '"$INSTDIR\desinstalar.exe"'
  WriteRegStr HKCU "${BAJA}" "QuietUninstallString" '"$INSTDIR\desinstalar.exe" /S'
  WriteRegDWORD HKCU "${BAJA}" "NoModify" 1
  WriteRegDWORD HKCU "${BAJA}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${BAJA}" "EstimatedSize" "$0"
  !insertmacro AVISAR_AL_EXPLORADOR
SectionEnd

Function escritorio
  CreateShortCut "$DESKTOP\Pdfcito.lnk" "${EXE}"
FunctionEnd

Section Uninstall
  !insertmacro ESPERAR_CIERRE
  Delete "${EXE}"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\LICENCIAS.md"
  Delete "$INSTDIR\desinstalar.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Pdfcito.lnk"
  Delete "$DESKTOP\Pdfcito.lnk"
  !insertmacro CADA_TIPO BORRAR
  DeleteRegKey HKCU "${CLASES}\.pdfcito"
  DeleteRegKey HKCU "${CLASES}\Pdfcito.Proyecto"
  DeleteRegKey HKCU "${CLASES}\Pdfcito.Documento"
  DeleteRegKey HKCU "${CLASES}\Applications\pdfcito.exe"
  DeleteRegValue HKCU "Software\RegisteredApplications" "Pdfcito"
  DeleteRegKey HKCU "Software\Pdfcito"
  DeleteRegKey HKCU "${BAJA}"
  !insertmacro AVISAR_AL_EXPLORADOR
  ; Lo hecho por la persona se queda, salvo que diga otra cosa.
  ${If} ${FileExists} "$APPDATA\Pdfcito\*.*"
    MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "¿Borro también tus documentos recientes, firmas y ajustes?" /SD IDNO IDNO +2
    RMDir /r "$APPDATA\Pdfcito"
  ${EndIf}
SectionEnd
