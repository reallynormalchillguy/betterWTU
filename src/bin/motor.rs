//! Programa de consola para probar el motor. La app de la bandeja usará el mismo motor.

use betterwtu::app::cables_de_verdad;
use betterwtu::{almacen, mdns, motor, ptp, registro};

use chrono::Local;
use std::fs::File;
use std::io::{self, BufRead, Write};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const AYUDA: &str = "\
Recibe por Wi-Fi las fotos y vídeos de tus cámaras Nikon Z y los ordena en el PC.
No borra ni cambia nada en las tarjetas.

  motor [opciones]

  --carpeta RUTA   dónde guardar (por defecto, Imágenes\\Nikon)
  --todo           en cámaras nuevas, copiar también lo que ya tienen
  --nuevo          en cámaras nuevas, copiar solo lo que hagas desde ahora
  --ip DIRECCION   conectar con esa dirección aunque la cámara no se anuncie
  --comprobar      comparar byte a byte la tarjeta con lo ya copiado
  --datos RUTA     dónde guardar ajustes, registro e informe
  --ayuda          mostrar esto

Para terminar, pulsa Ctrl+C.";

/// Lo que se manda al hilo que escribe en la ventana.
enum Salida {
    Linea(String),
    Progreso(String),
    Fin,
}

/// La consola. El motor nunca escribe directamente en la ventana: en Windows basta con
/// hacer clic dentro para que deje de aceptar texto, y el motor se quedaría parado.
struct Consola {
    salida: Sender<Salida>,
    /// Progresos mandados que aún no se han pintado
    sin_pintar: Arc<AtomicUsize>,
    informe: Mutex<Informe>,
    teclado: Mutex<Receiver<String>>,
    parar: Arc<AtomicBool>,
}

struct Informe {
    f: File,
    pintado: Instant,
    apuntado: Instant,
}

fn escribir_en_ventana(rx: Receiver<Salida>, sin_pintar: Arc<AtomicUsize>) {
    let mut en_progreso = false;
    let mut s = io::stdout();
    for m in rx {
        let _ = match m {
            Salida::Linea(t) => {
                if std::mem::take(&mut en_progreso) {
                    let _ = write!(s, "\r{:79}\r", "");
                }
                writeln!(s, "{t}")
            }
            Salida::Progreso(t) => {
                en_progreso = true;
                let r = write!(s, "\r{t:79}");
                let _ = s.flush();
                sin_pintar.fetch_sub(1, Ordering::Relaxed);
                r
            }
            Salida::Fin => return,
        };
        let _ = s.flush();
    }
}

impl Consola {
    fn linea(&self, texto: &str, en_pantalla: bool) {
        let t = format!("{}  {texto}", Local::now().format("%H:%M:%S"));
        // Primero al informe: así queda aunque la ventana esté bloqueada
        {
            let mut i = self.informe.lock().unwrap_or_else(|e| e.into_inner());
            let _ = writeln!(i.f, "{}{t}", if en_pantalla { "" } else { "    " });
        }
        if en_pantalla {
            let _ = self.salida.send(Salida::Linea(t));
        }
    }
}

