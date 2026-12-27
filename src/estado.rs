//! Lo que sabe la app en cada momento. El motor lo escribe y el panel lo lee; así el motor
//! nunca espera a la ventana, salvo cuando pregunta algo.

use crate::miniaturas::Jpeg;
use crate::motor::{cerrojo, Datos, Fase, Interfaz, Raw};
use crate::revision::Revisando;
use chrono::Local;
use std::fs::File;
use std::io::Write;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

pub struct Camara {
    pub id: String,
    pub nombre: String,
    pub dir: Option<IpAddr>,
    pub fase: Fase,
    pub datos: Datos,
    /// Vídeos RAW que hay en sus tarjetas, lo más nuevo primero
    pub raws: Vec<Raw>,
    /// No deja leer la tarjeta: envía ella lo que se marque
    pub recibe: bool,
    /// Si se está comprobando su tarjeta, o cómo salió
    pub revision: Option<Revisando>,
    /// Archivos copiados desde la última vez que estuvo al día
    tanda: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Que {
    /// Ya copiados, siguen en la cámara y faltan en el PC. El motor no espera por esta.
    Borrados { id: String, camara: String, n: usize },
    Codigo { modelo: String, codigo: String },
    Primera { camara: String, n: usize, bytes: u64 },
}

pub struct Pregunta {
    pub num: u32,
    pub que: Que,
    respuesta: Option<bool>,
}

/// Cosas que merecen un aviso de Windows.
#[derive(Clone, Debug, PartialEq)]
pub enum Aviso {
    Terminado { camara: String, n: usize },
    /// Acabada la comprobación de la tarjeta, y si todo está bien
    Comprobada { camara: String, bien: bool },
    SinSitio,
    Pregunta,
    Borrados(usize),
    Incompatible(String),
}

#[derive(Default)]
pub struct Estado {
    pub camaras: Vec<Camara>,
    pub preguntas: Vec<Pregunta>,
    siguiente: u32,
    /// Lo que se está copiando, y un número que cambia con cada imagen
    pub mini: Option<Jpeg>,
    pub mini_num: u32,
    /// Sube cada vez que se conecta una cámara
    pub conexiones: u32,
    /// Sube con cada archivo copiado
    pub copias: u32,
    pub avisos: Vec<Aviso>,
    /// Cámaras que no aceptan este PC. El nombre va vacío si no la conocemos.
    pub no_acepta: Option<(String, Instant)>,
    pub incompatible: Option<(String, Instant)>,
    /// Dirección escrita a mano y si ha contestado
    pub direccion: Option<(IpAddr, Option<bool>)>,
    /// Se ha dicho que el código es el mismo; falta aceptar en la cámara
    pub emparejando: Option<(String, Instant)>,
    /// Si hay una versión nueva y cómo va
    pub novedad: crate::actualizar::Novedad,
    /// No se puede guardar en la carpeta elegida
    pub sin_carpeta: Option<String>,
}

/// Lo más importante que está pasando, para resumirlo en una frase y en el icono.
#[derive(Clone, Debug, PartialEq)]
pub enum Situacion {
    SinSitio { faltan: u64 },
    /// `total` es 0 si no se sabe
    Copiando { camara: String, cual: usize, total: usize, hecho: f32, segundos: u64 },
    Grabando(String),
    Ocupada(String),
    Comprobando { camara: String, hecho: f32, segundos: u64 },
    Preparando(String),
    Emparejando(String),
    SinCarpeta(String),
    NoAcepta(String),
    Incompatible(String),
    AlDia,
    Esperando,
}

impl Estado {
    pub fn conectadas(&self) -> impl Iterator<Item = &Camara> {
        self.camaras.iter().filter(|c| c.fase != Fase::Fuera)
    }

    /// ¿Hay una pregunta que tiene parada a una cámara?
    pub fn urge(&self) -> bool {
        self.preguntas.iter().any(|p| !matches!(p.que, Que::Borrados { .. }))
    }

