//! Lo que hace la app por dentro, sin ventana: arrancar el motor, volver a arrancarlo al
//! cambiar de carpeta y aplicar los ajustes.

use crate::actualizar::{self, Fallo, Novedad, Origen};
use crate::almacen::Almacen;
use crate::estado::Central;
use crate::mdns::Anuncio;
use crate::motor::{cerrojo, Motor};
use crate::panel::Accion;
use crate::registro::{Ajustes, Registro};
use serde_json::json;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub struct App {
    pub central: Arc<Central>,
    pub ajustes: Arc<Mutex<Ajustes>>,
    pub registro: Arc<Mutex<Registro>>,
    motor: Mutex<Option<Arc<Motor>>>,
    salir: AtomicBool,
    hilo: Mutex<Option<JoinHandle<()>>>,
    fijas: Mutex<Vec<Anuncio>>,
    /// Donde se deja el instalador de la versión nueva
    descarga: PathBuf,
    pub origen: Mutex<Origen>,
}

pub fn carpeta_normal() -> PathBuf {
    dirs::picture_dir().or_else(dirs::home_dir).unwrap_or_default().join("Nikon")
}

/// El acceso por USB de este sistema. De momento, solo Windows.
pub fn cables_de_verdad() -> Option<Arc<dyn crate::ptp::Cables>> {
    #[cfg(windows)]
    return Some(Arc::new(crate::unidades::ConUnidades(crate::usb::Usb)));
    #[cfg(not(windows))]
    None
}

fn a_mano(ip: IpAddr) -> Anuncio {
    let dir = SocketAddr::new(ip, crate::ptp::PUERTO);
    Anuncio { instancia: format!("ip {dir}"), dir, empareja: false }
}

impl From<Fallo> for Novedad {
    fn from(f: Fallo) -> Self {
        match f {
            Fallo::SinRespuesta => Novedad::SinRespuesta,
            Fallo::NoCoincide => Novedad::NoCoincide,
            Fallo::NoInstalada => Novedad::NoInstalada,
        }
    }
}

impl App {
    /// `junto` es la carpeta del programa: si allí están los datos del motor de consola, se
    /// aprovechan para no volver a emparejar ni a copiar lo mismo.
    pub fn abrir(datos: &Path, junto: &Path, fijas: Vec<IpAddr>, despertar: Box<dyn Fn() + Send + Sync>) -> std::io::Result<Arc<Self>> {
        std::fs::create_dir_all(datos)?;
        let viejo = junto.join("datos_motor");
        if !datos.join("ajustes.json").exists() && viejo.join("ajustes.json").exists() {
            // Los ajustes al final: si se corta, la próxima vez se repite
            for n in ["copiados.jsonl", "ajustes.json"] {
                if viejo.join(n).exists() {
                    std::fs::copy(viejo.join(n), datos.join(n))?;
                }
            }
        }
        // El instalador de la última actualización ya no hace falta, pero puede estar aún cerrándose
        let sobra = datos.join("actualizacion.exe");
        if sobra.exists() {
            std::thread::spawn(move || {
                for _ in 0..20 {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    if std::fs::remove_file(&sobra).is_ok() {
                        break;
                    }
                }
            });
        }
        let ajustes = Ajustes::abrir(&datos.join("ajustes.json"), &[])?;
        let mut dirs: Vec<Anuncio> = fijas.into_iter().map(a_mano).collect();
        dirs.extend(ajustes.lista("direcciones").iter().filter_map(|t| t.parse().ok()).map(a_mano));
        Ok(Arc::new(Self {
            central: Arc::new(Central::nueva(&datos.join("informe.txt"), despertar)),
            ajustes: Arc::new(Mutex::new(ajustes)),
            registro: Arc::new(Mutex::new(Registro::abrir(&datos.join("copiados.jsonl"))?)),
            motor: Mutex::new(None),
            salir: AtomicBool::new(false),
            hilo: Mutex::new(None),
            fijas: Mutex::new(dirs),
            descarga: datos.join("actualizacion.exe"),
            origen: Default::default(),
        }))
    }

    pub fn carpeta(&self) -> PathBuf {
        cerrojo(&self.ajustes).texto("carpeta").map_or_else(carpeta_normal, PathBuf::from)
    }

