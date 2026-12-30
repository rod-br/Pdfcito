"""Prueba lo que se descarga como lo haría una persona: instala, abre un texto, lo exporta a PDF, guarda el proyecto,
lo abre de nuevo con doble clic, mira que la pantalla tenga lo que tiene que tener y desinstala.
La corre el CI en Windows y en Linux:  python probar.py carpeta-de-descargas carpeta-para-capturas
Hacen falta Pillow y, en Linux, una pantalla con openbox, xdotool, wmctrl y gio, y permiso de sudo."""
import os, pathlib, shutil, subprocess, sys, tempfile, time, traceback
from PIL import ImageGrab

WINDOWS = os.name == "nt"
descargas, capturas = (pathlib.Path(p).resolve() for p in sys.argv[1:3])
capturas.mkdir(parents=True, exist_ok=True)
obra = pathlib.Path(tempfile.mkdtemp(prefix="pdfcito-"))
salida = obra / "Año nuevo"; salida.mkdir()
os.environ |= {"PDFCITO_DATA": str(obra / "datos"), "PDFCITO_GUARDAR_EN": str(salida)}
dicho = capturas / "dicho.txt"
sys.stdout.reconfigure(encoding="utf-8")


def cuento(t): print(f"::notice::{t}", flush=True)
def foto(nombre):
    try: f = ImageGrab.grab().convert("RGB")
    except OSError as e: print("sin captura:", e); return None
    f.save(capturas / f"{nombre}.png"); return f
def fallar(t):
    foto("falla")
    texto = dicho.read_text(encoding="utf-8", errors="replace") if dicho.exists() else ""
    t = f"{t}. Ventanas a la vista: {[(v[1], v[2]) for v in ventanas()]}. El programa dijo: {texto or 'nada'}. {caidas()}"
    # Un aviso ocupa un solo renglón, y así se escriben los saltos.
    print("::error::" + t.strip()[-6000:].replace("%", "%25").replace("\r", "").replace("\n", "%0A"), flush=True)
    sys.exit(1)
def roto(tipo, e, donde):
    traceback.print_exception(tipo, e, donde)
    fallar(f"{tipo.__name__} en la línea {traceback.extract_tb(donde)[0].lineno}: {e}")
sys.excepthook = roto
def esperar(que, f, segundos=90):
    fin = time.time() + segundos
    while time.time() < fin:
        if r := f(): return r
        time.sleep(.3)
    fallar(f"No pasó: {que}")


if WINDOWS:
    import ctypes, winreg
    from ctypes import wintypes as tipos
    u = ctypes.windll.user32
    u.SetProcessDPIAware()
    PROGRAMA = pathlib.Path(os.environ["LOCALAPPDATA"]) / "Programs/Pdfcito/pdfcito.exe"
    CODIGO = {"ctrl": 0x11, "enter": 0x0D, "e": 0x45, "s": 0x53}

    def texto(leer, h):
        t = ctypes.create_unicode_buffer(500); leer(tipos.HWND(h), t, 500); return t.value
    def ventanas():
        todas = []
        @ctypes.WINFUNCTYPE(tipos.BOOL, tipos.HWND, tipos.LPARAM)
        def cada(h, _):
            if u.IsWindowVisible(tipos.HWND(h)): todas.append((h, texto(u.GetWindowTextW, h), texto(u.GetClassNameW, h)))
            return True
        u.EnumWindows(cada, 0)
        return todas
    def teclas(*k):
        for x in k: u.keybd_event(CODIGO[x], u.MapVirtualKeyW(CODIGO[x], 0), 0, 0); time.sleep(.05)
        for x in reversed(k): u.keybd_event(CODIGO[x], u.MapVirtualKeyW(CODIGO[x], 0), 2, 0); time.sleep(.05)
    def al_frente(h):
        # Windows solo deja pasar al frente a quien recibió la última tecla.
        u.keybd_event(0x12, 0, 0, 0); u.SetForegroundWindow(tipos.HWND(h)); u.keybd_event(0x12, 0, 2, 0)
    def cerrar(h): u.PostMessageW(tipos.HWND(h), 0x10, 0, 0)
    def caidas():
        de = " or ".join(f"@Name='{n}'" for n in ("Application Error", "Application Hang", "SideBySide"))
        return subprocess.run(["wevtutil", "qe", "Application", "/c:2", "/rd:true", "/f:text", f"/q:*[System[Provider[{de}]]]"], capture_output=True, text=True, errors="replace").stdout
    def instalar(): subprocess.run([descargas / "Pdfcito-Windows-instalador.exe", "/S"], check=True)
    def desinstalar():
        subprocess.run([PROGRAMA.with_name("desinstalar.exe"), "/S"], check=True)
        esperar("que se borre el programa", lambda: not PROGRAMA.parent.exists(), 30)
        try: winreg.OpenKey(winreg.HKEY_CLASSES_ROOT, ".pdfcito"); fallar("Quedó anotado el tipo .pdfcito")
        except FileNotFoundError: pass
    def doble_clic(p): os.startfile(p)