impl motor::Interfaz for Consola {
    fn decir(&self, camara: &str, texto: &str) {
        let c = if camara.is_empty() { String::new() } else { format!("[{camara}] ") };
        self.linea(&format!("{c}{texto}"), true);
    }
    fn detalle(&self, texto: &str) {
        self.linea(texto, false);
    }
    fn progreso(&self, camara: &str, nombre: &str, hecho: u64, total: u64, vel: f64) {
        let quedan = ((total - hecho) as f64 / 1e6 / vel.max(0.01)) as u64;
        let t = format!("[{camara}] {nombre}  {} %  {vel:.1} MB/s  quedan {}:{:02}",
            hecho * 100 / total.max(1), quedan / 60, quedan % 60);
        let (pintar, apuntar) = {
            let mut i = self.informe.lock().unwrap_or_else(|e| e.into_inner());
            let p = i.pintado.elapsed() >= Duration::from_millis(250);
            let a = i.apuntado.elapsed() >= Duration::from_secs(15);
            if p { i.pintado = Instant::now() }
            if a { i.apuntado = Instant::now() }
            (p, a)
        };
        if apuntar {
            self.detalle(&t); // si algo se para, se sabrá cuándo
        }
        if pintar && self.sin_pintar.load(Ordering::Relaxed) == 0 {
            self.sin_pintar.fetch_add(1, Ordering::Relaxed);
            let _ = self.salida.send(Salida::Progreso(format!("  {t}")));
        }
    }
    fn confirmar_codigo(&self, modelo: &str, codigo: &str, sigue: &dyn Fn() -> bool) -> bool {
        // A propósito no va al informe
        let c: Vec<String> = codigo.chars().map(String::from).collect();
        let _ = self.salida.send(Salida::Linea(format!("\n      CÓDIGO:  {}\n", c.join(" "))));
        self.si_o_no(modelo, "¿Es el mismo código que sale en la cámara?", true, sigue)
    }
    fn borrados(&self, _: &str, camara: &str, n: usize) {
        if n > 0 {
            self.linea(&format!("[{camara}] {n} archivos ya copiados no están en el PC. Desde la app se pueden pedir otra vez."), true);
        }
    }
    fn copiar_lo_que_hay(&self, camara: &str, n: usize, _bytes: u64, sigue: &dyn Fn() -> bool) -> bool {
        self.si_o_no(camara, &format!("Es la primera vez. ¿Copio también lo que ya tiene ({n})?"), true, sigue)
    }
}

impl Consola {
    fn si_o_no(&self, camara: &str, pregunta: &str, por_defecto: bool, sigue: &dyn Fn() -> bool) -> bool {
        let teclado = self.teclado.lock().unwrap_or_else(|e| e.into_inner());
        while teclado.try_recv().is_ok() {} // olvidar lo que se escribió antes
        self.linea(&format!("[{camara}] {pregunta} {}", if por_defecto { "[S/n]" } else { "[s/N]" }), true);
        loop {
            if self.parar.load(Ordering::Relaxed) || !sigue() {
                return false;
            }
            match teclado.recv_timeout(Duration::from_millis(200)) {
                Ok(t) => match t.trim().chars().next().map(|c| c.to_ascii_lowercase()) {
                    None => return por_defecto,
                    Some('s' | 'y') => return true,
                    Some('n') => return false,
                    _ => self.linea("Escribe s o n y pulsa Enter.", true),
                },
                Err(RecvTimeoutError::Timeout) => {}
                Err(_) => return por_defecto,
            }
        }
    }
}

/// Quita la "edición rápida" de la consola de Windows, para que un clic no congele el texto.
#[cfg(windows)]
fn evitar_congelacion() {
    extern "system" {
        fn GetStdHandle(cual: u32) -> *mut core::ffi::c_void;
        fn GetConsoleMode(h: *mut core::ffi::c_void, modo: *mut u32) -> i32;
        fn SetConsoleMode(h: *mut core::ffi::c_void, modo: u32) -> i32;
    }
    const ENTRADA: u32 = -10i32 as u32;
    const EDICION_RAPIDA: u32 = 0x40;
    const OPCIONES_EXTENDIDAS: u32 = 0x80;
    // Seguro: solo se pasa un puntero a una variable local que existe durante la llamada.
    unsafe {
        let (h, mut modo) = (GetStdHandle(ENTRADA), 0);
        if GetConsoleMode(h, &mut modo) != 0 {
            SetConsoleMode(h, (modo & !EDICION_RAPIDA) | OPCIONES_EXTENDIDAS);
        }
    }
}
#[cfg(not(windows))]
fn evitar_congelacion() {}

struct Opciones {
    carpeta: Option<PathBuf>,
    datos: Option<PathBuf>,
    copiar_todo: Option<bool>,
    fijas: Vec<mdns::Anuncio>,
    usb_simulado: Option<SocketAddr>,
    unidad: Option<(String, PathBuf)>,
    comprobar: bool,
}

