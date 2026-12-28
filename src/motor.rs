//! El motor: busca cámaras, atiende a cada una en su propio hilo y copia lo nuevo.

use crate::almacen::{Almacen, Orden, Parcial};
use crate::mdns::{self, Anuncio};
use crate::modelo::{clasificar, Archivo, InfoCamara, Tipo};
use crate::ptp::*;
use crate::registro::{Ajustes, Registro, Reglas};
use crate::revision::{Lector, Resultado, Resumen, Revisando, Revision};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

const TROZO: u32 = 4 * 1024 * 1024;
const TROZO_CABLE: u32 = 16 * 1024 * 1024;
const MIRAR_TARJETA: Duration = Duration::from_secs(3);
/// Windows avisa al enchufar algo; esto es solo por si acaso
const MIRAR_CABLES: Duration = Duration::from_secs(30);
const MIRAR_BORRADOS: Duration = Duration::from_secs(10);
const MIRAR_GRABACION: Duration = Duration::from_millis(1500);
/// Al hacer una foto, la cámara puede contestar "ocupada" un rato. Hay que insistir
/// antes de dar una lectura por perdida.
const PACIENCIA: Duration = Duration::from_secs(15);
/// Y aun así, nunca rendirse del todo: se vuelve a probar pasado este tiempo.
const DESCANSO: Duration = Duration::from_secs(60);
/// Al salir, lo que se le da a la foto que está llegando para que acabe
const ULTIMA_FOTO: Duration = Duration::from_secs(9);

/// Lo que el motor necesita de la interfaz. Hoy es la consola; mañana, la bandeja.
pub trait Interfaz: Send + Sync {
    fn decir(&self, camara: &str, texto: &str);
    fn detalle(&self, texto: &str);
    fn progreso(&self, camara: &str, nombre: &str, hecho: u64, total: u64, vel: f64);
    /// ¿Sale este código en la cámara? `sigue` deja de ser cierto si ya no hace falta contestar.
    fn confirmar_codigo(&self, modelo: &str, codigo: &str, sigue: &dyn Fn() -> bool) -> bool;
    /// Cámara nueva con archivos: ¿copiarlos (true) o solo lo que haga desde ahora?
    fn copiar_lo_que_hay(&self, camara: &str, n: usize, bytes: u64, sigue: &dyn Fn() -> bool) -> bool;

    // Lo que sigue solo le interesa a la bandeja
    /// `dir` es None si está por cable.
    fn conectada(&self, _id: &str, _camara: &str, _dir: Option<IpAddr>) {}
    /// Vídeos RAW que hay en la cámara, lo más nuevo primero
    fn raws(&self, _id: &str, _l: Vec<Raw>) {}
    /// Archivos ya copiados que siguen en la cámara y ya no están en el PC. 0: ninguno.
    fn borrados(&self, _id: &str, _camara: &str, _n: usize) {}
    /// Cómo va la comprobación de la tarjeta
    fn revision(&self, _id: &str, _r: Option<Revisando>) {}
    fn fase(&self, _id: &str, _camara: &str, _f: Fase) {}
    fn copiado(&self, _id: &str) {}
    /// Alguien está mirando el panel: vale la pena pedir miniaturas y batería.
    fn mirando(&self) -> bool {
        false
    }
    /// Imagen del archivo que se está copiando. None si no tiene.
    fn miniatura(&self, _id: &str, _jpeg: Option<crate::miniaturas::Jpeg>) {}
    fn datos(&self, _id: &str, _d: Datos) {}
    fn no_acepta(&self, _camara: &str) {}
    fn incompatible(&self, _modelo: &str) {}
    /// Esta cámara no deja leer la tarjeta: manda ella lo que se marque en ella
    fn recibe(&self, _id: &str) {}
    /// Resultado de probar una dirección escrita a mano
    fn direccion(&self, _dir: IpAddr, _bien: bool) {}
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EstadoRaw {
    EnTarjeta,
    Pedido,
    Copiado,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Raw {
    pub nombre: String,
    pub fecha: String,
    pub tam: u64,
    pub estado: EstadoRaw,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fase {
    Preparando,
    Ocupada,
    Grabando,
    /// `hecho` de 0 a 1 es del archivo actual. `segundos`, para acabar con todos. `total` es 0
    /// si no se sabe cuántos son.
    Copiando { cual: usize, total: usize, hecho: f32, segundos: u64, vel: f64 },
    SinSitio { faltan: u64 },
    /// Comparando la tarjeta con las copias del PC. `hecho` de 0 a 1, `segundos` para acabar.
    Comprobando { hecho: f32, segundos: u64 },
    AlDia,
    Fuera,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Datos {
    pub bateria: Option<u8>,
    /// Bytes libres en cada tarjeta puesta
    pub libres: Vec<(u32, u64)>,
    /// Vídeos RAW que solo están en una tarjeta: (tarjeta, cuántos)
    pub sin_copia: Option<(u32, usize)>,
}

pub struct Motor {
    pub ui: Arc<dyn Interfaz>,
    pub almacen: Almacen,
    pub registro: Arc<Mutex<Registro>>,
    pub ajustes: Arc<Mutex<Ajustes>>,
    pub parar: Arc<AtomicBool>,
    pub nombre_pc: String,
    /// Qué hacer con lo que ya hay en una cámara nueva. None = preguntar.
    pub copiar_todo: Option<bool>,
    /// Cámaras fijas, por si la red no deja que se anuncien.
    pub fijas: Mutex<Vec<Anuncio>>,
    /// Buscar cámaras ya, olvidando las esperas
    pub buscar_ya: AtomicBool,
    /// Sube cada vez que se toca un ajuste, para que cada cámara lo vuelva a leer
    pub cambios: AtomicU32,
    /// Qué cámara es cada anuncio, si ya ha estado conectada
    pub conocidas: Mutex<HashMap<String, String>>,
    pub en_uso: Mutex<HashSet<String>>,
    /// Acceso a las cámaras por USB, si este sistema lo tiene
    pub cables: Option<Arc<dyn Cables>>,
    /// Han enchufado o quitado algo: mirar ya
    pub mirar_cables: AtomicBool,
    /// Cámaras conectadas por cable. El Wi-Fi se aparta.
    pub por_cable: Mutex<HashSet<String>>,
    /// Contestación a "¿copio otra vez lo que has borrado?"
    pub otra_vez: Mutex<HashMap<String, bool>>,
    /// Han pedido comprobar una tarjeta (true) o dejarlo (false). "*" es la primera que llegue.
    pub comprobar: Mutex<HashMap<String, bool>>,
    /// Comprobaciones empezadas, para seguirlas si la cámara se va y vuelve
    pub revisiones: Mutex<HashMap<String, Revision>>,
    /// Para despertar al motor sin esperar a la siguiente vuelta
    pub timbre: Mutex<Option<Sender<(String, Fin)>>>,
    /// Lo que ya se ha dicho de cada cámara, para no repetirlo en cada conexión
    pub dicho: Mutex<HashMap<String, Vec<Archivo>>>,
    pub informadas: Mutex<HashSet<String>>,
}

/// Por dónde se llega a una cámara.
enum Puerta {
    Red(Anuncio),
    Cable(String),
}

/// Cómo acabó la visita a una cámara, y por tanto cuándo volver a intentarlo.
#[derive(Debug, PartialEq)]
pub enum Fin {
    Parado,
    Perdida(String),
    NoConecta(String),
    Emparejada,
    Cancelada,
    Rechazada,
    Repetida,
    Olvidada,
    /// Ha llegado la misma cámara por cable
    Cedida,
    Incompatible,
}

/// Un archivo por copiar. Puede estar en las dos tarjetas.
#[derive(Clone)]
struct Pendiente {
    tipo: Tipo,
    /// (tarjeta, número) y sus datos. La primera es la preferida.
    fuentes: Vec<((u32, u32), Archivo)>,
}

struct EnCurso {
    p: Pendiente,
    parcial: Parcial,
    tam: u64,
    leido: u64,
    tardado: Duration,
    /// Desde cuándo la cámara contesta con errores
    fallando: Option<Instant>,
}

/// Libera la cámara al terminar, pase lo que pase.
struct EnUso<'a>(&'a Motor, String);
impl Drop for EnUso<'_> {
    fn drop(&mut self) {
        cerrojo(&self.0.en_uso).remove(&self.1);
    }
}

pub fn cerrojo<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn tamano(n: u64) -> String {
    match n {
        1_000_000_000.. => format!("{:.2} GB", n as f64 / 1e9),
        1_000_000.. => format!("{:.1} MB", n as f64 / 1e6),
        _ => format!("{:.0} KB", n as f64 / 1e3),
    }
}

impl Motor {
    pub fn llamar(&self) {
        if let Some(t) = &*cerrojo(&self.timbre) {
            let _ = t.send((String::new(), Fin::Parado));
        }
    }

    fn parando(&self) -> bool {
        self.parar.load(Ordering::Relaxed)
    }

    /// Espera a trocitos para poder parar enseguida.
    fn dormir(&self, d: Duration) {
        let t = Instant::now();
        while t.elapsed() < d && !self.parando() {
            thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn funcionar(self: &Arc<Self>) {
        let (tx, rx) = channel::<(String, Fin)>();
        let mut hilos: HashMap<String, thread::JoinHandle<()>> = HashMap::new();
        let mut no_antes: HashMap<String, Instant> = HashMap::new();
        let mut fallos: HashMap<String, u32> = HashMap::new();
        let mut ultimo: HashMap<String, String> = HashMap::new();
        let mut donde: HashMap<String, IpAddr> = HashMap::new();
        *cerrojo(&self.timbre) = Some(tx.clone());
        let mut cables_mirados: Option<Instant> = None;
        self.ui.decir("", "Esperando cámaras...");
        // Si desaparece la carpeta (un disco externo, por ejemplo), la app decide qué hacer
        while !self.parando() && self.almacen.raiz.is_dir() {
            if self.buscar_ya.swap(false, Ordering::Relaxed) {
                no_antes.clear();
                fallos.clear();
                cables_mirados = None;
            }
            // Los cables primero: enchufarla y que empiece
            if self.mirar_cables.swap(false, Ordering::Relaxed) {
                no_antes.retain(|k, _| !k.starts_with("usb "));
                cables_mirados = None;
            }
            if let Some(c) = self.cables.as_ref().filter(|_| cables_mirados.is_none_or(|t| t.elapsed() > MIRAR_CABLES)) {
                cables_mirados = Some(Instant::now());
                for cual in c.buscar() {
                    let clave = format!("usb {cual}");
                    if self.parando() || hilos.contains_key(&clave) || no_antes.get(&clave).is_some_and(|t| Instant::now() < *t) {
                        continue;
                    }
                    hilos.insert(clave.clone(), self.lanzar(clave, Puerta::Cable(cual), &tx));
                }
            }
            let mut vistas = cerrojo(&self.fijas).clone();
            vistas.extend(mdns::buscar(Duration::from_millis(1500), &self.parar));
            for a in vistas {
                // Al ponerla a emparejar cuenta como otra: no valen las esperas de antes
                let clave = format!("{}{}", a.instancia, if a.empareja { "+" } else { "" });
                // La misma cámara puede llegar anunciada y escrita a mano
                let ocupada = |d: &IpAddr| *d == a.dir.ip() && !d.is_loopback();
                if self.parando()
                    || hilos.contains_key(&clave)
                    || hilos.keys().any(|k| donde.get(k).is_some_and(ocupada))
                    || no_antes.get(&clave).is_some_and(|t| Instant::now() < *t)
                    || cerrojo(&self.conocidas).get(&a.instancia).is_some_and(|i| cerrojo(&self.por_cable).contains(i))
                {
                    continue;
                }
                donde.insert(clave.clone(), a.dir.ip());
                hilos.insert(clave.clone(), self.lanzar(clave, Puerta::Red(a), &tx));
            }
            // Con alguna ya conectada y nadie mirando, buscar con más calma
            let calma = !cerrojo(&self.en_uso).is_empty() && !self.ui.mirando();
            let hasta = Instant::now() + Duration::from_millis(if calma { 6000 } else { 1500 });
            while let Ok((clave, fin)) =
                rx.recv_timeout(hasta.saturating_duration_since(Instant::now()))
            {
                if clave.is_empty() {
                    break; // el timbre
                }
                hilos.remove(&clave);
                let n = fallos.entry(clave.clone()).or_default();
                let (espera, texto) = match &fin {
                    Fin::Parado | Fin::Emparejada => (3, None),
                    Fin::Perdida(t) => (3, Some(format!("Desconectada: {t}."))),
                    Fin::NoConecta(t) => {
                        *n += 1;
                        ((3u64 << (*n).min(4)).min(30), Some(format!("No se puede conectar: {t}.")))
                    }
                    Fin::Rechazada => (60, Some(
                        "La cámara no acepta este PC. Crea en ella un perfil de red nuevo, o cierra \
                         WTU, NX Tether u OpenZCine si están abiertos.".into())),
                    Fin::Cancelada => (600, None),
                    Fin::Repetida => (30, None),
                    Fin::Cedida => (10, None),
                    Fin::Olvidada => (600, None),
                    Fin::Incompatible => (24 * 3600, None),
                };
                if !matches!(fin, Fin::NoConecta(_)) {
                    *n = 0;
                }
                if fin == Fin::Emparejada {
                    // Está reiniciando su Wi-Fi: no hace falta correr
                    let normal = clave.trim_end_matches('+').to_string();
                    no_antes.insert(normal, Instant::now() + Duration::from_secs(espera));
                }
                no_antes.insert(clave.clone(), Instant::now() + Duration::from_secs(espera));
                // Sin repetir lo mismo una y otra vez
                if let Some(t) = texto {
                    if matches!(fin, Fin::Perdida(_)) || ultimo.get(&clave) != Some(&t) {
                        self.ui.decir("", &t);
                    }
                    ultimo.insert(clave, t);
                } else {
                    ultimo.remove(&clave);
                }
            }
        }
        self.parar.store(true, Ordering::Relaxed);
        // Dar tiempo a despedirse de las cámaras
        let limite = Instant::now() + Duration::from_secs(12);
        while hilos.values().any(|h| !h.is_finished()) && Instant::now() < limite {
            thread::sleep(Duration::from_millis(50));
        }
    }

    fn lanzar(self: &Arc<Self>, clave: String, p: Puerta, tx: &Sender<(String, Fin)>) -> thread::JoinHandle<()> {
        let (yo, tx) = (self.clone(), tx.clone());
        thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| yo.atender(&p)));
            let fin = r.unwrap_or_else(|_| Fin::Perdida("error interno del programa".into()));
            let _ = tx.send((clave, fin));
        })
    }

