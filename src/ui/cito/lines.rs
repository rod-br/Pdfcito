//! Lo que dice Cito: consejos que sirven en el momento y pavadas para el resto.
use crate::app::{App, Screen};
use crate::ui::canvas::{Mode, Tool};

#[derive(Clone, Copy, PartialEq)]
enum At {
    Any,
    Home,
    Edit,
    /// Hay algo elegido.
    Sel,
    Draw,
    Text,
    Organize,
    Images,
}

/// Consejos. El orden no se toca: los ya dichos se recuerdan por número.
const TIPS: [(At, &str); 49] = [
    (At::Home, "Soltá varios archivos juntos y te los uno en un solo PDF."),
    (At::Home, "También abro Word, Excel, Markdown y fotos. No soy delicado."),
    (At::Home, "Lo último que hiciste te espera acá abajo, tal como lo dejaste."),
    (At::Home, "Ctrl+O y elegís archivos sin soltar el teclado."),
    (At::Home, "¿Fotos del iPhone en HEIC? Pasan igual."),
    (At::Edit, "Doble clic en un renglón del PDF y lo reescribís ahí mismo."),
    (At::Edit, "Espacio y arrastrar: movés la hoja sin cambiar de herramienta."),
    (At::Edit, "Ctrl y la rueda acercan justo donde está el puntero."),
    (At::Edit, "Con la F desaparece todo menos la hoja. Con la F vuelve."),
    (At::Edit, "Ctrl+0 acomoda la hoja a la ventana."),
    (At::Edit, "La I toma el color de cualquier parte de la ventana."),
    (At::Edit, "Censurar no tapa: borra de verdad lo que hay abajo."),
    (At::Edit, "En Historial volvés a cualquier paso, no sólo al último."),
    (At::Edit, "Poné la firma en Multiplicar y parece hecha con birome."),
    (At::Edit, "El clic derecho sabe más trucos que yo."),
    (At::Edit, "Soltá otro PDF acá y sus hojas se suman al final."),
    (At::Edit, "El nombre de arriba se cambia con un clic."),
    (At::Edit, "¿Muy pesado para el mail? Al exportar, elegí Liviano."),
    (At::Edit, "Al exportar podés pedir hojas sueltas: 1-3, 5."),
    (At::Edit, "El ojito de Capas apaga cosas sin borrarlas."),
    (At::Edit, "Las capas se arrastran. La de más arriba tapa a las demás."),
    (At::Edit, "Sombra, marco, esquinas redondas: todo en Propiedades."),
    (At::Edit, "Trabajá tranquilo: guardo una copia cada vez que parás."),
    (At::Sel, "Los números cambian la opacidad: 5 es 50 %, 0 es 100 %."),
    (At::Sel, "Alt y arrastrar deja una copia."),
    (At::Sel, "Con Mayús sumás más cosas a la selección."),
    (At::Sel, "Ctrl+G mete lo elegido en una carpeta."),
    (At::Sel, "Las flechas mueven de a un punto. Con Mayús, de a diez."),
    (At::Sel, "Apretá Ctrl mientras arrastrás y no se pega a las guías."),
    (At::Sel, "Girando con Mayús va de a 15 grados."),
    (At::Sel, "Ctrl+D duplica. Úsese con moderación."),
    (At::Draw, "Con Mayús, las líneas salen derechas y los rectángulos, cuadrados."),
    (At::Draw, "Cambiá el color y se me tiñe la cola. Mirá."),
    (At::Text, "Clic para un texto suelto. Arrastrá para fijar el ancho."),
    (At::Organize, "Arrastrá las hojas para cambiarles el orden."),
    (At::Organize, "Elegí varias con Ctrl y giralas todas juntas."),
    (At::Organize, "Extraer a un PDF saca sólo las hojas elegidas."),
    (At::Images, "Arrastrá la línea del medio y compará antes y después."),
    (At::Images, "Un PDF también entra acá: sale una imagen por hoja."),
    (At::Images, "Aplicar a todas les copia los retoques a las demás."),
    (At::Images, "WebP suele pesar menos que JPG con la misma pinta."),
    (At::Any, "Si te tapo algo, arrastrame a otro lado."),
    (At::Any, "Pasame el puntero por la cabeza. Dale."),
    (At::Any, "Con clic derecho me mandás a dormir, a jugar o a callar."),
    (At::Home, "Copiá una foto o un archivo donde sea y pegalo acá con Ctrl+V."),
    (At::Edit, "¿Sacaste una captura? Ctrl+V y queda pegada en la hoja."),
    (At::Sel, "Ctrl+Mayús+C copia esto como imagen, para pegarlo en un mail o un chat."),
    (At::Edit, "Tocá el número de hoja y escribí a cuál ir."),
    (At::Edit, "Ctrl+F busca una palabra en todas las hojas. Y la cambia por otra."),
];