/// Para las pruebas: una cámara simulada en la red hace de cámara enchufada por USB.
struct CableSimulado(SocketAddr);
impl ptp::Cables for CableSimulado {
    fn buscar(&self) -> Vec<String> {
        vec![self.0.to_string()]
    }
    fn abrir(&self, _: &str) -> ptp::Res<Box<dyn ptp::Enlace>> {
        let mut c = ptp::Conexion::abrir(self.0, &[7; 16], "cable", Duration::from_secs(20))?;
        c.abrir_sesion()?;
        Ok(Box::new(c))
    }
}

/// Para las pruebas: una carpeta hace de unidad USB mientras exista.
struct UnidadSimulada(String, PathBuf);
impl ptp::Cables for UnidadSimulada {
    fn buscar(&self) -> Vec<String> {
        if self.1.is_dir() { vec![self.0.clone()] } else { Vec::new() }
    }
    fn abrir(&self, _: &str) -> ptp::Res<Box<dyn ptp::Enlace>> {
        Ok(Box::new(betterwtu::unidades::Unidad::abrir(&self.1, &self.0)?))
    }
}

fn opciones() -> Result<Option<Opciones>, String> {
    let mut o = Opciones { carpeta: None, datos: None, copiar_todo: None, fijas: Vec::new(), usb_simulado: None, unidad: None, comprobar: false };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut valor = || args.next().ok_or(format!("falta el valor de {a}"));
        match a.as_str() {
            "--carpeta" => o.carpeta = Some(valor()?.into()),
            "--datos" => o.datos = Some(valor()?.into()),
            "--todo" => o.copiar_todo = Some(true),
            "--nuevo" => o.copiar_todo = Some(false),
            "--comprobar" => o.comprobar = true,
            "--ip" => {
                let v = valor()?;
                let dir: SocketAddr = v.parse()
                    .or_else(|_| format!("{v}:{}", ptp::PUERTO).parse())
                    .map_err(|_| format!("no entiendo la dirección {v}"))?;
                o.fijas.push(mdns::Anuncio { instancia: format!("ip {dir}"), dir, empareja: false });
            }
            "--usb-simulado" => o.usb_simulado = Some(valor()?.parse().map_err(|_| "dirección mal escrita")?),
            "--unidad" => o.unidad = Some(valor()?.split_once('=').map(|(m, r)| (m.into(), r.into())).ok_or("falta el =")?),
            "--ayuda" | "-h" | "--help" => return Ok(None),
            _ => return Err(format!("no conozco la opción {a}")),
        }
    }
    Ok(Some(o))
}