    fn atender(&self, p: &Puerta) -> Fin {
        let mut dentro = false;
        let r = match p {
            Puerta::Red(a) => self.visita_red(a, &mut dentro),
            Puerta::Cable(c) => self.visita_cable(c, &mut dentro),
        };
        match r {
            Ok(f) => f,
            Err(Error::Parar) => Fin::Parado,
            Err(Error::Rechazada(m)) => {
                self.ui.detalle(&format!("Rechazada con motivo 0x{m:X}"));
                let Puerta::Red(a) = p else { return Fin::Rechazada };
                let id = cerrojo(&self.conocidas).get(&a.instancia).cloned();
                let nombre = id.and_then(|i| cerrojo(&self.ajustes).nombre_camara(&i));
                self.ui.no_acepta(&nombre.unwrap_or_default());
                Fin::Rechazada
            }
            Err(Error::Respuesta(OPEN_SESSION, ACCESO_DENEGADO)) => {
                Fin::NoConecta("está ocupada, quizá grabando".into())
            }
            Err(e) if dentro => Fin::Perdida(e.to_string()),
            Err(e) => Fin::NoConecta(e.to_string()),
        }
    }

    fn visita_cable(&self, cual: &str, dentro: &mut bool) -> Res<Fin> {
        let cables = self.cables.as_ref().ok_or(Error::Parar)?;
        let mut con = cables.abrir(cual)?;
        let info = InfoCamara::leer(&con.pedir(GET_DEVICE_INFO, &[])?)
            .ok_or_else(|| Error::Conexion("no se entiende qué cámara es".into()))?;
        self.contar_info("cable USB", &info);
        if !info.puede(GET_OBJECT_HANDLES) || !(info.puede(GET_PARTIAL) || info.puede(GET_OBJECT)) {
            self.ui.decir(&info.bonito(), "Por cable no deja leer la tarjeta. Mira que esté en modo MTP/PTP.");
            return Ok(Fin::Incompatible);
        }
        // Sin número de serie no hay forma de distinguir dos iguales
        let id = info.id().unwrap_or_else(|| format!("{}#", info.modelo));
        let id = cerrojo(&self.ajustes).conocida(&id);
        cerrojo(&self.por_cable).insert(id.clone());
        let r = self.visita(con, info, id.clone(), None, false, dentro);
        cerrojo(&self.por_cable).remove(&id);
        r
    }

    /// Al informe, para poder ayudar con cámaras que no tenemos. Sin el número de serie.
    fn contar_info(&self, por: &str, info: &InfoCamara) {
        let l: Vec<String> = info.ordenes.iter().map(|o| format!("{o:04X}")).collect();
        let t = format!("{} {} por {por}, {} órdenes: {}", info.modelo, info.firmware, l.len(), l.join(" "));
        let mut d = cerrojo(&self.informadas);
        if d.insert(t.clone()) {
            self.ui.detalle(&t);
        }
    }

    /// Las Z de primera generación no enseñan la tarjeta a cualquiera. Se piden los datos y el
    /// principio de los últimos archivos y se mira qué contesta. El informe lo cuenta todo.
    /// Activar antes el modo aplicación no cambia nada (probado con una Z5 real).
    fn probar_lectura(&self, con: &mut Conexion, info: &InfoCamara) -> Res<bool> {
        let numeros = |d: &[u8]| -> Vec<u32> {
            d.get(4..).unwrap_or(&[]).chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
        };
        let mut tarjetas = Vec::new();
        for op in [TARJETAS, TARJETAS_ESTANDAR].into_iter().filter(|o| info.puede(*o)) {
            let (r, d) = con.orden(op, &[])?;
            self.ui.detalle(&format!("Prueba de lectura: tarjetas 0x{op:04X} -> 0x{r:04X} {:X?}", numeros(&d)));
            for t in numeros(&d) {
                if r == OK && t & 0xFFFF != 0 && !tarjetas.contains(&t) {
                    tarjetas.push(t);
                }
            }
        }
        let mut deja = false;
        for t in tarjetas.into_iter().take(3) {
            let (r, d) = con.orden(GET_OBJECT_HANDLES, &[t, 0, 0])?;
            let l = numeros(&d);
            self.ui.detalle(&format!("Prueba de lectura: tarjeta {t:X}, lista 0x{r:04X}, {} elementos", l.len()));
            deja |= r == OK && l.is_empty(); // tarjeta vacía: no hay nada que negar
            let mut vistos = 0;
            for h in l.iter().rev().take(12) {
                let (r1, d1) = con.orden(GET_OBJECT_INFO, &[*h])?;
                let a = Archivo::leer(&d1);
                if a.as_ref().is_some_and(|a| a.carpeta) {
                    continue; // las carpetas no tienen contenido que leer
                }
                let (r2, d2) = con.orden(GET_PARTIAL, &[*h, 0, 4096])?;
                let que = a.map(|a| a.ext()).unwrap_or_default();
                self.ui.detalle(&format!("Prueba de lectura: datos 0x{r1:04X} {que}, contenido 0x{r2:04X} ({} bytes)", d2.len()));
                deja |= r1 == OK && r2 == OK && !d2.is_empty();
                vistos += 1;
                if deja || vistos == 3 {
                    break;
                }
            }
        }
        Ok(deja)
    }