    pub fn situacion(&self) -> Situacion {
        if let Some(c) = &self.sin_carpeta {
            return Situacion::SinCarpeta(c.clone());
        }
        let faltan: Option<u64> = self.camaras.iter()
            .filter_map(|c| if let Fase::SinSitio { faltan } = c.fase { Some(faltan) } else { None })
            .reduce(|a, b| a + b);
        if let Some(faltan) = faltan {
            return Situacion::SinSitio { faltan };
        }
        // Varias copiando a la vez cuentan como una sola tanda
        let (mut varias, mut suma) = (0, (0, 0, 0f32, 0));
        let (mut quien, mut sin_total) = (String::new(), false);
        for c in &self.camaras {
            if let Fase::Copiando { cual, total, hecho, segundos, .. } = c.fase {
                varias += 1;
                sin_total |= total == 0;
                suma = (suma.0 + cual, suma.1 + total, if varias == 1 { hecho } else { suma.2 }, segundos.max(suma.3));
                quien = c.nombre.clone();
            }
        }
        if varias > 0 {
            let (cual, total, hecho, segundos) = suma;
            let total = if sin_total { 0 } else { total };
            let camara = if varias == 1 { quien } else { String::new() };
            return Situacion::Copiando { camara, cual, total, hecho, segundos };
        }
        let en = |f: Fase| self.camaras.iter().find(|c| c.fase == f).map(|c| c.nombre.clone());
        if let Some(n) = en(Fase::Grabando) {
            return Situacion::Grabando(n);
        }
        if let Some(n) = en(Fase::Ocupada) {
            return Situacion::Ocupada(n);
        }
        if let Some((camara, hecho, segundos)) = self.camaras.iter().find_map(|c| match c.fase {
            Fase::Comprobando { hecho, segundos } => Some((c.nombre.clone(), hecho, segundos)),
            _ => None,
        }) {
            return Situacion::Comprobando { camara, hecho, segundos };
        }
        if let Some(n) = en(Fase::Preparando) {
            return Situacion::Preparando(n);
        }
        if let Some((n, _)) = self.emparejando.as_ref().filter(|x| x.1.elapsed() < Duration::from_secs(130)) {
            return Situacion::Emparejando(n.clone());
        }
        if en(Fase::AlDia).is_some() {
            return Situacion::AlDia;
        }
        match &self.no_acepta {
            Some((n, t)) if !n.is_empty() && t.elapsed() < Duration::from_secs(90) => Situacion::NoAcepta(n.clone()),
            _ => match &self.incompatible {
                Some((n, t)) if t.elapsed() < Duration::from_secs(600) => Situacion::Incompatible(n.clone()),
                _ => Situacion::Esperando,
            },
        }
    }
}

struct Informe {
    f: Option<File>,
    ruta: PathBuf,
    escrito: usize,
}

/// El informe nunca crece sin límite: al llegar aquí se guarda el anterior y se empieza otro.
const MAX_INFORME: usize = 2_000_000;

pub struct Central {
    pub estado: Mutex<Estado>,
    contestada: Condvar,
    pub mirando: AtomicBool,
    informe: Mutex<Informe>,
    /// Avisa a la ventana de que hay algo nuevo. No puede bloquear.
    despertar: Box<dyn Fn() + Send + Sync>,
}

impl Central {
    pub fn nueva(informe: &Path, despertar: Box<dyn Fn() + Send + Sync>) -> Self {
        let c = Self {
            estado: Default::default(),
            contestada: Condvar::new(),
            mirando: AtomicBool::new(false),
            informe: Mutex::new(Informe { f: None, ruta: informe.into(), escrito: MAX_INFORME }),
            despertar,
        };
        c.apuntar(&format!("betterWTU {}", env!("CARGO_PKG_VERSION")));
        c
    }

    pub fn ruta_informe(&self) -> PathBuf {
        cerrojo(&self.informe).ruta.clone()
    }

