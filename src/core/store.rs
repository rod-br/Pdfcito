//! Disco: proyectos `.pdfcito`, recientes, firmas guardadas y preferencias.
use super::model::*;
use super::{Msg, Res};
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn dir() -> PathBuf {
    let base = std::env::var_os("PDFCITO_DATA").map(PathBuf::from).or_else(|| dirs::data_dir().map(|d| d.join("Pdfcito")));
    let d = base.unwrap_or_else(|| std::env::temp_dir().join("Pdfcito"));
    let _ = std::fs::create_dir_all(d.join("recientes"));
    d
}

/// Escribe al lado y renombra: si se corta la luz, queda el archivo anterior entero.
pub fn write_safe(path: &Path, bytes: &[u8]) -> Res<()> {
    let what = format!("No pude guardar «{}»", path.display());
    let mut name = path.file_name().ok_or(what.clone())?.to_os_string();
    // Cada copia abierta del programa usa el suyo.
    name.push(format!(".{}.parcial", std::process::id()));
    let tmp = path.with_file_name(name);
    let mut f = std::fs::File::create(&tmp).msg(&what)?;
    f.write_all(bytes).and_then(|_| f.sync_all()).msg(&what)?;
    drop(f);
    std::fs::rename(&tmp, path).msg(&what)
}

pub fn pack(doc: &Doc) -> Res<Vec<u8>> {
    let doc = doc.pruned();
    let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
    let packed = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let raw = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let what = "No pude armar el proyecto";
    z.start_file("proyecto.json", packed).msg(what)?;
    z.write_all(&serde_json::to_vec(&doc).msg(what)?).msg(what)?;
    for (id, s) in &doc.sources {
        z.start_file(format!("pdf/{id}"), packed).msg(what)?;
        z.write_all(&s.bytes).msg(what)?;
    }
    for (id, a) in &doc.assets {
        z.start_file(format!("img/{id}"), raw).msg(what)?;
        z.write_all(&a.bytes).msg(what)?;
    }
    Ok(z.finish().msg(what)?.into_inner())
}