    fn visita_red(&self, a: &Anuncio, dentro: &mut bool) -> Res<Fin> {
        let guid = cerrojo(&self.ajustes).guid().ok_or(Error::Parar)?;
        let con = Conexion::abrir(a.dir, &guid, &self.nombre_pc, Duration::from_secs(20));
        if a.instancia.starts_with("ip ") {
            // Una cámara que nos rechaza también ha contestado
            self.ui.direccion(a.dir.ip(), matches!(con, Ok(_) | Err(Error::Rechazada(_))));
        }
        let mut con = con?;
        con.abrir_sesion()?;
        let info = InfoCamara::leer(&con.pedir(GET_DEVICE_INFO, &[])?)
            .ok_or_else(|| Error::Conexion("no se entiende qué cámara es".into()))?;
        self.contar_info("Wi-Fi", &info);

        // Mientras espera a emparejarse, la cámara solo ofrece unas pocas órdenes
        if info.puede(CODIGO_EMPAREJAR) && !info.puede(GET_OBJECT_HANDLES) {
            return self.emparejar(&mut con, &info);
        }
        if !info.puede(GET_OBJECT_HANDLES)
            || !info.puede(GET_PARTIAL)
            || (info.primera_generacion() && !info.puede(SIGUIENTE_ENVIO) && !self.probar_lectura(&mut con, &info)?)
        {
            self.ui.decir(&info.bonito(), "No he conseguido leer su tarjeta por Wi-Fi. Prueba con el cable USB.");
            self.ui.incompatible(&info.bonito());
            return Ok(Fin::Incompatible);
        }
        let id = info.id().unwrap_or_else(|| a.instancia.clone());
        let id = cerrojo(&self.ajustes).conocida(&id);
        cerrojo(&self.conocidas).insert(a.instancia.clone(), id.clone());
        if cerrojo(&self.por_cable).contains(&id) {
            return Ok(Fin::Cedida);
        }
        let recibe = info.primera_generacion() && info.puede(SIGUIENTE_ENVIO) && !self.probar_lectura(&mut con, &info)?;
        self.visita(Box::new(con), info, id, Some(a.dir.ip()), recibe, dentro)
    }

    fn visita(&self, con: Box<dyn Enlace>, info: InfoCamara, id: String, dir: Option<IpAddr>, recibe: bool, dentro: &mut bool) -> Res<Fin> {
        let cable = dir.is_none();
        if cerrojo(&self.ajustes).olvidada(&id) {
            return Ok(Fin::Olvidada);
        }
        // Por cable, darle unos segundos al Wi-Fi para que se despida
        let t = Instant::now();
        while !cerrojo(&self.en_uso).insert(id.clone()) {
            if !cable || t.elapsed() > Duration::from_secs(25) || self.parando() {
                return Ok(Fin::Repetida);
            }
            self.dormir(Duration::from_millis(200));
        }
        let _uso = EnUso(self, id.clone());
        *dentro = true;

        let (nombre, nueva) = {
            let mut aj = cerrojo(&self.ajustes);
            match aj.nombre_camara(&id) {
                Some(n) => (n, false),
                None => (aj.reservar_nombre(&id, &info.bonito()), true),
            }
        };
        self.ui.decir(&nombre, &format!("Conectada{}{}.", if cable { " por cable" } else { "" }, if info.firmware.is_empty() { String::new() } else { format!(", firmware {}", info.firmware) }));
        self.ui.conectada(&id, &nombre, dir);
        let avisados = cerrojo(&self.dicho).get(&id).cloned().unwrap_or_default();
        let mut v = Visita {
            m: self, con, id, nombre, app: false, puede_app: (info.puede(MODO_APLICACION) || info.primera_generacion()),
            app_por_prop: !info.puede(MODO_APLICACION), cable, recibe,
            ve_grabar: false, estado_visto: u32::MAX, estados_dichos: 0, op_tarjetas: if info.puede(TARJETAS) { TARJETAS } else { TARJETAS_ESTANDAR },
            puede_tamano: info.puede(TAMANO_REAL), a_trozos: info.puede(GET_PARTIAL),
            quejas: HashMap::new(), raws: Vec::new(), borrados: None,
            vistos: BTreeMap::new(), fallos: HashMap::new(), avisados,
            reglas: Reglas { copiar: true, fotos: true, videos: true, proxies: true, raw: false },
            cambios: 0, puede_mini: [MINIATURA_GRANDE, MINIATURA].map(|o| info.puede(o)),
            puede_espacio: info.puede(ESPACIO_TARJETA), datos: None, tamanos: HashMap::new(), mini: None, sin_medir: Vec::new(),
            revisando: false, por_revisar: Vec::new(), revisado: Default::default(), comparando: None, no_lee: None,
        };
        v.releer_ajustes();
        let r = if recibe { v.recibir(nueva) } else { v.atender(nueva) };
        cerrojo(&self.ajustes).poner_visto(&v.id);
        self.ui.fase(&v.id, &v.nombre, Fase::Fuera);
        r
    }

    fn emparejar(&self, con: &mut Conexion, info: &InfoCamara) -> Res<Fin> {
        let modelo = info.bonito();
        let mut cifras = None;
        for _ in 0..10 {
            let (r, d) = con.orden(CODIGO_EMPAREJAR, &[])?;
            let n = u32_en(&d, 0).unwrap_or(0) as usize;
            if r == OK && (1..=16).contains(&n) && d.len() >= 4 + n && d[4..4 + n].iter().all(|c| *c < 10) {
                cifras = Some(d[4..4 + n].iter().map(|c| c.to_string()).collect::<String>());
                break;
            }
            self.dormir(Duration::from_millis(250));
        }
        let cifras = cifras.ok_or_else(|| Error::Conexion("la cámara no da su código".into()))?;
        self.ui.decir(&modelo, "Quiere emparejarse con este PC.");
        if !self.ui.confirmar_codigo(&modelo, &cifras, &|| con.viva() && !self.parando()) {
            if !con.viva() {
                return Err(Error::Conexion("la cámara ha dejado de esperar".into()));
            }
            self.ui.decir(&modelo, "Emparejamiento cancelado.");
            return Ok(Fin::Cancelada);
        }
        cerrojo(&self.ajustes).recuperar(&info.modelo);
        con.pedir(CONFIRMAR_EMPAREJAR, &[OK as u32])?;
        self.ui.decir(&modelo, "Ahora acepta en la cámara (botón OK).");
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(120) && !self.parando() {
            let aviso = con.aviso(Duration::from_millis(300));
            if aviso == Some(AVISO_INFO_CAMBIADA) || !con.viva() {
                con.sin_despedida();
                self.ui.decir(&modelo, "Emparejada. Reinicia su Wi-Fi y vuelve en unos segundos.");
                self.dormir(Duration::from_secs(1));
                return Ok(Fin::Emparejada);
            }
        }
        Err(Error::Conexion("no se aceptó en la cámara".into()))
    }
}

/// Una sesión abierta con una cámara.
struct Visita<'a> {
    m: &'a Motor,
    con: Box<dyn Enlace + 'a>,
    /// Está por USB
    cable: bool,
    /// No deja leer la tarjeta: envía ella los archivos
    recibe: bool,
    id: String,
    nombre: String,
    /// La cámara ha aceptado el "modo aplicación": deja grabar aunque estemos conectados
    app: bool,
    puede_app: bool,
    /// El modo aplicación se pide escribiendo una propiedad, no con una orden
    app_por_prop: bool,
    /// Sabemos preguntarle si está grabando
    ve_grabar: bool,
    /// Lo último que dijo, para apuntar solo los cambios
    estado_visto: u32,
    estados_dichos: u32,
    op_tarjetas: u16,
    puede_tamano: bool,
    /// Deja leer un archivo por partes
    a_trozos: bool,
    /// Lo último que contestó cada tarjeta que no va, para no repetirlo en el informe
    quejas: HashMap<u32, u16>,
    raws: Vec<Raw>,
    /// Cuándo se miró si faltan copias en el PC
    borrados: Option<Instant>,
    /// Lo que hay en las tarjetas: (tarjeta, número) -> archivo
    vistos: BTreeMap<(u32, u32), Archivo>,
    /// Lecturas que no van: hasta cuándo dejarlas en paz
    fallos: HashMap<(u32, u32), Instant>,
    /// Archivos de los que ya hemos dicho que no se copian
    avisados: Vec<Archivo>,
    reglas: Reglas,
    /// Versión de los ajustes con la que trabajamos
    cambios: u32,
    puede_mini: [bool; 2],
    puede_espacio: bool,
    /// Cuándo se pidieron por última vez la batería y el espacio
    datos: Option<Instant>,
    /// Tamaño real de los archivos de más de 4 GB
    tamanos: HashMap<(u32, u32), u64>,
    /// Vídeos RAW de los que aún no se sabe el tamaño real
    sin_medir: Vec<(u32, u32)>,
    /// Archivo del que ya se ha pedido miniatura, y si es la buena
    mini: Option<((u32, u32), bool)>,
    /// Se está comprobando la tarjeta
    revisando: bool,
    /// Lo que falta por comprobar; el siguiente es el último
    por_revisar: Vec<Copia>,
    /// Cuántos bytes eran al empezar, cuántos se han leído y en cuánto tiempo
    revisado: (u64, u64, Duration),
    comparando: Option<Comparando>,
    /// Tarjeta que no ha dejado leer el último archivo: con los siguientes no se espera tanto
    no_lee: Option<u32>,
}

type Clave = (u32, u32);

/// Un archivo de la tarjeta y su copia en el PC.
struct Copia {
    /// El mismo archivo puede estar en las dos tarjetas
    fuentes: Vec<(Clave, Archivo)>,
    ruta: std::path::PathBuf,
    tam: u64,
}

struct Comparando {
    c: Copia,
    tam: u64,
    desde: u64,
    lector: Lector,
    fallando: Option<Instant>,
}

