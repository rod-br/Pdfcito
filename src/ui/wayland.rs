//! Lo que winit y egui todavía no hacen en Wayland: recibir archivos que se sueltan, y copiar y pegar imágenes.
//! Se escucha aparte, por la misma conexión de la ventana y en un hilo propio.
use eframe::egui::{self, Event, Key};
use std::fs::File;
use std::io::{PipeReader, PipeWriter, Read, Write};
use std::os::fd::AsFd;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use wayland_client::protocol::wl_data_device::{self as device, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{self as manager, DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::{self as offer, WlDataOffer};
use wayland_client::protocol::wl_data_source::{self as source, WlDataSource};
use wayland_client::protocol::wl_keyboard::{self as keyboard, WlKeyboard};
use wayland_client::protocol::wl_pointer::{self as pointer, WlPointer};
use wayland_client::protocol::wl_registry::{self as registry, WlRegistry};
use wayland_client::protocol::wl_seat::{self as seat, Capability, WlSeat};
use wayland_client::protocol::wl_touch::{self as touch, WlTouch};
use wayland_client::backend::{Backend, WaylandError};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, event_created_child};
use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};

/// Así mandan los archivos los exploradores.
const FILES: &str = "text/uri-list";
const PICTURES: [&str; 5] = ["image/png", "image/webp", "image/tiff", "image/bmp", "image/jpeg"];

struct Offer {
    it: WlDataOffer,
    kinds: Vec<String>,
    /// El compositor ya confirmó que se copia. Dar por terminado algo sin eso corta la conexión.
    agreed: bool,
}
impl Offer {
    fn has(&self, kind: &str) -> bool { self.kinds.iter().any(|k| k == kind) }
}

/// Lo que se cuentan la ventana y el hilo que escucha.
#[derive(Default)]
struct News {
    over: Vec<PathBuf>,
    fell: Vec<PathBuf>,
    /// Lo que hay para pegar.
    copied: Option<Offer>,
    /// Una imagen que se quiere dejar copiada, y si el compositor ya la dejaría.
    copying: Option<Arc<[u8]>>,
    ready: bool,
    ctx: Option<egui::Context>,
}

pub struct Wayland {
    news: Arc<Mutex<News>>,
    wire: Connection,
    bell: PipeWriter,
    worker: Option<JoinHandle<()>>,
    /// Desde que se apretó la V ya llegó algo: la tecla o lo pegado.
    heard: bool,
    /// Ctrl está apretado, y cuándo se soltó por última vez.
    held: bool,
    ctrl: Option<Instant>,
}

#[derive(Debug)]
struct Fallen(PathBuf);
impl egui::DroppedFile for Fallen {
    fn path(&self) -> &Path { &self.0 }
    fn bytes(&self) -> Result<Vec<u8>, String> { std::fs::read(&self.0).map_err(|e| e.to_string()) }
}

impl Wayland {
    /// Empieza a escuchar. Hay que llamarlo antes de que exista la ventana: ver `Ear::first`.
    pub fn listen(at: &impl HasDisplayHandle) -> Option<Self> {
        let RawDisplayHandle::Wayland(h) = at.display_handle().ok()?.as_raw() else { return None };
        // SAFETY: la conexión es de winit y se cierra después que la app, que al irse frena este hilo.
        let wire = Connection::from_backend(unsafe { Backend::from_foreign_display(h.display.as_ptr().cast()) });
        let news = Arc::new(Mutex::new(News::default()));
        let mut queue = wire.new_event_queue();
        let mut ear = Ear { news: news.clone(), manager: None, seats: vec![], pressed: None, first: vec![], last: vec![], offers: vec![], drag: None };
        wire.display().get_registry(&queue.handle(), ());
        queue.roundtrip(&mut ear).ok()?;
        ear.first = ear.devices(&queue.handle());
        queue.roundtrip(&mut ear).ok()?;
        let (rx, bell) = std::io::pipe().ok()?;
        let worker = std::thread::Builder::new().name("wayland".into()).spawn(move || ear.work(queue, rx)).ok()?;
        Some(Self { news, wire, bell, worker: Some(worker), heard: false, held: false, ctrl: None })
    }