const JOKES: [&str; 48] = [
    "Soy mitad gato, mitad resma.",
    "«Los PDF no se editan», decían.",
    "Me comí la página 4. Mentira. ¿O no?",
    "Hoy firmé tres contratos y no leí ninguno.",
    "Si me quedo quieto, ¿parezco un clip?",
    "Esta es mi cara de estar trabajando.",
    "La letra chica es la más rica.",
    "Una vez imprimí un PDF. No estoy orgulloso.",
    "Mi abuelo era un fax.",
    "Sueño con resmas A4.",
    "Hago más horas extra que la impresora.",
    "Vos tranqui, yo vigilo el cursor.",
    "Escaneé mi panza. Salió en blanco.",
    "En la nube hay archivos. Acá hay gato.",
    "Iba a decir algo importante y me distrajo una pelusa.",
    "Te está quedando lindo. En serio.",
    "Tengo siete vidas y todas están en el historial.",
    "Vi familias pelearse por Carta o A4.",
    "No muerdo. Bueno, papel sí.",
    "¿Sabés qué falta ahí? Un gato.",
    "Me dijeron que saltara la página. Salté.",
    "Los lunes tendrían que venir en modo borrador.",
    "Leí los términos y condiciones. Ganan ellos.",
    "Estoy a dos clics de acostarme arriba del teclado.",
    "¿Eso es Comic Sans? No juzgo. Un poco.",
    "Mi color favorito es el papel.",
    "Una hoja en blanco no es un problema. Es una cama.",
    "Dicen que el orden de los factores… ¡una mosca!",
    "Yo también tengo capas. De pelo, pero cuentan.",
    "Tomá agua. Yo tomo mate.",
    "¿Y si le ponemos una sombrita?",
    "Si nadie mira, esto es una siesta de investigación.",
    "Guardo todos tus secretos. Y dos medialunas.",
    "A mí me hicieron en Rust. Por eso no me caigo.",
    "El margen de 2,5 es un estado mental.",
    "¿Vamos bien? Vamos bien.",
    "Un buen corte de página cura cualquier cosa.",
    "Estoy aprendiendo a escribir con la cola. Va queriendo.",
    "Che, parpadeá. Hace rato que no parpadeás.",
    "Mi plan de hoy: esto. Mirarte trabajar.",
    "Conté las hojas. Después me dormí.",
    "Nadie espera una marca de agua un martes.",
    "Si fuera un formato sería GATO, sin pérdida.",
    "Acá adentro no entra internet. Ni moscas, casi.",
    "¿Puedo comerme lo que borrás? Digo, ya que está.",
    "Me gusta cuando arrastrás cosas. Me dan ganas de cazarlas.",
    "Un documento por vez. O cuarenta. Vos dirás.",
    "Shh. Escuchá. Nada. Qué lindo es trabajar sin conexión.",
];

pub const POKED: [&str; 7] = ["¿Eh?", "Acá estoy.", "Miau.", "¿Me llamaste?", "Decime.", "Estaba concentradísimo.", "Presente."];
pub const FED_UP: [&str; 4] = ["Bueno, basta, che.", "Te voy a morder. Despacito.", "¿No tenías que trabajar?", "Con el dedo no, con el dedo no."];
pub const PETTED: [&str; 5] = ["Rrrrr…", "Ahí. Justo ahí.", "Seguí, seguí.", "Está bien, un ratito.", "Rrrr… no pares."];
pub const DREAMS: [&str; 5] = ["Zzz… márgenes… zzz", "Zzz… A4… A4…", "Zzz… esa hoja no… es mía", "Zzz… guardar como… zzz", "Zzz… pescado.pdf… zzz"];
pub const WOKEN: [&str; 3] = ["¿Qué? No dormía. Descansaba los ojos.", "¿Ya exportamos?", "Soñé que era un JPG."];
pub const DROPPED: [&str; 4] = ["Acá se ve mejor.", "Siempre caigo parado.", "Linda vista.", "Bueno, me quedo acá."];