    pub fn arrancar(self: &Arc<Self>) {
        let yo = self.clone();
        *cerrojo(&self.hilo) = Some(std::thread::spawn(move || {
            while !yo.salir.load(Ordering::Relaxed) {
                let carpeta = yo.carpeta();
                let almacen = match Almacen::abrir(carpeta.clone()) {
                    Ok(a) => a,
                    Err(e) => {
                        let t = carpeta.display().to_string();
                        if yo.central.cambiar(|x| x.sin_carpeta.replace(t)).is_none() {
                            yo.central.apuntar(&format!("No se puede usar {}: {e}", carpeta.display()));
                        }
                        let t = Instant::now();
                        while t.elapsed() < Duration::from_secs(3) && !yo.salir.load(Ordering::Relaxed) && yo.carpeta() == carpeta {
                            std::thread::sleep(Duration::from_millis(100));
                        }
                        continue;
                    }
                };
                yo.central.cambiar(|e| e.sin_carpeta = None);
                yo.central.apuntar(&format!("Guardo en {}", carpeta.display()));
                let m = Arc::new(Motor {
                    ui: yo.central.clone(),
                    almacen,
                    registro: yo.registro.clone(),
                    ajustes: yo.ajustes.clone(),
                    parar: Default::default(),
                    nombre_pc: "betterWTU".into(),
                    copiar_todo: None,
                    fijas: Mutex::new(cerrojo(&yo.fijas).clone()),
                    buscar_ya: Default::default(),
                    cambios: Default::default(),
                    conocidas: Default::default(),
                    en_uso: Default::default(),
                    dicho: Default::default(),
                    informadas: Default::default(),
                    cables: cables_de_verdad(),
                    mirar_cables: Default::default(),
                    por_cable: Default::default(),
                    otra_vez: Default::default(),
                    comprobar: Default::default(),
                    revisiones: Default::default(),
                    timbre: Default::default(),
                });
                *cerrojo(&yo.motor) = Some(m.clone());
                // Por si han pedido salir o cambiar de carpeta mientras se preparaba
                if yo.salir.load(Ordering::Relaxed) || yo.carpeta() != carpeta {
                    continue;
                }
                m.funcionar();
                if yo.carpeta() != carpeta {
                    m.almacen.tirar_a_medias();
                }
            }
            yo.central.apuntar("Cerrado.");
        }));
    }

    fn con_motor(&self, f: impl FnOnce(&Motor)) {
        if let Some(m) = &*cerrojo(&self.motor) {
            f(m);
        }
    }

    /// Los ajustes han cambiado: que cada cámara los vuelva a leer.
    fn avisar_cambios(&self) {
        self.con_motor(|m| {
            m.cambios.fetch_add(1, Ordering::Release);
        });
    }

    pub fn cambiar_carpeta(&self, r: &Path) -> std::io::Result<()> {
        // Comprobar que se puede escribir antes de darla por buena
        std::fs::create_dir_all(r)?;
        let p = r.join(".betterwtu_prueba");
        std::fs::write(&p, b"x")?;
        let _ = std::fs::remove_file(p);
        if r != self.carpeta() {
            cerrojo(&self.ajustes).poner("carpeta", json!(r.to_string_lossy()));
            self.con_motor(|m| m.parar.store(true, Ordering::Relaxed));
        }
        Ok(())
    }

    /// Hace lo que pide el panel. false si le toca a la ventana.
    pub fn hacer(&self, a: &Accion) -> bool {
        match a {
            Accion::Contestar(n, si, recordar) => {
                if *recordar {
                    cerrojo(&self.ajustes).poner("nuevas", json!(if *si { "todo" } else { "nuevo" }));
                }
                self.central.contestar(*n, *si);
            }
            Accion::OtraVez(id, si) => {
                self.central.quitar_borrados(id);
                self.con_motor(|m| {
                    cerrojo(&m.otra_vez).insert(id.clone(), *si);
                });
                self.avisar_cambios();
            }
            Accion::Comprobar(id, si) => {
                self.con_motor(|m| {
                    cerrojo(&m.comprobar).insert(id.clone(), *si);
                });
                self.avisar_cambios();
            }
            Accion::Nuevas(que) => cerrojo(&self.ajustes).poner("nuevas", match que {
                Some(true) => json!("todo"),
                Some(false) => json!("nuevo"),
                None => json!(null),
            }),
            Accion::PedirRaw(id, l, si) => {
                let mut aj = cerrojo(&self.ajustes);
                for (nombre, fecha) in l {
                    aj.pedir(id, nombre, fecha, *si);
                }
                drop(aj);
                self.avisar_cambios();
            }
            Accion::Alternar(k, si) => {
                cerrojo(&self.ajustes).poner(k, json!(si));
                self.avisar_cambios();
            }
            Accion::AlternarCamara(id, k, si) => {
                cerrojo(&self.ajustes).poner_opcion(id, k, *si);
                self.avisar_cambios();
            }
            Accion::PorCamara(si) => cerrojo(&self.ajustes).poner("orden", json!(if *si { "camara" } else { "dia" })),
            Accion::Ingles(si) => {
                cerrojo(&self.ajustes).poner("idioma", json!(if *si { "en" } else { "es" }));
                crate::textos::poner_idioma(*si);
            }
            Accion::Olvidar(id) => {
                cerrojo(&self.ajustes).olvidar(id);
                self.avisar_cambios();
            }
            Accion::Probar(ip) => {
                self.central.cambiar(|e| e.direccion = Some((*ip, None)));
                let nueva = a_mano(*ip);
                let mut l = cerrojo(&self.fijas);
                if !l.contains(&nueva) {
                    l.push(nueva.clone());
                    let mut aj = cerrojo(&self.ajustes);
                    let mut g = aj.lista("direcciones");
                    g.push(ip.to_string());
                    // Solo las últimas: una mal escrita no debe quedarse para siempre
                    g.drain(..g.len().saturating_sub(4));
                    aj.poner("direcciones", json!(g));
                }
                drop(l);
                self.con_motor(|m| {
                    let mut f = cerrojo(&m.fijas);
                    if !f.contains(&nueva) {
                        f.push(nueva);
                    }
                    m.buscar_ya.store(true, Ordering::Relaxed);
                });
            }
            Accion::Buscar => self.con_motor(|m| {
                m.buscar_ya.store(true, Ordering::Relaxed);
                m.llamar();
            }),
            _ => return false,
        }
        true
    }