    pub fn apuntar(&self, t: &str) {
        let mut i = cerrojo(&self.informe);
        if i.escrito >= MAX_INFORME {
            i.f = None;
            let _ = std::fs::rename(&i.ruta, i.ruta.with_file_name("informe_anterior.txt"));
            i.f = File::create(&i.ruta).ok();
            i.escrito = 0;
        }
        let l = format!("{}  {t}\r\n", Local::now().format("%d/%m %H:%M:%S"));
        i.escrito += l.len();
        if let Some(f) = &mut i.f {
            let _ = f.write_all(l.as_bytes());
        }
    }

    pub fn cambiar<R>(&self, f: impl FnOnce(&mut Estado) -> R) -> R {
        let r = f(&mut cerrojo(&self.estado));
        (self.despertar)();
        r
    }

    fn preguntar(&self, que: Que, sigue: &dyn Fn() -> bool) -> Option<bool> {
        let num = self.cambiar(|e| {
            e.siguiente += 1;
            let num = e.siguiente;
            e.preguntas.push(Pregunta { num, que, respuesta: None });
            e.avisos.push(Aviso::Pregunta);
            num
        });
        let mut e = cerrojo(&self.estado);
        let r = loop {
            let r = e.preguntas.iter().find(|p| p.num == num).and_then(|p| p.respuesta);
            if r.is_some() || !sigue() {
                break r;
            }
            e = self.contestada.wait_timeout(e, Duration::from_millis(300)).unwrap_or_else(|x| x.into_inner()).0;
        };
        e.preguntas.retain(|p| p.num != num);
        drop(e);
        (self.despertar)();
        r
    }

    pub fn quitar_borrados(&self, id: &str) {
        self.cambiar(|e| e.preguntas.retain(|p| !matches!(&p.que, Que::Borrados { id: i, .. } if i == id)));
    }

    pub fn contestar(&self, num: u32, si: bool) {
        self.cambiar(|e| {
            if let Some(p) = e.preguntas.iter_mut().find(|p| p.num == num) {
                p.respuesta = Some(si);
            }
        });
        self.contestada.notify_all();
    }
}

impl Interfaz for Central {
    fn decir(&self, camara: &str, texto: &str) {
        self.apuntar(&if camara.is_empty() { texto.to_string() } else { format!("[{camara}] {texto}") });
    }
    fn detalle(&self, texto: &str) {
        self.apuntar(&format!("    {texto}"));
    }
    fn progreso(&self, _: &str, _: &str, _: u64, _: u64, _: f64) {}

    fn confirmar_codigo(&self, modelo: &str, codigo: &str, sigue: &dyn Fn() -> bool) -> bool {
        let q = Que::Codigo { modelo: modelo.into(), codigo: codigo.into() };
        let si = self.preguntar(q, sigue).unwrap_or(false);
        if si {
            self.cambiar(|e| e.emparejando = Some((modelo.into(), Instant::now())));
        }
        si
    }
    fn copiar_lo_que_hay(&self, camara: &str, n: usize, bytes: u64, sigue: &dyn Fn() -> bool) -> bool {
        self.preguntar(Que::Primera { camara: camara.into(), n, bytes }, sigue).unwrap_or(false)
    }