/// Lo que comenta de algo que acaba de pasar.
pub fn remark(a: super::Act) -> &'static [&'static str] {
    use super::Act::*;
    match a {
        Toss => &["Nunca me cayó bien.", "Chau, chau.", "Con Ctrl+Z vuelve. Por las dudas."],
        Twice => &["¿Dos? Siempre hay lugar para dos.", "Ahora hay que ponerles nombre."],
        Turn(_) => &["Me mareé un poco.", "Así se lee mejor. Creo."],
        Rewind(-1) => &["Acá no pasó nada.", "¿Qué error? Yo no vi ninguno.", "Marcha atrás."],
        Stamp => &["Guardado. Podés respirar.", "Archivado, sellado y con pelo."],
        Dye => &["Este color me queda.", "¿Me hace ver más flaco?"],
        Flash => &["Salió divino.", "Digan «whisky»."],
        Lock => &["De acá no se mueve."],
        Cover => &["Yo no vi nada.", "¿Qué cosa? ¿Dónde?"],
        Lens => &["¿Estás buscando píxeles?", "Desde acá se ve hasta el arrepentimiento."],
        Seek => &["Si está, lo encuentro.", "¿Qué se te perdió?", "Olfateando…"],
        Swap => &["Cambiados. Ni se nota.", "Uno por uno, con la patita."],
        _ => &[],
    }
}

/// Consejos que vienen al caso ahora, con su número.
pub fn tips(app: &App) -> Vec<(u16, &'static str)> {
    let here: Vec<At> = match (app.screen, &app.ed) {
        (Screen::Home, _) => vec![At::Home, At::Any],
        (Screen::Images, _) => vec![At::Images],
        (Screen::Editor, Some(ed)) if ed.canvas.mode == Mode::Organize => vec![At::Organize],
        (Screen::Editor, Some(ed)) => match ed.canvas.tool {
            Tool::Text => vec![At::Text, At::Edit],
            Tool::Pen | Tool::Marker | Tool::Shape(_) => vec![At::Draw, At::Edit],
            _ if !ed.canvas.sel.is_empty() => vec![At::Sel],
            _ => vec![At::Edit, At::Any],
        },
        _ => vec![At::Any],
    };
    TIPS.iter().enumerate().filter(|(_, t)| here.contains(&t.0)).map(|(i, t)| (i as u16, t.1)).collect()
}
pub fn jokes() -> &'static [&'static str] { &JOKES }

/// Comentarios sobre el documento que está abierto y la hora que es.
pub fn about(app: &App) -> Vec<String> {
    use chrono::Timelike;
    let mut v = vec![];
    let h = chrono::Local::now().hour();
    match h {
        0 => v.push("Son las doce y pico. El PDF va a seguir ahí mañana.".into()),
        1 => v.push("Es la una. El PDF va a seguir ahí mañana.".into()),
        2..5 => v.push(format!("Son las {h}. El PDF va a seguir ahí mañana.")),
        5..8 => v.push("Qué madrugón. ¿Hay café?".into()),
        12..14 => v.push("Es hora de comer. Yo ya comí: tres hojas.".into()),
        22..24 => v.push("Un ratito más y a la cama.".into()),
        _ => {}
    }
    let Some(ed) = app.ed.as_ref().filter(|_| app.screen == Screen::Editor) else { return v };
    let n = ed.doc.name.to_lowercase();
    let mut say = |has: &[&str], t: &str| if has.iter().any(|w| n.contains(w)) { v.push(t.into()) };
    say(&["final"], "¿Final? ¿O final_final_v3?");
    say(&["factura", "recibo", "ticket"], "Otra factura. Qué vida glamorosa.");
    say(&["contrato", "acuerdo"], "Leí el contrato. No firmes con sueño.");
    say(&["cv", "curriculum", "currículum"], "Contratalo, contratalo, contratalo.");
    say(&["tesis", "monograf", "tp"], "¿Dormiste? Yo sí. Por los dos.");
    say(&["copia"], "Una copia de la copia de la copia.");
    say(&["menu", "menú", "receta"], "Me dio hambre. Lo digo sin segundas intenciones.");
    say(&["invita", "cumple"], "¿Hay torta? ¿Hay papel de regalo?");
    let k = ed.doc.pages.len();
    if k > 80 { v.push(format!("{k} hojas. ¿Quién te hizo tan mal?")) }
    if k == 1 { v.push("Una sola hoja. Un canapé.".into()) }
    v
}
/// Lo primero que dice al abrir.
pub fn hello(first: bool) -> String {
    use chrono::Timelike;
    if first { return "¡Hola! Soy Cito. Me quedo por acá mientras trabajás.".into() }
    match chrono::Local::now().hour() { 5..12 => "Buen día. ¿Qué hacemos hoy?", 12..20 => "Buenas. ¿Qué me trajiste?", _ => "Buenas noches. Prendo la lamparita." }.into()
}