    /// Suma a la entrada de este cuadro lo que está encima de la ventana y lo que cayó.
    /// Dice si alguien quiso pegar y egui no encontró nada: se queda con la tecla, y lo único que llega es que la V se soltó.
    pub fn tell(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) -> bool {
        let mut n = self.news.lock().unwrap();
        // Lo que traigan va a venir de otra ventana, con el foco allá.
        if n.ctx.is_none() || raw.events.contains(&Event::WindowFocused(false)) { let _ = self.bell.write(b"r"); }
        n.ctx.get_or_insert_with(|| ctx.clone());
        raw.hovered_files.extend(n.over.iter().map(|p| egui::HoveredFile { path: Some(p.clone()), ..Default::default() }));
        raw.dropped_files.extend(n.fell.drain(..).map(|p| Arc::new(Fallen(p)) as egui::DroppedFileHandle));

        let mut missed = false;
        for e in &raw.events {
            match e {
                Event::ModifiersChanged(m) => {
                    // Es común soltar Ctrl un instante antes que la V.
                    if self.held && !m.ctrl { self.ctrl = Some(Instant::now()) }
                    self.held = m.ctrl;
                }
                Event::Key { key: Key::V, pressed: false, .. } => missed |= !std::mem::take(&mut self.heard) && (self.held || self.ctrl.is_some_and(|t| t.elapsed() < Duration::from_secs(1))),
                Event::Key { key: Key::V, .. } | Event::Paste(_) | Event::PasteImage(_) => self.heard = true,
                _ => {}
            }
        }
        missed
    }

    /// Deja copiada una imagen PNG. Avisa si no se puede.
    pub fn copy(&mut self, png: Vec<u8>) -> bool {
        let mut n = self.news.lock().unwrap();
        n.copying = Some(png.into());
        n.ready && self.bell.write(b"c").is_ok()
    }

    /// Cómo leer la imagen copiada, si lo copiado es sólo eso. Quien la tiene puede tardar en armarla: va en un trabajo aparte.
    pub fn image(&self) -> Option<impl FnOnce() -> Option<egui::ColorImage> + Send + 'static> {
        let n = self.news.lock().unwrap();
        let o = n.copied.as_ref().filter(|o| !["text/plain", "text/plain;charset=utf-8", "UTF8_STRING", FILES].iter().any(|k| o.has(k)))?;
        let kind = PICTURES.into_iter().find(|k| o.has(k))?;
        let (it, wire) = (o.it.clone(), self.wire.clone());
        Some(move || {
            let i = image::load_from_memory(&fetch(&it, kind, &wire, 15, 1 << 28)?).ok()?.to_rgba8();
            Some(egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i))
        })
    }
}

impl Drop for Wayland {
    fn drop(&mut self) {
        let _ = self.bell.write(b"x");
        if let Some(w) = self.worker.take() { let _ = w.join(); }
    }
}

/// Lee `kind` de lo que ofrecen. Si quien lo tiene se queda callado `secs` segundos, no se espera más.
fn fetch(o: &WlDataOffer, kind: &str, wire: &Connection, secs: i64, most: usize) -> Option<Vec<u8>> {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let (mut rx, tx) = std::io::pipe().ok()?;
    o.receive(kind.into(), tx.as_fd());
    drop(tx);
    let _ = wire.flush();
    let (mut all, mut part) = (vec![], vec![0u8; 1 << 16]);
    loop {
        match poll(&mut [PollFd::new(&rx, PollFlags::IN)], Some(&Timespec { tv_sec: secs, tv_nsec: 0 })) {
            Err(rustix::io::Errno::INTR) => continue,
            Ok(1..) => {}
            _ => return None,
        }
        match rx.read(&mut part) {
            Ok(0) => return (!all.is_empty()).then_some(all),
            Ok(n) if all.len() < most => all.extend_from_slice(&part[..n]),
            _ => return None,
        }
    }
}

struct Drag {
    on: WlDataDevice,
    it: WlDataOffer,
    paths: Vec<PathBuf>,
}

struct Seat {
    it: WlSeat,
    keys: Option<WlKeyboard>,
    mouse: Option<WlPointer>,
    touch: Option<WlTouch>,
}

struct Ear {
    news: Arc<Mutex<News>>,
    manager: Option<WlDataDeviceManager>,
    seats: Vec<Seat>,
    /// La última tecla o clic. Sin ese número el compositor no deja copiar.
    pressed: Option<(WlSeat, u32)>,
    /// El portapapeles de egui también se anota para recibir. KDE le avisa sólo al primero que se anotó, GNOME y
    /// Weston sólo al último, y los demás a todos: hay que ser el primero y volver a ser el último.
    first: Vec<WlDataDevice>,
    last: Vec<WlDataDevice>,
    offers: Vec<Offer>,
    drag: Option<Drag>,
}

impl Ear {
    fn devices(&self, q: &QueueHandle<Self>) -> Vec<WlDataDevice> {
        self.manager.iter().flat_map(|m| self.seats.iter().map(|s| m.get_data_device(&s.it, q, ()))).collect()
    }