    fn raws(&self, id: &str, l: Vec<Raw>) {
        let mut e = cerrojo(&self.estado);
        let Some(c) = e.camaras.iter_mut().find(|c| c.id == id && c.raws != l) else { return };
        c.raws = l;
        drop(e);
        (self.despertar)();
    }
    fn revision(&self, id: &str, r: Option<Revisando>) {
        self.cambiar(|e| {
            let Some(c) = e.camaras.iter_mut().find(|c| c.id == id) else { return };
            if let Some(Revisando::Fin(s)) = &r {
                e.avisos.push(Aviso::Comprobada { camara: c.nombre.clone(), bien: s.perfecto() });
            }
            c.revision = r;
        });
    }
    fn borrados(&self, id: &str, camara: &str, n: usize) {
        let mut e = cerrojo(&self.estado);
        let hay = e.preguntas.iter_mut().find_map(|p| match &mut p.que {
            Que::Borrados { id: i, n, .. } if i == id => Some(n),
            _ => None,
        });
        match hay {
            Some(antes) if *antes == n => return,
            Some(antes) if n > 0 => *antes = n,
            Some(_) => {
                drop(e);
                return self.quitar_borrados(id);
            }
            None if n == 0 => return,
            None => {
                e.siguiente += 1;
                let num = e.siguiente;
                e.preguntas.push(Pregunta { num, que: Que::Borrados { id: id.into(), camara: camara.into(), n }, respuesta: None });
                e.avisos.push(Aviso::Borrados(n));
            }
        }
        drop(e);
        (self.despertar)();
    }