pub fn unpack(bytes: &[u8]) -> Res<Doc> {
    let what = "No pude abrir el proyecto";
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unread(what)?;
    let mut read = |n: &str| -> Res<Vec<u8>> {
        let mut v = vec![];
        z.by_name(n).unread(what)?.take(2 << 30).read_to_end(&mut v).unread(what)?;
        Ok(v)
    };
    let json = read("proyecto.json")?;
    let mut d: Doc = serde_json::from_slice(&json).unread(what)?;
    // Los proyectos de antes no guardaban las capas que trae el PDF.
    let old = !json.windows(9).any(|w| w == b"\"native\":");
    let ids: Vec<u32> = d.sources.keys().copied().collect();
    for id in ids {
        let s = Source::new(d.sources[&id].name.clone(), read(&format!("pdf/{id}"))?);
        if old {
            d.native.extend(super::layers::read(&*s.doc()?, id));
        }
        d.sources.insert(id, s.into());
    }
    let ids: Vec<u32> = d.assets.keys().copied().collect();
    for id in ids {
        let a = Asset { bytes: read(&format!("img/{id}"))?.into(), ..(*d.assets[&id]).clone() };
        d.assets.insert(id, a.into());
    }
    Ok(d)
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Algo que se editó hace poco. El trabajo vive en una copia propia, aunque nunca se haya guardado.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Recent {
    pub id: String,
    pub name: String,
    pub pages: usize,
    pub when: u64,
    /// Archivo de proyecto elegido por la persona, si guardó uno.
    #[serde(default)]
    pub path: Option<PathBuf>,
}
impl Recent {
    pub fn file(&self) -> PathBuf {
        dir().join("recientes").join(format!("{}.pdfcito", self.id))
    }
    pub fn thumb(&self) -> PathBuf {
        dir().join("recientes").join(format!("{}.png", self.id))
    }
    pub fn ago(&self) -> String {
        let s = now().saturating_sub(self.when);
        let f = |n: u64, one: &str, many: &str| if n == 1 { format!("hace 1 {one}") } else { format!("hace {n} {many}") };
        match s {
            0..60 => "recién".into(),
            60..3600 => f(s / 60, "minuto", "minutos"),
            3600..86400 => f(s / 3600, "hora", "horas"),
            86400..172800 => "ayer".into(),
            _ => f(s / 86400, "día", "días"),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub enum Signature {
    Ink { strokes: std::sync::Arc<Vec<Vec<[f32; 3]>>>, aspect: f32, color: Rgb },
    Typed { text: String, font: String, color: Rgb },
    /// PNG guardado en la carpeta de datos.
    Image { file: String, w: u32, h: u32 },
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    pub dark: bool,
    pub recents: Vec<Recent>,
    pub signatures: Vec<Signature>,
    pub last_dir: Option<PathBuf>,
    pub calm: bool,
    /// Ancho del panel del editor y qué parte ocupan las propiedades.
    pub panel: f32,
    pub split: f32,
    /// Cito acompaña mientras se trabaja.
    pub buddy: bool,
    /// Escenas a pantalla completa mientras se exporta o se convierte.
    pub scenes: bool,
    /// Cuánto comenta: 0 nada, 1 cada tanto, 2 seguido.
    pub talk: u8,
    /// Dónde se sienta, de izquierda (0) a derecha (1).
    pub buddy_x: f32,
    /// Consejos que ya dio, un bit por cada uno. El último es el saludo.
    pub told: u64,
    /// El tamaño de la ventana cuando no estaba maximizada, y si la última vez lo estaba.
    pub window: Option<[f32; 2]>,
    pub maximized: bool,
    /// Un archivo suelto se abre para leer; editar es un botón aparte.
    pub read_first: bool,
    /// Tono del papel al leer: 0 blanco, 1 sepia, 2 suave.
    pub paper: u8,
}
impl Default for Settings {
    fn default() -> Self {
        Self { dark: false, recents: vec![], signatures: vec![], last_dir: None, calm: false, panel: 292.0, split: 0.5, buddy: true, scenes: true, talk: 1, buddy_x: 1.0, told: 0, window: None, maximized: false, read_first: true, paper: 0 }
    }
}

pub const MAX_RECENTS: usize = 24;

/// Una lista que cambiaron dos a la vez: queda lo que sumó cada uno y se va lo que borró cualquiera.
fn blend<T: Clone>(base: &[T], mine: &[T], disk: &[T], same: impl Fn(&T, &T) -> bool) -> Vec<T> {
    let has = |l: &[T], x: &T| l.iter().any(|y| same(x, y));
    let kept = mine.iter().filter(|x| has(disk, x) || !has(base, x));
    kept.chain(disk.iter().filter(|x| !has(mine, x) && !has(base, x))).cloned().collect()
}

impl Settings {
    pub fn load() -> Self {
        let f = dir().join("ajustes.json");
        let Ok(b) = std::fs::read(&f) else { return Self::default() };
        serde_json::from_slice(&b).unwrap_or_else(|_| {
            // No se pisa un archivo que no se entiende: queda al costado.
            let _ = std::fs::rename(&f, f.with_extension("json.dañado"));
            Self::default()
        })
    }
    /// Guarda sin pisar lo que haya guardado otra ventana abierta. `base` es cómo estaba todo la última vez que esta leyó o guardó.
    pub fn save(&mut self, base: &mut Self) -> Res<()> {
        let path = dir().join("ajustes.json");
        // De a una por vez, también entre programas.
        let turn = std::fs::File::create(dir().join("ajustes.turno")).ok();
        if let Some(t) = &turn { let _ = t.lock(); }
        let disk = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok());
        let all = match disk { Some(d) => self.join(base, d), None => self.clone() };
        write_safe(&path, &serde_json::to_vec_pretty(&all).msg("Ajustes")?)?;
        *base = self.clone();
        Ok(())
    }
    /// Lo que hay que escribir si en el disco dice `disk`: de lo que esta ventana no cambió vale lo de allá. Las listas se juntan acá también.
    pub fn join(&mut self, base: &Self, disk: Self) -> Self {
        self.recents = blend(&base.recents, &self.recents, &disk.recents, |a, b| a.id == b.id);
        for r in &mut self.recents {
            if let Some(d) = disk.recents.iter().find(|d| d.id == r.id && d.when > r.when) { *r = d.clone() }
        }
        self.recents.sort_by_key(|r| std::cmp::Reverse(r.when));
        self.trim();
        self.signatures = blend(&base.signatures, &self.signatures, &disk.signatures, |a, b| a == b);
        let fields = |s: &Self| match serde_json::to_value(s) { Ok(serde_json::Value::Object(m)) => m, _ => Default::default() };
        let (was, mut all) = (fields(base), fields(&disk));
        for (k, v) in fields(self) { if was.get(&k) != Some(&v) { all.insert(k, v); } }
        let all = serde_json::from_value(serde_json::Value::Object(all)).unwrap_or(disk);
        Self { recents: self.recents.clone(), signatures: self.signatures.clone(), ..all }
    }
    pub fn touch(&mut self, r: Recent) {
        self.recents.retain(|x| x.id != r.id);
        self.recents.insert(0, r);
        self.trim();
    }
    fn trim(&mut self) {
        while self.recents.len() > MAX_RECENTS {
            // El recién llegado queda primero; se va el más viejo.
            let old = self.recents.pop().unwrap();
            self.forget_files(&old);
        }
    }
    pub fn forget(&mut self, id: &str) {
        if let Some(i) = self.recents.iter().position(|r| r.id == id) {
            let r = self.recents.remove(i);
            self.forget_files(&r);
        }
    }
    fn forget_files(&self, r: &Recent) {
        let _ = std::fs::remove_file(r.file());
        let _ = std::fs::remove_file(r.thumb());
    }
}