    fn work(mut self, mut queue: EventQueue<Self>, mut bell: PipeReader) {
        use rustix::event::{PollFd, PollFlags, poll};
        let q = queue.handle();
        loop {
            if queue.dispatch_pending(&mut self).is_err() { return }
            let _ = queue.flush();
            let Some(guard) = queue.prepare_read() else { continue };
            let (wire, rang) = {
                let fd = guard.connection_fd();
                let mut p = [PollFd::new(&fd, PollFlags::IN), PollFd::new(&bell, PollFlags::IN)];
                match poll(&mut p, None) {
                    Err(rustix::io::Errno::INTR) => continue,
                    Err(_) => return,
                    Ok(_) => (!p[0].revents().is_empty(), !p[1].revents().is_empty()),
                }
            };
            if !wire { drop(guard) }
            // Si otro hilo ya leyó lo que había, no pasa nada. Cualquier otra cosa es que se cortó.
            else if let Err(e) = guard.read() && !matches!(&e, WaylandError::Io(e) if e.kind() == std::io::ErrorKind::WouldBlock) { return }
            if !rang { continue }
            let mut b = [0u8; 16];
            let n = bell.read(&mut b).unwrap_or(0);
            let leave = n == 0 || b[..n].contains(&b'x');
            if b[..n].contains(&b'c') { self.copy(&q) }
            if leave || self.drag.is_none() && b[..n].contains(&b'r') {
                let new = if leave { vec![] } else { self.devices(&q) };
                let old = std::mem::replace(&mut self.last, new);
                for d in old.iter().chain(self.first.iter().filter(|_| leave)) { if d.version() >= 2 { d.release() } }
            }
            if leave { let _ = queue.flush(); return }
        }
    }

    fn copy(&self, q: &QueueHandle<Self>) {
        let Some(png) = self.news.lock().unwrap().copying.take() else { return };
        let (Some(m), Some((seat, serial))) = (&self.manager, &self.pressed) else { return };
        let Some(d) = self.seats.iter().position(|s| s.it == *seat).and_then(|k| self.first.get(k)) else { return };
        let s = m.create_data_source(q, png);
        s.offer(PICTURES[0].into());
        d.set_selection(Some(&s), *serial);
    }
    fn press(&mut self, on: &WlSeat, serial: u32) {
        if self.pressed.is_none() { self.news.lock().unwrap().ready = self.manager.is_some() }
        self.pressed = Some((on.clone(), serial));
    }

    fn post(&self, over: Vec<PathBuf>, fell: Vec<PathBuf>) {
        let mut n = self.news.lock().unwrap();
        n.over = over;
        n.fell.extend(fell);
        if let Some(c) = &n.ctx { c.request_repaint() }
    }
}