impl Visita<'_> {
    fn decir(&self, t: &str) {
        self.m.ui.decir(&self.nombre, t);
    }

    fn fase(&self, f: Fase) {
        self.m.ui.fase(&self.id, &self.nombre, f);
    }

    /// Devuelve si han cambiado desde la última vez.
    fn releer_ajustes(&mut self) -> bool {
        let v = self.m.cambios.load(Ordering::Acquire);
        let cambia = v != self.cambios;
        self.cambios = v;
        let aj = cerrojo(&self.m.ajustes);
        self.reglas = aj.reglas(&self.id);
        if let Some(n) = aj.nombre_camara(&self.id) {
            self.nombre = n;
        }
        cambia
    }

    /// Batería y espacio libre. Solo si alguien los va a ver, y sin insistir.
    fn mirar_datos(&mut self) -> Res<()> {
        if !self.m.ui.mirando() || self.datos.is_some_and(|t| t.elapsed() < Duration::from_secs(30)) {
            return Ok(());
        }
        self.datos = Some(Instant::now());
        let (r, d) = self.con.orden(GET_PROP, &[PROP_BATERIA])?;
        let mut sale = Datos {
            bateria: d.first().copied().filter(|b| r == OK && (1..=100).contains(b)),
            ..Default::default()
        };
        let mut tarjetas: Vec<u32> = self.vistos.keys().map(|k| k.0).collect();
        tarjetas.dedup();
        if self.puede_espacio {
            for t in &tarjetas {
                let (r, d) = self.con.orden(ESPACIO_TARJETA, &[*t])?;
                if let (OK, Some(b)) = (r, d.get(14..22)) {
                    sale.libres.push((*t, u64::from_le_bytes(b.try_into().unwrap())));
                }
            }
        }
        if tarjetas.len() > 1 {
            let raw = |(_, a): &(&(u32, u32), &Archivo)| matches!(&*a.ext(), "R3D" | "NEV");
            let mut solos: BTreeMap<u32, usize> = BTreeMap::new();
            for (k, a) in self.vistos.iter().filter(raw) {
                if !self.vistos.iter().filter(raw).any(|(k2, b)| k2.0 != k.0 && b.es_el_mismo(a)) {
                    *solos.entry(k.0).or_default() += 1;
                }
            }
            sale.sin_copia = solos.into_iter().next();
        }
        self.m.ui.datos(&self.id, sale);
        Ok(())
    }

    /// Enseña lo que se está copiando. Primero la miniatura de la cámara, que es pequeña;
    /// después la vista previa de la propia foto, que viene en su primer trozo.
    fn mirar_miniatura(&mut self, e: &EnCurso) -> Res<()> {
        let (k, a) = &e.p.fuentes[0];
        let hecho = self.mini.filter(|m| m.0 == *k).map(|m| m.1);
        if !self.m.ui.mirando() || hecho == Some(true) {
            return Ok(());
        }
        if e.parcial.escrito > 0 && e.p.tipo == Tipo::Foto {
            self.mini = Some((*k, true));
            if let Some(j) = crate::miniaturas::extraer(&e.parcial.ruta, &a.ext(), 480) {
                self.m.ui.miniatura(&self.id, Some(j));
                return Ok(());
            }
        }
        if hecho.is_none() {
            self.mini = Some((*k, e.p.tipo != Tipo::Foto));
            for (o, puede) in [MINIATURA_GRANDE, MINIATURA].into_iter().zip(self.puede_mini) {
                if !puede {
                    continue;
                }
                let (r, d) = self.con.orden(o, &[k.1])?;
                if r == OK && d.starts_with(&[0xFF, 0xD8]) {
                    self.m.ui.miniatura(&self.id, Some(crate::miniaturas::Jpeg { datos: d, giro: 1 }));
                    return Ok(());
                }
            }
            self.m.ui.miniatura(&self.id, None); // que no se quede la de otro archivo
        }
        Ok(())
    }

    /// Cuánto falta por copiar, contando el archivo actual.
    fn faltan(&self, cola: &[Pendiente], actual: Option<&EnCurso>) -> u64 {
        let total: u64 = cola.iter().map(|p| self.tam_de(&p.fuentes[0])).sum();
        total.saturating_sub(actual.map_or(0, |e| e.parcial.escrito))
    }

    fn tam_de(&self, (k, a): &((u32, u32), Archivo)) -> u64 {
        self.tamanos.get(k).copied().unwrap_or(a.tam32 as u64)
    }

    /// Compara la tarjeta con lo que ya conocíamos. Devuelve si algo ha cambiado.
    fn mirar_tarjetas(&mut self) -> Res<bool> {
        let lista = |d: &[u8]| -> Vec<u32> {
            let n = u32_en(d, 0).unwrap_or(0) as usize;
            d.get(4..).unwrap_or(&[]).chunks_exact(4).take(n)
                .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
        };
        let (r, d) = self.con.orden(self.op_tarjetas, &[])?;
        if r != OK {
            return Ok(false);
        }
        let (mut hay, mut en_duda) = (HashSet::new(), HashSet::new());
        for t in lista(&d).into_iter().filter(|t| t & 0xFFFF != 0 && *t != u32::MAX) {
            let (r, d) = self.con.orden(GET_OBJECT_HANDLES, &[t, 0, 0])?;
            if r == OK {
                self.quejas.remove(&t);
                hay.extend(lista(&d).into_iter().map(|h| (t, h)));
            } else {
                if self.quejas.insert(t, r) != Some(r) {
                    self.m.ui.detalle(&format!("Tarjeta 0x{t:X}: respuesta 0x{r:04X}"));
                }
                // Si solo está ocupada, lo que conocíamos sigue ahí
                if !matches!(r, TARJETA_NO_VALIDA | TARJETA_NO_DISPONIBLE) {
                    en_duda.insert(t);
                }
            }
        }
        let antes = self.vistos.len();
        self.vistos.retain(|k, _| hay.contains(k) || en_duda.contains(&k.0));
        let mut cambia = self.vistos.len() != antes;
        let nuevos: Vec<_> = hay
            .into_iter()
            .filter(|k| self.vistos.get(k).is_none_or(|a| a.tam32 == 0 && !a.carpeta))
            .collect();
        if nuevos.len() > 500 {
            self.decir(&format!("Leyendo la lista de {} archivos...", nuevos.len()));
        }
        for k in nuevos {
            if self.m.parando() {
                return Err(Error::Parar);
            }
            let (r, d) = self.con.orden(GET_OBJECT_INFO, &[k.1])?;
            if let (OK, Some(a)) = (r, Archivo::leer(&d)) {
                cambia |= self.vistos.get(&k) != Some(&a);
                self.vistos.insert(k, a);
            }
        }
        Ok(cambia)
    }

    /// Lo que falta por copiar, ya ordenado: fotos, proxies y vídeos; lo más antiguo antes.
    fn pendientes(&mut self) -> Vec<Pendiente> {
        let reglas = self.reglas;
        let mut raws: Vec<(Raw, Archivo, (u32, u32))> = Vec::new();
        let mut parientes: HashMap<String, Vec<&Archivo>> = HashMap::new();
        for a in self.vistos.values().filter(|a| !a.carpeta) {
            parientes.entry(a.raiz()).or_default().push(a);
        }
        let mut cola: Vec<Pendiente> = Vec::new();
        let mut donde: HashMap<(&str, u32), Vec<usize>> = HashMap::new();
        let mut avisar = Vec::new();
        let aj = cerrojo(&self.m.ajustes);
        let reg = cerrojo(&self.m.registro);
        for (k, a) in self.vistos.iter().filter(|(_, a)| !a.carpeta && a.tam32 != 0) {
            let tipo = clasificar(a, &parientes[&a.raiz()]);
            let pedido = tipo == Tipo::Raw && aj.pedido(&self.id, a);
            if tipo == Tipo::Raw && !raws.iter().any(|r| r.1.es_el_mismo(a)) {
                let copiado = reg.donde(&self.id, a).is_some() && !reg.borrado(&self.id, a);
                let estado = match (pedido, copiado) {
                    (true, _) => EstadoRaw::Pedido,
                    (_, true) => EstadoRaw::Copiado,
                    _ => EstadoRaw::EnTarjeta,
                };
                raws.push((Raw { nombre: a.nombre.clone(), fecha: a.fecha.clone(), tam: a.tam32 as u64, estado }, a.clone(), *k));
            }
            if !reglas.copiar && !pedido {
                continue;
            }
            if matches!(tipo, Tipo::Foto if !reglas.fotos)
                || matches!(tipo, Tipo::Proxy if !reglas.proxies)
                || matches!(tipo, Tipo::Video if !reglas.videos)
            {
                continue;
            }
            if tipo == Tipo::Otro || (tipo == Tipo::Raw && !reglas.raw && !pedido) {
                if !self.avisados.iter().chain(&avisar).any(|x| x.es_el_mismo(a)) {
                    avisar.push(a.clone());
                }
                continue;
            }
            if !pedido && reg.hecho(&self.id, a) {
                continue;
            }
            let iguales = donde.entry((&a.nombre, a.tam32)).or_default();
            if let Some(i) = iguales.iter().find(|i| cola[**i].fuentes[0].1.es_el_mismo(a)) {
                cola[*i].fuentes.push((*k, a.clone()));
            } else {
                iguales.push(cola.len());
                cola.push(Pendiente { tipo, fuentes: vec![(*k, a.clone())] });
            }
        }
        drop(reg);
        drop(aj);
        raws.sort_by(|a, b| b.1.fecha.cmp(&a.1.fecha));
        self.raws = raws.into_iter().map(|(mut r, _, k)| {
            r.tam = self.tamanos.get(&k).copied().unwrap_or(r.tam);
            if r.tam == u32::MAX as u64 {
                self.sin_medir.push(k);
            }
            r
        }).collect();
        // Quitar las tarjetas de las que no se deja leer
        cola.retain_mut(|p| {
            let quien = p.fuentes[0].1.clone();
            p.fuentes.retain(|(k, _)| self.fallos.get(k).is_none_or(|t| Instant::now() >= *t));
            if p.fuentes.is_empty() && !self.avisados.iter().any(|x| x.es_el_mismo(&quien)) {
                self.m.ui.decir(&self.nombre, &format!(
                    "La cámara no deja leer {}. Lo volveré a intentar dentro de un rato.", quien.nombre));
                self.avisados.push(quien);
            }
            !p.fuentes.is_empty()
        });
        cola.sort_by(|a, b| {
            (a.tipo, &a.fuentes[0].1.fecha, &a.fuentes[0].1.nombre)
                .cmp(&(b.tipo, &b.fuentes[0].1.fecha, &b.fuentes[0].1.nombre))
        });
        match avisar.len() {
            0 => {}
            1..=3 => avisar.iter().for_each(|a| {
                self.decir(&format!("{} se queda en la tarjeta, no se copia.", a.nombre))
            }),
            n => self.decir(&format!("{n} archivos se quedan en la tarjeta (vídeos RAW y otros).")),
        }
        if !avisar.is_empty() {
            cerrojo(&self.m.dicho).entry(self.id.clone()).or_default().extend(avisar.iter().cloned());
        }
        self.avisados.extend(avisar);
        cola
    }

    /// Pregunta el tamaño de los RAW de más de 4 GB y enseña la lista si ha cambiado.
    fn medir_raws(&mut self) -> Res<()> {
        let faltan = std::mem::take(&mut self.sin_medir);
        if self.puede_tamano && !faltan.is_empty() {
            for k in faltan {
                let (r, d) = self.con.orden(TAMANO_REAL, &[k.1])?;
                if let (OK, Some(b), Some(a)) = (r, d.get(..8), self.vistos.get(&k)) {
                    let t = u64::from_le_bytes(b.try_into().unwrap());
                    self.tamanos.insert(k, t);
                    self.raws.iter_mut().filter(|r| r.nombre == a.nombre && r.fecha == a.fecha).for_each(|r| r.tam = t);
                }
            }
        }
        self.m.ui.raws(&self.id, self.raws.clone());
        Ok(())
    }

    /// Lo que se copió, sigue en la cámara y ya no está en el PC. De los RAW no se pregunta:
    /// vuelven a salir en su lista.
    fn faltan_en_el_pc(&self) -> Vec<Archivo> {
        let reg = cerrojo(&self.m.registro);
        let mut l: Vec<Archivo> = Vec::new();
        for a in self.vistos.values().filter(|a| !a.carpeta && !matches!(&*a.ext(), "R3D" | "NEV")) {
            if reg.borrado(&self.id, a) && !l.iter().any(|x| x.es_el_mismo(a)) {
                l.push(a.clone());
            }
        }
        l
    }

    fn contestar_borrados(&mut self) -> Res<bool> {
        let Some(si) = cerrojo(&self.m.otra_vez).remove(&self.id) else { return Ok(false) };
        let l = self.faltan_en_el_pc();
        let mut reg = cerrojo(&self.m.registro);
        if si {
            reg.olvidar(&self.id, &l)
        } else {
            // Apuntarlos sin sitio: no se copian ni se vuelve a preguntar por ellos
            reg.apuntar(&self.id, &l.iter().map(|a| (a, None)).collect::<Vec<_>>())
        }
        .map_err(|e| Error::Disco(e.to_string()))?;
        drop(reg);
        self.borrados = Some(Instant::now());
        self.m.ui.borrados(&self.id, &self.nombre, 0);
        self.decir(&format!("{} que ya no estaban en el PC: {}.", l.len(), if si { "los copio otra vez" } else { "los dejo" }));
        Ok(true)
    }

    fn pedir_modo_aplicacion(&mut self) -> Res<()> {
        if self.puede_app && !self.app {
            let r = if self.app_por_prop {
                self.con.poner_prop(PROP_MODO_APLICACION, &[1])?
            } else {
                self.con.sin_datos(MODO_APLICACION, &[1])?
            };
            self.app = r == OK;
            if !self.app || self.cable {
                self.m.ui.detalle(&format!("Modo aplicación: respuesta 0x{r:04X}"));
            }
        }
        Ok(())
    }

    /// Si la cámara ya estaba grabando al conectar, rechaza el modo aplicación y esconde
    /// las tarjetas. Hay que esperar: seguir así te impediría volver a grabar.
    fn esperar_a_que_este_lista(&mut self) -> Res<()> {
        let (inicio, mut dicho) = (Instant::now(), false);
        loop {
            self.pedir_modo_aplicacion()?;
            if self.app || !self.puede_app || self.cable {
                // Por cable la tarjeta se lee igual: si dice que no, se sigue sin él
                self.puede_app &= self.app;
                return Ok(());
            }
            if inicio.elapsed() > PACIENCIA {
                let (r, d) = self.con.orden(self.op_tarjetas, &[])?;
                if r == OK && u32_en(&d, 0).unwrap_or(0) > 0 {
                    self.decir("OJO: quizá no te deje grabar vídeo mientras esté conectada.");
                    return Ok(());
                }
            }
            if !dicho {
                dicho = true;
                self.fase(Fase::Ocupada);
                self.decir("Está ocupada, seguramente grabando. Espero a que termines.");
            }
            self.con.aviso(MIRAR_GRABACION);
            if self.m.parando() {
                return Err(Error::Parar);
            }
            if !self.con.viva() {
                return Err(Error::Conexion("la cámara ha cerrado la conexión".into()));
            }
        }
    }

    /// Para las que no dejan leer la tarjeta por Wi-Fi: se le pide el siguiente archivo que tenga
    /// marcado para enviar y se copia. Pedir otro es decirle que el anterior llegó bien, así que
    /// solo se pide con el anterior ya guardado.
    fn recibir(&mut self, nueva: bool) -> Res<Fin> {
        if nueva {
            cerrojo(&self.m.ajustes).recordar_camara(&self.id, &self.nombre)
                .map_err(|e| Error::Disco(e.to_string()))?;
        }
        self.m.ui.recibe(&self.id);
        self.decir("No deja leer la tarjeta por Wi-Fi: recibo las fotos que envíe ella.");
        self.puede_mini = [false; 2]; // mientras envía, no preguntarle por nada más
        let (mut copiados, mut negativas, mut dicho) = (0u32, 0u32, None);
        // Cuántas van en esta tanda, la última, y si de momento las manda todas seguidas
        let (mut van, mut ultima, mut seguidas) = (0usize, None::<u32>, true);
        self.fase(Fase::AlDia);
        loop {
            if let Some(f) = self.hay_que_irse()? {
                return Ok(f);
            }
            if !self.reglas.copiar {
                self.con.aviso(Duration::from_millis(500));
                continue;
            }
            let (m, id, nombre) = (self.m, self.id.clone(), self.nombre.clone());
            let desde = Instant::now();
            let r = self.con.siguiente(&mut |aviso| {
                if let Some(v) = aviso.filter(|v| *v != AVISO_PROPIEDAD) {
                    m.ui.detalle(&format!("Aviso 0x{v:04X}"));
                }
                // Entre foto y foto contesta enseguida. Si tarda, es que no hay más.
                if desde.elapsed() > Duration::from_secs(2) {
                    m.ui.fase(&id, &nombre, Fase::AlDia);
                    (van, ultima, seguidas) = (0, None, true);
                    if copiados > 0 {
                        let s = if copiados == 1 { "" } else { "s" };
                        m.ui.decir(&nombre, &format!("Todo al día: {copiados} archivo{s} copiado{s}."));
                        copiados = 0;
                    }
                }
                !m.parando() && !cerrojo(&m.ajustes).olvidada(&id) && !cerrojo(&m.por_cable).contains(&id)
            })?;
            let Some((r, d)) = r else {
                self.m.ui.detalle("Dejo de esperar envíos. Si la cámara no vuelve a conectarse, apaga y enciende su Wi-Fi.");
                return self.hay_que_irse().map(|f| f.unwrap_or(Fin::Parado));
            };
            if r != OK {
                if dicho.replace(r) != Some(r) {
                    self.m.ui.detalle(&format!("Pedir el siguiente envío: respuesta 0x{r:04X}"));
                }
                negativas += 1;
                if negativas < 6 {
                    self.m.dormir(Duration::from_secs(2));
                    continue;
                }
                self.decir("Tampoco me deja recibir lo que envía. Prueba con el cable USB.");
                self.m.ui.incompatible(&self.nombre);
                return Ok(Fin::Incompatible);
            }
            negativas = 0;
            self.m.ui.detalle(&format!("Envío: {} bytes, empieza por {:02X?}", d.len(), &d[..d.len().min(8)]));
            let (num, a) = crate::modelo::leer_envio(&d)
                .ok_or_else(|| Error::Conexion("no se entiende qué quiere enviar la cámara".into()))?;
            van += 1;
            let sitio = self.sitio(num, ultima.replace(num))?;
            seguidas &= sitio.is_some_and(|s| s.0 == 0);
            // Con la primera aún no se sabe si vienen todas las siguientes o solo esta
            let total = match sitio {
                Some((_, 0)) => van,
                Some((_, n)) if seguidas && van > 1 => van + n,
                _ => 0,
            };
            copiados += self.recibir_uno(num, a, van, total)? as u32;
        }
    }

    /// Dónde cae este archivo en la lista de su tarjeta. None si no se puede saber.
    fn sitio(&mut self, num: u32, antes: Option<u32>) -> Res<Option<(usize, usize)>> {
        let lista = |d: &[u8]| -> Vec<u32> {
            d.get(4..).unwrap_or(&[]).chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
        };
        let (r, d) = self.con.orden(self.op_tarjetas, &[])?;
        for t in lista(&d).into_iter().filter(|t| r == OK && t & 0xFFFF != 0) {
            let (r, d) = self.con.orden(GET_OBJECT_HANDLES, &[t, 0, 0])?;
            let l = lista(&d);
            if r == OK && l.contains(&num) {
                return Ok(crate::modelo::sitio_en_la_cola(&l, antes, num));
            }
        }
        Ok(None)
    }

    /// Lo que puede acabar con la visita, y de paso los ajustes que hayan cambiado.
    fn hay_que_irse(&mut self) -> Res<Option<Fin>> {
        if self.m.parando() {
            return Err(Error::Parar);
        }
        if !self.con.viva() {
            return Err(Error::Conexion("la cámara ha cerrado la conexión".into()));
        }
        if self.m.cambios.load(Ordering::Acquire) != self.cambios {
            self.releer_ajustes();
        }
        if cerrojo(&self.m.ajustes).olvidada(&self.id) {
            return Ok(Some(Fin::Parado));
        }
        if cerrojo(&self.m.por_cable).contains(&self.id) {
            self.decir("Está también por cable: dejo el Wi-Fi.");
            return Ok(Some(Fin::Cedida));
        }
        Ok(None)
    }

    /// Copia el archivo que la cámara está enviando. Devuelve si era nuevo.
    fn recibir_uno(&mut self, num: u32, avisado: Archivo, cual: usize, total: usize) -> Res<bool> {
        let (r, d) = self.con.orden(GET_OBJECT_INFO, &[num])?;
        let a = Archivo::leer(&d).filter(|_| r == OK).unwrap_or_else(|| {
            self.m.ui.detalle(&format!("{}: datos 0x{r:04X}, uso los del envío", avisado.nombre));
            avisado
        });
        // La cámara lo envía aunque ya esté: hay que recibirlo para que pase al siguiente
        let ya = {
            let reg = cerrojo(&self.m.registro);
            reg.hecho(&self.id, &a) && !reg.borrado(&self.id, &a)
        };
        let p = Pendiente { tipo: clasificar(&a, &[&a]), fuentes: vec![((0, num), a)] };
        let mut e = self.empezar(p)?.ok_or_else(|| Error::Conexion("la cámara envía un archivo vacío".into()))?;
        let (mut saliendo, mut sin_sitio) = (None, false);
        loop {
            // Cortarla a medias puede dejarla sin Wi-Fi: al salir, se le deja acabar
            if self.m.parando() && saliendo.get_or_insert_with(Instant::now).elapsed() > ULTIMA_FOTO {
                return Err(Error::Parar);
            }
            if !self.con.viva() {
                return Err(Error::Conexion("la cámara ha cerrado la conexión".into()));
            }
            let faltan = e.tam - e.parcial.escrito;
            if !self.m.almacen.hay_sitio(faltan) {
                if self.m.parando() {
                    return Err(Error::Parar);
                }
                if !std::mem::replace(&mut sin_sitio, true) {
                    self.decir("No queda sitio en el disco. Sigo cuando liberes espacio.");
                }
                self.fase(Fase::SinSitio { faltan });
                self.con.aviso(Duration::from_secs(2));
                continue;
            }
            self.mirar_miniatura(&e)?;
            match self.trozo(&mut e) {
                Ok(true) => break,
                Ok(false) => e.fallando = None,
                Err(Error::Respuesta(o, r)) => {
                    let desde = *e.fallando.get_or_insert_with(|| {
                        self.m.ui.detalle(&format!("{}: la orden 0x{o:04X} devolvió 0x{r:04X}", e.p.fuentes[0].1.nombre));
                        Instant::now()
                    });
                    if r == CANCELADA || desde.elapsed() > PACIENCIA {
                        return Err(Error::Conexion(format!("la cámara ha interrumpido el envío de {}. Vuelvo a conectar y sigo", e.p.fuentes[0].1.nombre)));
                    }
                    self.con.aviso(Duration::from_millis(500));
                }
                Err(x) => return Err(x),
            }
            let vel = e.vel();
            // De las siguientes no se sabe el tamaño: se cuenta con que sean como esta
            let quedan = e.tam - e.parcial.escrito + e.tam * total.saturating_sub(cual) as u64;
            self.fase(Fase::Copiando {
                cual,
                total,
                hecho: (e.parcial.escrito as f64 / e.tam as f64) as f32,
                segundos: (quedan as f64 / 1e6 / vel.max(0.05)) as u64,
                vel,
            });
        }
        if ya {
            self.decir(&format!("{} ya estaba en el PC: no la repito.", e.p.fuentes[0].1.nombre));
            e.parcial.tirar();
            return Ok(false);
        }
        if !self.terminar(e)? {
            return Err(Error::Conexion("el archivo cambió mientras llegaba".into()));
        }
        Ok(true)
    }

    fn atender(&mut self, nueva: bool) -> Res<Fin> {
        self.fase(Fase::Preparando);
        self.esperar_a_que_este_lista()?;
        if self.cable {
            // Si no conoce la pregunta, no se le vuelve a hacer
            self.ve_grabar = self.con.orden(GET_PROP, &[PROP_ESTADO_GRABACION])?.0 == OK;
            let (r, d) = self.con.orden(GET_PROP, &[PROP_VELOCIDAD_USB])?;
            self.m.ui.detalle(&format!("Velocidad USB según la cámara: 0x{r:04X} {d:?}"));
        }
        self.mirar_tarjetas()?;
        let mut cola = self.pendientes();
        self.medir_raws()?;
        self.mirar_datos()?;
        if nueva {
            let fijo = self.m.copiar_todo.or_else(|| cerrojo(&self.m.ajustes).nuevas());
            let todo = cola.is_empty() || fijo.unwrap_or_else(|| {
                let sigue = || self.con.viva() && !self.m.parando();
                self.m.ui.copiar_lo_que_hay(&self.nombre, cola.len(), self.faltan(&cola, None), &sigue)
            });
            if self.m.parando() {
                return Err(Error::Parar);
            }
            if !self.con.viva() {
                // Sin contestar: se volverá a preguntar cuando vuelva
                return Err(Error::Conexion("la cámara ha cerrado la conexión".into()));
            }
            if !todo {
                // También los que hoy no se copian: si luego se activan, que no lleguen los viejos
                let ya: Vec<_> = self.vistos.values().filter(|a| !a.carpeta).map(|a| (a, None)).collect();
                cerrojo(&self.m.registro).apuntar(&self.id, &ya)
                    .map_err(|e| Error::Disco(e.to_string()))?;
                cola.clear();
            }
            cerrojo(&self.m.ajustes).recordar_camara(&self.id, &self.nombre)
                .map_err(|e| Error::Disco(e.to_string()))?;
        }
        match cola.len() {
            0 => self.decir("Todo al día. Esperando fotos nuevas."),
            1 => self.decir("1 archivo por copiar."),
            n => self.decir(&format!("{n} archivos por copiar.")),
        }

        let mut actual: Option<EnCurso> = None;
        let mut proxima = Instant::now() + MIRAR_TARJETA;
        let mut mirado = Instant::now() - MIRAR_GRABACION;
        let (mut grabando, mut cambios, mut copiados, mut sin_sitio) = (false, false, 0u32, false);
        let mut aviso: Option<u16> = None;
        self.revisando = cerrojo(&self.m.revisiones).contains_key(&self.id);
        self.mirar_si_comprobar();
        if cola.is_empty() && !self.revisando {
            self.fase(Fase::AlDia);
        }
        loop {
            if self.m.parando() {
                return Err(Error::Parar);
            }
            // Avisos de la cámara
            while let Some(v) = aviso.take().or_else(|| self.con.aviso(Duration::ZERO)) {
                if v != AVISO_PROPIEDAD {
                    self.m.ui.detalle(&format!("Aviso 0x{v:04X}"));
                }
                match v {
                    AVISO_ARCHIVO_NUEVO => proxima = Instant::now(),
                    AVISO_TARJETA_PUESTA | AVISO_TARJETA_QUITADA => {
                        // Con otra tarjeta, los mismos números pueden ser otros archivos
                        self.vistos.clear();
                        self.tamanos.clear();
                        self.mini = None;
                        self.fallos.clear();
                        self.por_revisar.clear();
                        self.comparando = None;
                        if !self.revisando {
                            self.m.ui.revision(&self.id, None); // era de la otra tarjeta
                        }
                        actual = None;
                        cola.clear();
                        proxima = Instant::now();
                    }
                    _ => {}
                }
            }
            if !self.con.viva() {
                return Err(Error::Conexion("la cámara ha cerrado la conexión".into()));
            }
            // Mientras graba no se le pide nada
            if (self.app || self.ve_grabar) && mirado.elapsed() >= MIRAR_GRABACION {
                mirado = Instant::now();
                let estado = self.con.estado_grabacion()?;
                if estado != self.estado_visto && self.estados_dichos < 60 {
                    self.estados_dichos += 1;
                    self.m.ui.detalle(&format!("Estado de grabación: 0x{estado:X}"));
                }
                self.estado_visto = estado;
                if estado & BIT_GRABANDO != 0 {
                    if !grabando {
                        grabando = true;
                        self.decir("Grabando: no copio nada hasta que termines.");
                        self.fase(Fase::Grabando);
                        if let Some(e) = &mut actual {
                            e.parcial.asegurar()?;
                        }
                    }
                    mirado -= MIRAR_GRABACION; // volver a mirar en la siguiente vuelta
                    aviso = self.con.aviso(Duration::from_secs(1));
                    continue;
                }
                if grabando {
                    grabando = false;
                    proxima = Instant::now();
                    self.decir("Grabación terminada.");
                    if cola.is_empty() {
                        self.fase(Fase::AlDia);
                    }
                }
            }
            if Instant::now() >= proxima {
                self.pedir_modo_aplicacion()?;
                cambios |= self.mirar_tarjetas()?;
                proxima = Instant::now() + MIRAR_TARJETA;
            }
            self.mirar_datos()?;
            if !self.cable && cerrojo(&self.m.por_cable).contains(&self.id) {
                self.decir("Está también por cable: dejo el Wi-Fi.");
                return Ok(Fin::Cedida);
            }
            let hace = self.borrados.map(|t| t.elapsed());
            let contestado = cerrojo(&self.m.otra_vez).contains_key(&self.id);
            if !contestado && hace.is_none_or(|t| t > MIRAR_BORRADOS && self.m.ui.mirando()) {
                self.borrados = Some(Instant::now());
                let n = self.faltan_en_el_pc().len();
                self.m.ui.borrados(&self.id, &self.nombre, n);
            }
            if self.m.cambios.load(Ordering::Acquire) != self.cambios {
                cambios |= self.releer_ajustes();
                if cerrojo(&self.m.ajustes).olvidada(&self.id) {
                    return Ok(Fin::Parado);
                }
                cambios |= self.contestar_borrados()?;
                if self.mirar_si_comprobar() && cola.is_empty() && !grabando {
                    self.fase(Fase::AlDia);
                }
            }
            let ahora = Instant::now();
            let n = self.fallos.len();
            self.fallos.retain(|_, t| ahora < *t);
            cambios |= self.fallos.len() != n; // ya toca volver a probarlos
            if cambios {
                cambios = false;
                cola = self.pendientes();
                self.medir_raws()?;
                // De los de más de 4 GB la lista no dice el tamaño: hay que preguntarlo
                for p in &cola {
                    let (k, a) = &p.fuentes[0];
                    if a.tam32 == u32::MAX && self.puede_tamano && !self.tamanos.contains_key(k) {
                        let (r, d) = self.con.orden(TAMANO_REAL, &[k.1])?;
                        if let (OK, Some(b)) = (r, d.get(..8)) {
                            self.tamanos.insert(*k, u64::from_le_bytes(b.try_into().unwrap()));
                        }
                    }
                }
                if cola.is_empty() && !grabando && !self.revisando {
                    self.fase(Fase::AlDia);
                }
            }

            let Some(mejor) = cola.first() else {
                actual = None;
                if copiados > 0 {
                    let s = if copiados == 1 { "" } else { "s" };
                    self.decir(&format!("Todo al día: {copiados} archivo{s} copiado{s}."));
                    copiados = 0;
                }
                // Comprobar es lo último: si llega algo nuevo, se copia antes
                if self.revisando {
                    if self.revisar()? {
                        aviso = self.con.aviso(Duration::from_millis(500));
                    }
                    continue;
                }
                let espera = proxima.saturating_duration_since(Instant::now()).min(MIRAR_GRABACION);
                aviso = self.con.aviso(espera.max(Duration::from_millis(20)));
                continue;
            };
            // ¿Seguir con lo que estábamos o cambiar a algo más urgente?
            let seguir = actual.as_ref().is_some_and(|e| {
                mejor.tipo >= e.p.tipo
                    && cola.iter().any(|p| p.fuentes[0].1 == e.p.fuentes[0].1 && p.fuentes[0].0 == e.p.fuentes[0].0)
            });
            if !seguir {
                let mejor = mejor.clone();
                if let Some(e) = actual.take() {
                    self.decir(&format!("Dejo {} a medias y sigo luego: primero {}.",
                        e.p.fuentes[0].1.nombre, mejor.fuentes[0].1.nombre));
                }
                match self.empezar(mejor)? {
                    Some(e) => actual = Some(e),
                    None => cambios = true,
                }
                continue;
            }
            let e = actual.as_mut().unwrap();
            if !self.m.almacen.hay_sitio(e.tam - e.parcial.escrito) {
                if !sin_sitio {
                    sin_sitio = true;
                    self.decir("No queda sitio en el disco. Sigo cuando liberes espacio.");
                }
                let faltan = self.faltan(&cola, Some(e));
                self.fase(Fase::SinSitio { faltan });
                aviso = self.con.aviso(Duration::from_secs(5));
                continue;
            }
            sin_sitio = false;
            let mut e = actual.take().unwrap();
            self.mirar_miniatura(&e)?;
            let r = self.trozo(&mut e);
            let (vel, total) = (e.vel(), copiados as usize + cola.len());
            self.fase(Fase::Copiando {
                cual: (copiados as usize + 1).min(total),
                total,
                hecho: (e.parcial.escrito as f64 / e.tam.max(1) as f64) as f32,
                segundos: (self.faltan(&cola, Some(&e)) as f64 / 1e6 / vel.max(0.05)) as u64,
                vel,
            });
            let e = actual.insert(e);
            match r {
                Ok(false) => e.fallando = None,
                Ok(true) => {
                    if self.terminar(actual.take().unwrap())? {
                        copiados += 1;
                    }
                    cambios = true;
                }
                Err(Error::Respuesta(o, r)) => {
                    let (k, a) = &e.p.fuentes[0];
                    let desde = *e.fallando.get_or_insert_with(|| {
                        self.m.ui.detalle(&format!("{}: la orden 0x{o:04X} devolvió 0x{r:04X}", a.nombre));
                        Instant::now()
                    });
                    proxima = Instant::now(); // quizá ya no está en la tarjeta
                    if desde.elapsed() < PACIENCIA {
                        aviso = self.con.aviso(Duration::from_millis(500));
                        continue;
                    }
                    self.fallos.insert(*k, Instant::now() + DESCANSO);
                    let e = actual.take().unwrap();
                    if e.p.fuentes.len() > 1 {
                        e.parcial.tirar(); // no mezclar trozos de dos tarjetas
                    }
                    cambios = true;
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Mira si han pedido comprobar la tarjeta o dejarlo. Devuelve si se acaba de dejar.
    fn mirar_si_comprobar(&mut self) -> bool {
        let pedido = {
            let mut c = cerrojo(&self.m.comprobar);
            c.remove(&self.id).or_else(|| c.remove("*"))
        };
        match pedido {
            Some(true) if !self.revisando => {
                cerrojo(&self.m.revisiones).insert(self.id.clone(), Revision::default());
                self.revisando = true;
                self.decir("Compruebo la tarjeta: la comparo entera con las copias del PC.");
            }
            Some(false) => {
                cerrojo(&self.m.revisiones).remove(&self.id);
                self.m.ui.revision(&self.id, None);
                self.por_revisar.clear();
                self.comparando = None;
                if std::mem::take(&mut self.revisando) {
                    self.decir("Dejo de comprobar la tarjeta.");
                    return true;
                }
            }
            _ => {}
        }
        if self.revisando {
            self.m.ui.revision(&self.id, Some(Revisando::EnMarcha));
        }
        false
    }

    /// Los archivos de la tarjeta, juntando los que están en las dos, y dónde está su copia.
    fn con_su_copia(&self) -> Vec<(Vec<(Clave, Archivo)>, Option<std::path::PathBuf>)> {
        let mut l: Vec<(Vec<(Clave, Archivo)>, Option<std::path::PathBuf>)> = Vec::new();
        let mut donde: HashMap<(&str, u32), Vec<usize>> = HashMap::new();
        let reg = cerrojo(&self.m.registro);
        for (k, a) in self.vistos.iter().filter(|(_, a)| !a.carpeta && a.tam32 != 0) {
            let iguales = donde.entry((&a.nombre, a.tam32)).or_default();
            if let Some(i) = iguales.iter().find(|i| l[**i].0[0].1.es_el_mismo(a)) {
                l[*i].0.push((*k, a.clone()));
            } else {
                iguales.push(l.len());
                l.push((vec![(*k, a.clone())], reg.donde(&self.id, a).filter(|r| r.is_file()).map(Into::into)));
            }
        }
        l
    }

    /// Avanza un poco la comprobación. Devuelve true si conviene esperar antes de seguir.
    fn revisar(&mut self) -> Res<bool> {
        let Some(mut x) = self.comparando.take() else {
            if self.por_revisar.is_empty() {
                // También al acabar: puede haber llegado algo nuevo mientras tanto
                let todo = self.con_su_copia();
                let revs = cerrojo(&self.m.revisiones);
                let Some(rev) = revs.get(&self.id) else { return Ok(false) };
                self.por_revisar = todo.into_iter().filter(|(f, _)| rev.de(&f[0].1).is_none()).filter_map(|(fuentes, ruta)| {
                    let (k, a) = &fuentes[0];
                    let tam = self.tamanos.get(k).copied().unwrap_or(a.tam32 as u64);
                    Some(Copia { ruta: ruta?, tam, fuentes })
                }).collect();
                drop(revs);
                if self.por_revisar.is_empty() {
                    self.acabar_revision();
                    return Ok(false);
                }
                self.por_revisar.sort_by(|a, b| b.fuentes[0].1.fecha.cmp(&a.fuentes[0].1.fecha));
                self.revisado = (self.por_revisar.iter().map(|c| c.tam).sum(), 0, Duration::ZERO);
            }
            let c = self.por_revisar.pop().unwrap();
            self.comparando = self.abrir_copia(c)?;
            return Ok(false);
        };
        let t = Instant::now();
        let quedan = x.tam - x.desde;
        let k = x.c.fuentes[0].0;
        let (mut iguales, mut leido, mut disco) = (true, 0, None);
        let r = {
            let mut mirar = |d: &[u8]| {
                leido += d.len() as u64;
                iguales &= leido <= quedan;
                if iguales {
                    match x.lector.igual(d) {
                        Ok(si) => iguales = si,
                        Err(e) => disco = Some(e),
                    }
                }
                Ok(())
            };
            if self.a_trozos {
                let n = quedan.min(if self.cable { TROZO_CABLE } else { TROZO } as u64) as u32;
                self.con.leer(k.1, x.desde, n, x.tam).and_then(|d| mirar(&d))
            } else {
                self.con.entero(k.1, &mut mirar)
            }
        };
        x.desde += leido;
        self.revisado.1 += leido;
        self.revisado.2 += t.elapsed();
        if let Some(e) = disco {
            self.m.ui.detalle(&format!("{}: no se puede leer la copia ({e})", x.c.ruta.display()));
            self.revisado_uno(&x.c, Resultado::SinLeer);
            return Ok(false);
        }
        match r {
            Ok(()) => {}
            Err(Error::Respuesta(o, r)) => {
                if !self.vistos.contains_key(&k) {
                    return Ok(false); // lo acaban de borrar en la cámara
                }
                let desde = *x.fallando.get_or_insert_with(|| {
                    self.m.ui.detalle(&format!("{}: la orden 0x{o:04X} devolvió 0x{r:04X}", x.c.fuentes[0].1.nombre));
                    Instant::now()
                });
                let espera = if self.no_lee == Some(k.0) { Duration::from_secs(1) } else { PACIENCIA };
                if desde.elapsed() < espera && self.a_trozos {
                    self.comparando = Some(x);
                    return Ok(true);
                }
                self.no_lee = Some(k.0);
                self.otra_fuente(x.c, Resultado::SinLeer);
                return Ok(false);
            }
            Err(e) => return Err(e),
        }
        x.fallando = None;
        self.no_lee = self.no_lee.filter(|t| *t != k.0);
        if !iguales || !self.a_trozos && x.desde != x.tam {
            self.otra_fuente(x.c, Resultado::Distinto);
        } else if x.desde == x.tam {
            self.revisado_uno(&x.c, Resultado::Igual);
        } else {
            self.comparando = Some(x);
        }
        let faltan = self.por_revisar.iter().map(|c| c.tam).sum::<u64>() + self.comparando.as_ref().map_or(0, |x| x.tam - x.desde);
        let vel = self.revisado.1 as f64 / self.revisado.2.as_secs_f64().max(0.001);
        self.fase(Fase::Comprobando {
            hecho: (1.0 - faltan as f64 / self.revisado.0.max(1) as f64).clamp(0.0, 1.0) as f32,
            segundos: (faltan as f64 / vel.max(5e4)) as u64,
        });
        Ok(false)
    }

    fn abrir_copia(&mut self, c: Copia) -> Res<Option<Comparando>> {
        let (k, a) = &c.fuentes[0];
        let (r, d) = if self.puede_tamano { self.con.orden(TAMANO_REAL, &[k.1])? } else { (0, Vec::new()) };
        let tam = match (r, d.get(..8)) {
            (OK, Some(b)) => u64::from_le_bytes(b.try_into().unwrap()),
            _ if a.tam32 != u32::MAX => a.tam32 as u64,
            _ => 0,
        };
        if tam == 0 {
            self.otra_fuente(c, Resultado::SinLeer);
            return Ok(None);
        }
        // Si no mide lo mismo, no hace falta leerlo
        match std::fs::metadata(&c.ruta).and_then(|m| Ok((m.len(), Lector::abrir(&c.ruta)?))) {
            Ok((n, lector)) if n == tam => return Ok(Some(Comparando { c, tam, desde: 0, lector, fallando: None })),
            Ok(_) => self.revisado_uno(&c, Resultado::Distinto),
            Err(e) => {
                self.m.ui.detalle(&format!("{}: no se puede leer la copia ({e})", c.ruta.display()));
                self.revisado_uno(&c, Resultado::SinLeer);
            }
        }
        Ok(None)
    }

    /// No ha ido bien con esta tarjeta. Si el archivo está también en la otra, vale con esa.
    fn otra_fuente(&mut self, mut c: Copia, r: Resultado) {
        if c.fuentes.len() > 1 {
            c.fuentes.remove(0);
            self.por_revisar.push(c);
        } else {
            self.revisado_uno(&c, r);
        }
    }

    fn revisado_uno(&mut self, c: &Copia, r: Resultado) {
        let (_, a) = &c.fuentes[0];
        match r {
            Resultado::Igual => {}
            Resultado::Distinto => self.decir(&format!("OJO: {} no es igual en la tarjeta y en el PC ({}).", a.nombre, c.ruta.display())),
            Resultado::SinLeer => self.decir(&format!("OJO: {} no se ha podido comprobar.", a.nombre)),
        }
        if let Some(rev) = cerrojo(&self.m.revisiones).get_mut(&self.id) {
            rev.apuntar(a, r);
        }
    }

    fn acabar_revision(&mut self) {
        self.revisando = false;
        let Some(rev) = cerrojo(&self.m.revisiones).remove(&self.id) else { return };
        let raws: HashSet<&str> = self.raws.iter().map(|r| &*r.nombre).collect();
        let mut s = Resumen { hora: chrono::Local::now().format("%H:%M").to_string(), ..Default::default() };
        for (f, ruta) in self.con_su_copia() {
            let a = &f[0].1;
            match (ruta, rev.de(a)) {
                (Some(_), Some(Resultado::Igual)) => s.iguales += 1,
                (Some(_), Some(Resultado::Distinto)) => s.distintos.push(a.nombre.clone()),
                (Some(_), _) => s.sin_leer.push(a.nombre.clone()),
                (None, _) => {
                    self.m.ui.detalle(&format!("{} está en la tarjeta y no en el PC", a.nombre));
                    *(if raws.contains(&*a.nombre) { &mut s.raws_fuera } else { &mut s.otros_fuera }) += 1;
                }
            }
        }
        self.decir(&format!("Tarjeta comprobada: {} iguales, {} distintos, {} sin poder leer, {} que no están en el PC.",
            s.iguales, s.distintos.len(), s.sin_leer.len(), s.fuera()));
        self.m.ui.revision(&self.id, Some(Revisando::Fin(s)));
        self.fase(Fase::AlDia);
    }

    fn empezar(&mut self, p: Pendiente) -> Res<Option<EnCurso>> {
        let (k, a) = &p.fuentes[0];
        let (r, d) = if self.puede_tamano { self.con.orden(TAMANO_REAL, &[k.1])? } else { (0, Vec::new()) };
        let tam = match (r, d.get(..8)) {
            (OK, Some(b)) => u64::from_le_bytes(b.try_into().unwrap()),
            _ if a.tam32 != u32::MAX => a.tam32 as u64,
            _ => 0,
        };
        if tam == 0 {
            self.fallos.insert(*k, Instant::now() + DESCANSO);
            return Ok(None);
        }
        let mut parcial = self.m.almacen.empezar(&self.id, a, tam)?;
        if !self.a_trozos {
            parcial.vaciar()?; // esta cámara solo da archivos enteros
        }
        if parcial.escrito > 0 {
            self.decir(&format!("Sigo con {} desde el {} %.", a.nombre, parcial.escrito * 100 / tam));
        }
        Ok(Some(EnCurso { p, parcial, tam, leido: 0, tardado: Duration::ZERO, fallando: None }))
    }

    /// Copia un trozo. Devuelve true si el archivo ya está entero.
    fn trozo(&mut self, e: &mut EnCurso) -> Res<bool> {
        let faltan = e.tam - e.parcial.escrito;
        if faltan > 0 && !self.a_trozos {
            let (t, k) = (Instant::now(), e.p.fuentes[0].0);
            let r = self.con.entero(k.1, &mut |d| {
                if e.parcial.escrito + d.len() as u64 > e.tam {
                    return Err(Error::Respuesta(GET_OBJECT, OK));
                }
                e.parcial.escribir(d)?;
                e.leido += d.len() as u64;
                Ok(())
            });
            e.tardado += t.elapsed();
            if r.is_err() || e.parcial.escrito != e.tam {
                // No se puede seguir por la mitad: la próxima vez, desde el principio
                e.parcial.vaciar()?;
                r?;
                return Err(Error::Respuesta(GET_OBJECT, OK));
            }
        } else if faltan > 0 {
            let t = Instant::now();
            let n = faltan.min(if self.cable { TROZO_CABLE } else { TROZO } as u64) as u32;
            let d = self.con.leer(e.p.fuentes[0].0 .1, e.parcial.escrito, n, e.tam)?;
            e.parcial.escribir(&d)?;
            e.leido += d.len() as u64;
            e.tardado += t.elapsed();
            self.m.ui.progreso(&self.nombre, &e.p.fuentes[0].1.nombre, e.parcial.escrito, e.tam, e.vel());
        }
        Ok(e.parcial.escrito == e.tam)
    }

    fn terminar(&mut self, e: EnCurso) -> Res<bool> {
        let (k, a) = &e.p.fuentes[0];
        // Que no haya cambiado mientras se copiaba. Las que envían dejan de contestar por un
        // archivo en cuanto lo han dado entero: a esas no se les pregunta.
        let t = Instant::now();
        let (r, d) = loop {
            if self.recibe {
                break (0, Vec::new());
            }
            let r = self.con.orden(GET_OBJECT_INFO, &[k.1])?;
            if r.0 == OK || t.elapsed() > PACIENCIA || self.m.parando() {
                break r;
            }
            self.m.dormir(Duration::from_millis(500));
        };
        // Si no contesta (por ejemplo, porque lo acabas de borrar), la copia está entera: vale.
        if r == OK && Archivo::leer(&d).as_ref() != Some(a) {
            self.decir(&format!("{} cambió mientras se copiaba: lo repito.", a.nombre));
            self.vistos.remove(k);
            e.parcial.tirar();
            return Ok(false);
        }
        let vel = e.vel();
        let orden = {
            let aj = cerrojo(&self.m.ajustes);
            let en = aj.texto("idioma").as_deref() == Some("en");
            Orden {
                por_camara: aj.texto("orden").as_deref() == Some("camara"),
                fotos: if en { "Photos" } else { "Fotos" },
                video: if en { "Video" } else { "Vídeo" },
            }
        };
        let (ruta, bien) = self.m.almacen.terminar(e.parcial, &self.nombre, a, e.p.tipo, &orden)?;
        cerrojo(&self.m.registro).apuntar(&self.id, &[(a, Some(&ruta))])
            .map_err(|e| Error::Disco(e.to_string()))?;
        if e.p.tipo == Tipo::Raw {
            let mut aj = cerrojo(&self.m.ajustes);
            for (_, a) in &e.p.fuentes {
                aj.pedir(&self.id, &a.nombre, &a.fecha, false);
            }
        }
        let donde = ruta.strip_prefix(&self.m.almacen.raiz).unwrap_or(&ruta).display().to_string();
        self.decir(&format!("Copiado {} ({}, {vel:.1} MB/s) en {donde}", a.nombre, tamano(e.tam)));
        if !bien {
            self.decir(&format!("OJO: {} no parece correcto por dentro. Compruébalo.", a.nombre));
        }
        self.m.ui.copiado(&self.id);
        Ok(true)
    }
}

impl EnCurso {
    fn vel(&self) -> f64 {
        self.leido as f64 / self.tardado.as_secs_f64().max(0.001) / 1e6
    }
}