    fn conectada(&self, id: &str, camara: &str, dir: Option<IpAddr>) {
        self.cambiar(|e| {
            e.incompatible = None;
            e.conexiones += 1;
            e.no_acepta = None;
            e.emparejando = None;
            e.direccion = None;
            // Una comprobación a medias sigue; el resultado de una anterior ya no vale
            let revision = e.camaras.iter().find(|c| c.id == id).and_then(|c| c.revision.clone()).filter(|r| *r == Revisando::EnMarcha);
            e.camaras.retain(|c| c.id != id);
            e.camaras.push(Camara {
                id: id.into(), nombre: camara.into(), dir, fase: Fase::Preparando, datos: Datos::default(), raws: Vec::new(), recibe: false, revision, tanda: 0,
            });
        });
    }
    fn fase(&self, id: &str, camara: &str, f: Fase) {
        if f == Fase::Fuera {
            self.quitar_borrados(id);
        }
        let mut e = cerrojo(&self.estado);
        let mut aviso = None;
        if let Some(c) = e.camaras.iter_mut().find(|c| c.id == id) {
            if c.fase == f && c.nombre == camara {
                return;
            }
            c.nombre = camara.into();
            let antes = std::mem::replace(&mut c.fase, f);
            aviso = match (antes, &c.fase) {
                (_, Fase::AlDia) => {
                    let n = std::mem::take(&mut c.tanda);
                    (n > 0).then(|| Aviso::Terminado { camara: c.nombre.clone(), n })
                }
                (a, Fase::SinSitio { .. }) if !matches!(a, Fase::SinSitio { .. }) => Some(Aviso::SinSitio),
                _ => None,
            };
        }
        e.avisos.extend(aviso);
        if !e.camaras.iter().any(|c| matches!(c.fase, Fase::Copiando { .. } | Fase::Grabando | Fase::SinSitio { .. })) {
            e.mini = None;
        }
        drop(e);
        (self.despertar)();
    }
    fn copiado(&self, id: &str) {
        self.cambiar(|e| {
            e.copias += 1;
            e.camaras.iter_mut().filter(|c| c.id == id).for_each(|c| c.tanda += 1);
        });
    }
    fn mirando(&self) -> bool {
        self.mirando.load(Ordering::Relaxed)
    }
    fn miniatura(&self, _: &str, j: Option<Jpeg>) {
        self.cambiar(|e| {
            e.mini = j;
            e.mini_num += 1;
        });
    }
    fn datos(&self, id: &str, d: Datos) {
        self.cambiar(|e| {
            if let Some(c) = e.camaras.iter_mut().find(|c| c.id == id) {
                c.datos = d;
            }
        });
    }
    fn no_acepta(&self, camara: &str) {
        self.cambiar(|e| e.no_acepta = Some((camara.into(), Instant::now())));
    }
    fn incompatible(&self, modelo: &str) {
        self.cambiar(|e| {
            e.incompatible = Some((modelo.into(), Instant::now()));
            e.emparejando = None;
            e.avisos.push(Aviso::Incompatible(modelo.into()));
        });
    }
    fn recibe(&self, id: &str) {
        self.cambiar(|e| e.camaras.iter_mut().filter(|c| c.id == id).for_each(|c| c.recibe = true));
    }
    fn direccion(&self, dir: IpAddr, bien: bool) {
        self.cambiar(|e| {
            if e.direccion.is_some_and(|d| d.0 == dir) {
                e.direccion = Some((dir, Some(bien)));
            }
        });
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::sync::Arc;

    fn central() -> Arc<Central> {
        let r = std::env::temp_dir().join(format!("inf_{}_{:?}.txt", std::process::id(), std::thread::current().id()));
        Arc::new(Central::nueva(&r, Box::new(|| {})))
    }

    #[test]
    fn preguntas() {
        let c = central();
        let d = c.clone();
        let h = std::thread::spawn(move || d.confirmar_codigo("ZR", "1652", &|| true));
        while cerrojo(&c.estado).preguntas.is_empty() {
            std::thread::sleep(Duration::from_millis(2));
        }
        c.contestar(1, true);
        assert!(h.join().unwrap() && cerrojo(&c.estado).preguntas.is_empty());
        // Si la cámara se va, no se queda la pregunta puesta
        assert!(!c.copiar_lo_que_hay("ZR", 3, 9, &|| false));
        assert!(cerrojo(&c.estado).preguntas.is_empty());
    }

    #[test]
    fn borrados_no_frena_ni_se_repite() {
        let c = central();
        c.conectada("a", "ZR", None);
        for n in [3, 3, 5] {
            c.borrados("a", "ZR", n);
        }
        let e = cerrojo(&c.estado);
        assert!(e.preguntas.len() == 1 && !e.urge() && e.avisos == [Aviso::Borrados(3)]);
        assert_eq!(e.preguntas[0].que, Que::Borrados { id: "a".into(), camara: "ZR".into(), n: 5 });
        drop(e);
        c.fase("a", "ZR", Fase::Fuera);
        assert!(cerrojo(&c.estado).preguntas.is_empty());
    }

    #[test]
    fn que_es_lo_mas_importante() {
        let c = central();
        let ip = Some(IpAddr::from([10, 0, 0, 1]));
        assert_eq!(cerrojo(&c.estado).situacion(), Situacion::Esperando);
        c.conectada("a", "ZR", ip);
        c.conectada("b", "Z8", ip);
        c.fase("a", "ZR", Fase::Grabando);
        assert_eq!(cerrojo(&c.estado).situacion(), Situacion::Grabando("ZR".into()));
        let f = |cual, segundos| Fase::Copiando { cual, total: 5, hecho: 0.5, segundos, vel: 13.0 };
        c.fase("b", "Z8", f(2, 9));
        assert!(matches!(cerrojo(&c.estado).situacion(), Situacion::Copiando { cual: 2, total: 5, .. }));
        c.fase("a", "ZR", f(1, 30));
        assert!(matches!(cerrojo(&c.estado).situacion(), Situacion::Copiando { cual: 3, total: 10, segundos: 30, .. }));
        // Si de una no se sabe el total, del conjunto tampoco
        c.fase("a", "ZR", Fase::Copiando { cual: 1, total: 0, hecho: 0.5, segundos: 30, vel: 13.0 });
        assert!(matches!(cerrojo(&c.estado).situacion(), Situacion::Copiando { cual: 3, total: 0, .. }));
        c.fase("a", "ZR", Fase::SinSitio { faltan: 7 });
        assert_eq!(cerrojo(&c.estado).situacion(), Situacion::SinSitio { faltan: 7 });
        c.fase("a", "ZR", Fase::Fuera);
        for _ in 0..5 {
            c.copiado("b");
        }
        c.fase("b", "Z8", Fase::AlDia);
        let e = cerrojo(&c.estado);
        assert_eq!(e.situacion(), Situacion::AlDia);
        assert_eq!(e.avisos, [Aviso::SinSitio, Aviso::Terminado { camara: "Z8".into(), n: 5 }]);
    }
}