impl Dispatch<WlRegistry, ()> for Ear {
    fn event(s: &mut Self, r: &WlRegistry, e: registry::Event, _: &(), _: &Connection, q: &QueueHandle<Self>) {
        let registry::Event::Global { name, interface, version } = e else { return };
        match interface.as_str() {
            "wl_seat" => s.seats.push(Seat { it: r.bind(name, version.min(5), q, ()), keys: None, mouse: None, touch: None }),
            "wl_data_device_manager" => s.manager = Some(r.bind(name, version.min(3), q, ())),
            _ => {}
        }
    }
}
impl Dispatch<WlSeat, ()> for Ear {
    fn event(s: &mut Self, it: &WlSeat, e: seat::Event, _: &(), _: &Connection, q: &QueueHandle<Self>) {
        let (seat::Event::Capabilities { capabilities }, Some(x)) = (e, s.seats.iter_mut().find(|x| x.it == *it)) else { return };
        let has = match capabilities { WEnum::Value(c) => c, WEnum::Unknown(n) => Capability::from_bits_truncate(n) };
        // Un teclado o un mouse que se desenchufa deja de servir, y al volver es otro.
        if !has.contains(Capability::Keyboard) { if let Some(k) = x.keys.take_if(|k| k.version() >= 3) { k.release() } }
        else if x.keys.is_none() { x.keys = Some(it.get_keyboard(q, it.clone())) }
        if !has.contains(Capability::Pointer) { if let Some(m) = x.mouse.take_if(|m| m.version() >= 3) { m.release() } }
        else if x.mouse.is_none() { x.mouse = Some(it.get_pointer(q, it.clone())) }
        if !has.contains(Capability::Touch) { if let Some(t) = x.touch.take_if(|t| t.version() >= 3) { t.release() } }
        else if x.touch.is_none() { x.touch = Some(it.get_touch(q, it.clone())) }
    }
}
impl Dispatch<WlKeyboard, WlSeat> for Ear {
    fn event(s: &mut Self, _: &WlKeyboard, e: keyboard::Event, on: &WlSeat, _: &Connection, _: &QueueHandle<Self>) {
        if let keyboard::Event::Enter { serial, .. } | keyboard::Event::Key { serial, .. } | keyboard::Event::Modifiers { serial, .. } = e { s.press(on, serial) }
    }
}
impl Dispatch<WlPointer, WlSeat> for Ear {
    fn event(s: &mut Self, _: &WlPointer, e: pointer::Event, on: &WlSeat, _: &Connection, _: &QueueHandle<Self>) {
        if let pointer::Event::Button { serial, .. } = e { s.press(on, serial) }
    }
}
impl Dispatch<WlTouch, WlSeat> for Ear {
    fn event(s: &mut Self, _: &WlTouch, e: touch::Event, on: &WlSeat, _: &Connection, _: &QueueHandle<Self>) {
        if let touch::Event::Down { serial, .. } | touch::Event::Up { serial, .. } = e { s.press(on, serial) }
    }
}
/// La imagen que dejamos copiada: se la da a quien la pida hasta que alguien copie otra cosa.
impl Dispatch<WlDataSource, Arc<[u8]>> for Ear {
    fn event(_: &mut Self, it: &WlDataSource, e: source::Event, png: &Arc<[u8]>, _: &Connection, _: &QueueHandle<Self>) {
        match e {
            source::Event::Send { fd, .. } => {
                let png = png.clone();
                std::thread::spawn(move || { let _ = File::from(fd).write_all(&png); });
            }
            source::Event::Cancelled => it.destroy(),
            _ => {}
        }
    }
}
impl Dispatch<WlDataDeviceManager, ()> for Ear {
    fn event(_: &mut Self, _: &WlDataDeviceManager, _: manager::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<WlDataOffer, ()> for Ear {
    fn event(s: &mut Self, o: &WlDataOffer, e: offer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let Some(x) = s.offers.iter_mut().find(|x| x.it == *o) else { return };
        match e {
            offer::Event::Offer { mime_type } => x.kinds.push(mime_type),
            offer::Event::Action { dnd_action } => x.agreed = matches!(dnd_action, WEnum::Value(a) if a == DndAction::Copy || a == DndAction::Move),
            _ => {}
        }
    }
}
impl Dispatch<WlDataDevice, ()> for Ear {
    fn event(s: &mut Self, d: &WlDataDevice, e: device::Event, _: &(), c: &Connection, _: &QueueHandle<Self>) {
        match e {
            device::Event::DataOffer { id } => s.offers.push(Offer { it: id, kinds: vec![], agreed: false }),
            device::Event::Selection { id } => {
                let new = id.and_then(|o| s.offers.iter().position(|x| x.it == o)).map(|k| s.offers.remove(k));
                if let Some(o) = std::mem::replace(&mut s.news.lock().unwrap().copied, new) { o.it.destroy() }
            }
            device::Event::Enter { serial, id: Some(o), .. } => {
                // Donde les avisan a todos, el segundo aviso es del mismo arrastre: sin aceptar, espera a que termine.
                if s.drag.is_some() || !s.offers.iter().any(|x| x.it == o && x.has(FILES)) { return }
                o.accept(serial, Some(FILES.into()));
                if o.version() >= 3 {
                    // GNOME hasta la 46 confirma sólo si algo cambia, y ya pudo haber confirmado al pasar por la barra de título.
                    o.set_actions(DndAction::empty(), DndAction::empty());
                    o.set_actions(DndAction::Copy, DndAction::Copy);
                }
                let list = String::from_utf8(fetch(&o, FILES, c, 2, 1 << 22).unwrap_or_default()).unwrap_or_default();
                let list: String = list.lines().filter(|l| !l.starts_with('#')).map(|l| format!("{l}\n")).collect();
                let Some(paths) = crate::app::pasted_files(&list) else { return o.accept(serial, None) };
                s.post(paths.clone(), vec![]);
                s.drag = Some(Drag { on: d.clone(), it: o, paths });
            }
            device::Event::Leave | device::Event::Drop if s.drag.as_ref().is_none_or(|g| g.on == *d) => {
                if let Some(g) = s.drag.take() {
                    let fell = matches!(e, device::Event::Drop);
                    if fell && g.it.version() >= 3 && s.offers.iter().any(|x| x.it == g.it && x.agreed) { g.it.finish() }
                    s.post(vec![], if fell { g.paths } else { vec![] });
                }
                for o in s.offers.drain(..) { o.it.destroy() }
            }
            _ => {}
        }
    }
    event_created_child!(Ear, WlDataDevice, [device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ())]);
}