fn preparar(o: Opciones) -> Result<(), String> {
    let junto = std::env::current_exe().ok().and_then(|r| r.parent().map(PathBuf::from)).unwrap_or_default();
    let datos = o.datos.unwrap_or_else(|| junto.join("datos_motor"));
    let carpeta = o.carpeta.unwrap_or_else(|| {
        dirs::picture_dir().unwrap_or_else(|| junto.clone()).join("Nikon")
    });
    let mal = |que: &str, e: io::Error| format!("no se puede {que}: {e}");
    std::fs::create_dir_all(&datos).map_err(|e| mal("crear la carpeta de datos", e))?;

    // Dos motores a la vez se pelearían por la cámara
    let candado = File::create(datos.join("en_uso")).map_err(|e| mal("escribir en la carpeta de datos", e))?;
    if candado.try_lock().is_err() {
        return Err("el motor ya está abierto en otra ventana".into());
    }

    let parar = Arc::new(AtomicBool::new(false));
    let p2 = parar.clone();
    ctrlc::set_handler(move || {
        if p2.swap(true, Ordering::Relaxed) {
            std::process::exit(1); // segundo Ctrl+C: salir ya
        }
    })
    .map_err(|e| e.to_string())?;

    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for l in io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(l).is_err() {
                break;
            }
        }
    });
    let ruta_informe = datos.join("informe_motor.txt");
    // Guardar el anterior: suele hacer falta justo después de un fallo
    let _ = std::fs::rename(&ruta_informe, datos.join("informe_motor_anterior.txt"));
    let informe = File::create(&ruta_informe).map_err(|e| mal("crear el informe", e))?;
    evitar_congelacion();
    let (salida, rx_salida) = channel();
    let sin_pintar = Arc::new(AtomicUsize::new(0));
    let sp = sin_pintar.clone();
    let ventana = std::thread::spawn(move || escribir_en_ventana(rx_salida, sp));
    let ui = Arc::new(Consola {
        salida,
        sin_pintar,
        informe: Mutex::new(Informe { f: informe, pintado: Instant::now(), apuntado: Instant::now() }),
        teclado: Mutex::new(rx),
        parar: parar.clone(),
    });
    let heredar = [junto.join("prueba_nikon").join("identidad.json")];
    let m = Arc::new(motor::Motor {
        almacen: almacen::Almacen::abrir(carpeta.clone()).map_err(|e| mal("usar la carpeta de fotos", e))?,
        registro: Arc::new(Mutex::new(registro::Registro::abrir(&datos.join("copiados.jsonl"))
            .map_err(|e| mal("abrir el registro", e))?)),
        ajustes: Arc::new(Mutex::new(registro::Ajustes::abrir(&datos.join("ajustes.json"), &heredar)
            .map_err(|e| mal("abrir los ajustes", e))?)),
        ui: ui.clone(),
        parar,
        nombre_pc: "Motor Wi-Fi".into(),
        copiar_todo: o.copiar_todo,
        fijas: Mutex::new(o.fijas),
        buscar_ya: Default::default(),
        cambios: Default::default(),
        conocidas: Default::default(),
        en_uso: Default::default(),
        dicho: Default::default(),
        informadas: Default::default(),
        cables: match (o.usb_simulado, o.unidad) {
            (Some(ip), _) => Some(Arc::new(CableSimulado(ip))),
            (_, Some((m, r))) => Some(Arc::new(UnidadSimulada(m, r))),
            _ => cables_de_verdad(),
        },
        mirar_cables: Default::default(),
        por_cable: Default::default(),
        otra_vez: Default::default(),
        comprobar: Mutex::new(o.comprobar.then(|| ("*".to_string(), true)).into_iter().collect()),
        revisiones: Default::default(),
        timbre: Default::default(),
    });
    ui.linea(&format!("Motor {} en {}. Ctrl+C para terminar.", env!("CARGO_PKG_VERSION"), std::env::consts::OS), true);
    ui.linea(&format!("Guardo en {}", carpeta.display()), true);
    m.funcionar();
    ui.linea("Terminado.", true);
    let _ = ui.salida.send(Salida::Fin);
    let t = Instant::now();
    while !ventana.is_finished() {
        if t.elapsed() > Duration::from_secs(3) {
            return Ok(()); // la ventana no responde: no quedarse colgado por eso
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    println!("Informe: {}", ruta_informe.display());
    if cfg!(windows) {
        // Abrir la carpeta del informe, para no tener que buscarla
        let _ = std::process::Command::new("explorer").arg(&datos).spawn();
        println!("Pulsa Enter para cerrar.");
        let _ = ui.teclado.lock().map(|t| t.recv_timeout(Duration::from_secs(60)));
    }
    Ok(())
}

fn main() {
    let r = match opciones() {
        Ok(Some(o)) => preparar(o),
        Ok(None) => {
            println!("{AYUDA}");
            return;
        }
        Err(e) => Err(format!("{e}. Usa --ayuda.")),
    };
    if let Err(e) = r {
        eprintln!("No puedo empezar: {e}.");
        // Si se abrió con doble clic, que dé tiempo a leerlo
        if cfg!(windows) {
            std::thread::sleep(Duration::from_secs(8));
        }
        std::process::exit(2);
    }
}