else:
    PROGRAMA = pathlib.Path("/usr/bin/pdfcito")
    orden = lambda *a: subprocess.run(a, capture_output=True, text=True).stdout.strip()

    def ventanas(): return [(i, orden("xdotool", "getwindowname", i), "") for i in orden("xdotool", "search", "--onlyvisible", "--name", ".").split()]
    def teclas(*k): orden("xdotool", "key", "+".join(k).replace("enter", "Return"))
    def al_frente(h): orden("xdotool", "windowactivate", "--sync", h)
    def cerrar(h): orden("wmctrl", "-i", "-c", h)
    def caidas(): return ""
    def instalar(): subprocess.run(["sudo", "apt-get", "install", "-y", descargas / "Pdfcito-Linux.deb"], check=True)
    def desinstalar():
        subprocess.run(["sudo", "apt-get", "remove", "-y", "pdfcito"], check=True)
        if PROGRAMA.exists(): fallar("Quedó el programa")
    def doble_clic(p):
        # Como un administrador de archivos: por el tipo anotado al instalar.
        tipo = orden("gio", "info", "-a", "standard::content-type", str(p))
        if "application/x-pdfcito" not in tipo: fallar(f"El proyecto figura como {tipo}")
        with open(dicho, "wb") as f:
            if subprocess.Popen(["gio", "open", p], stdout=f, stderr=f).wait(60): fallar("Nadie abre los .pdfcito con doble clic")


def abrir(*que):
    with open(dicho, "wb") as f: return subprocess.Popen([PROGRAMA, *que], stdout=f, stderr=f)
def ventana(nombre): return next((h for h, t, _ in ventanas() if t.startswith(nombre) and "Pdfcito" in t), None)
def abierto(nombre, proceso=None):
    def lista():
        if proceso and proceso.poll() is not None: fallar(f"Se cerró solo al abrir «{nombre}», con código {proceso.returncode & 0xFFFFFFFF:#x}")
        return ventana(nombre)
    h = esperar(f"que se abra «{nombre}»", lista)
    time.sleep(3); al_frente(h); time.sleep(1)
    return h
def mirar(nombre):
    f = esperar("que se pueda mirar la pantalla", lambda: foto(nombre), 10)
    colores = f.getcolors(1 << 24)
    rojo = sum(n for n, (r, g, b) in colores if abs(r - 0xE8) < 9 and abs(g - 0x40) < 9 and abs(b - 0x2F) < 9)
    cuento(f"{nombre}: {f.width}×{f.height}, {len(colores)} colores, {rojo} puntos del rojo de Pdfcito")
    if len(colores) < 400 or rojo < 800: fallar(f"La pantalla de «{nombre}» no tiene lo que tendría que tener")
def irse(h, proceso=None):
    cerrar(h)
    esperar("que se cierre", lambda: h not in [v[0] for v in ventanas()], 30)
    if proceso and proceso.wait(30): fallar(f"Se cerró con error {proceso.returncode}")


instalar()
if not PROGRAMA.exists(): fallar("No quedó instalado")
cuento(f"Instalado: {PROGRAMA.stat().st_size / 1e6:.0f} MB")

if WINDOWS and (mesa := os.environ.get("MESA")):
    # Estas máquinas no tienen placa de video. Primero, que lo explique en vez de no hacer nada…
    p = abrir()
    h = esperar("el aviso de que falta OpenGL", lambda: next((h for h, t, c in ventanas() if c == "#32770" and t == "Pdfcito"), None))
    aviso = ctypes.create_unicode_buffer(900); u.GetDlgItemTextW(tipos.HWND(h), 0xFFFF, aviso, 900)
    foto("sin-opengl"); cuento("Sin OpenGL avisa: " + aviso.value.replace("\n", " "))
    if "OpenGL 2.1" not in aviso.value: fallar("El aviso no explica qué falta")
    cerrar(h)
    if p.wait(30) != 1: fallar("Sin OpenGL tendría que salir con error")
    # …y después, con OpenGL por software, solo para esta prueba. Si Mesa elige sola prueba con Direct3D 12, que ahí se cae.
    for dll in ("opengl32.dll", "libgallium_wgl.dll"): shutil.copy(pathlib.Path(mesa) / dll, PROGRAMA.parent)
    os.environ |= {"PATH": mesa + os.pathsep + os.environ["PATH"], "GALLIUM_DRIVER": "llvmpipe"}

carta = obra / "Carta al ñandú.md"
carta.write_text("# Carta al ñandú\n\n¿Cómo va? Esto se escribió en **negrita** y en *cursiva*.\n\n- Uno\n- Dos\n\n| Fruta | Precio |\n|---|---|\n| Pera | 10 |\n| Limón | 20 |\n", encoding="utf-8")
p = abrir(carta)
h = abierto("Carta", p); mirar("documento")
teclas("ctrl", "s")
proyecto = esperar("que se guarde el proyecto", lambda: next(salida.glob("*.pdfcito"), None))
time.sleep(1.5); teclas("ctrl", "e"); time.sleep(1.5); foto("exportar"); teclas("enter")
pdf = esperar("que se exporte el PDF", lambda: next(salida.glob("*.pdf"), None))
esperar("que el PDF esté completo", lambda: pdf.read_bytes().rstrip().endswith(b"%%EOF"), 20)
cuento(f"Exportado: {pdf.name}, {pdf.stat().st_size // 1024} KB. Proyecto: {proyecto.name}, {proyecto.stat().st_size // 1024} KB")
time.sleep(6); foto("listo"); irse(h, p)

doble_clic(proyecto)
h = abierto("Carta"); mirar("doble-clic"); irse(h)
p = abrir(pdf)
h = abierto("Carta", p); mirar("pdf"); irse(h, p)

if WINDOWS:
    for dll in ("opengl32.dll", "libgallium_wgl.dll"): PROGRAMA.with_name(dll).unlink(missing_ok=True)
desinstalar()
cuento("Instala, abre, exporta, reabre con doble clic y se desinstala sin dejar nada")