    /// Mira si hay una versión nueva, en otro hilo.
    pub fn buscar_version(self: &Arc<Self>) {
        self.central.cambiar(|e| e.novedad = Novedad::Mirando);
        let yo = self.clone();
        std::thread::spawn(move || {
            let r = actualizar::buscar(&cerrojo(&yo.origen).clone());
            yo.central.apuntar(&match &r {
                Ok(Some(v)) => format!("Hay una versión nueva: {}.", v.numero),
                Ok(None) => format!("La {} es la última versión.", actualizar::VERSION),
                Err(f) => format!("No se pudo mirar si hay una versión nueva ({f:?})."),
            });
            yo.central.cambiar(|e| e.novedad = match r {
                Ok(Some(v)) => Novedad::Hay(v),
                Ok(None) => Novedad::YaEsLaUltima,
                Err(f) => f.into(),
            });
        });
    }

    /// Baja la versión nueva y abre su instalador, que cierra esta app, la cambia y la vuelve a abrir.
    pub fn actualizar(self: &Arc<Self>) {
        let v = self.central.cambiar(|e| match std::mem::replace(&mut e.novedad, Novedad::Bajando(0)) {
            Novedad::Hay(v) => Some(v),
            otra => {
                e.novedad = otra;
                None
            }
        });
        let Some(v) = v else { return };
        let yo = self.clone();
        std::thread::spawn(move || {
            let mut antes = 0;
            let r = actualizar::bajar(&v, &yo.descarga, &mut |n| {
                if n != antes {
                    antes = n;
                    yo.central.cambiar(|e| e.novedad = Novedad::Bajando(n));
                }
            });
            let r = r.and_then(|_| {
                yo.central.apuntar(&format!("Cambio la {} por la {}.", actualizar::VERSION, v.numero));
                yo.central.cambiar(|e| e.novedad = Novedad::Instalando);
                std::process::Command::new(&yo.descarga).args(["/S", "/ABRIR"]).status().ok();
                // Si ha ido bien, esta app ya se ha cerrado y aquí no se llega
                Err::<(), _>(Fallo::NoInstalada)
            });
            if let Err(f) = r {
                yo.central.apuntar(&format!("No se pudo actualizar ({f:?})."));
                let _ = std::fs::remove_file(&yo.descarga);
                yo.central.cambiar(|e| e.novedad = f.into());
            }
        });
    }

    /// Han enchufado o quitado algo.
    pub fn mirar_cables(&self) {
        self.con_motor(|m| {
            m.mirar_cables.store(true, Ordering::Relaxed);
            m.llamar();
        });
    }

    pub fn renombrar(&self, id: &str, nombre: &str) -> bool {
        let bien = cerrojo(&self.ajustes).renombrar(id, nombre);
        self.avisar_cambios();
        bien
    }

    /// Para y espera a que se despida de las cámaras.
    pub fn cerrar(&self, espera: Duration) {
        self.salir.store(true, Ordering::Relaxed);
        self.con_motor(|m| {
            m.parar.store(true, Ordering::Relaxed);
            m.llamar(); // que no espere a la siguiente búsqueda
        });
        let Some(h) = cerrojo(&self.hilo).take() else { return };
        let t = Instant::now();
        while !h.is_finished() && t.elapsed() < espera {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
