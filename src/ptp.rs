//! Hablar con una cámara por PTP/IP (puerto 15740).
//!
//! Hay dos canales TCP: uno para dar órdenes y otro por el que la cámara manda avisos.
//! Los códigos salen de documentación pública (libgphoto2 #1314, OpenCine, OpenTether)
//! y están comprobados con una Nikon ZR, firmware 2.0.

use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

pub const PUERTO: u16 = 15740;

// Órdenes
pub const GET_DEVICE_INFO: u16 = 0x1001;
pub const OPEN_SESSION: u16 = 0x1002;
pub const CLOSE_SESSION: u16 = 0x1003;
pub const TARJETAS_ESTANDAR: u16 = 0x1004;
pub const ESPACIO_TARJETA: u16 = 0x1005;
pub const GET_OBJECT_HANDLES: u16 = 0x1007;
pub const GET_OBJECT_INFO: u16 = 0x1008;
pub const GET_OBJECT: u16 = 0x1009; // el archivo entero, para las que no dejan leer a trozos
pub const MINIATURA: u16 = 0x100A;
pub const GET_PROP: u16 = 0x1015;
pub const SET_PROP: u16 = 0x1016;
pub const GET_PARTIAL: u16 = 0x101B;
/// Pide el siguiente archivo que la cámara quiere enviar. Si no hay ninguno, no contesta hasta
/// que lo haya. Su parámetro dice cómo fue el anterior: OK solo si ya está a salvo en el disco.
pub const SIGUIENTE_ENVIO: u16 = 0x9010;
pub const MINIATURA_GRANDE: u16 = 0x90C4; // solo si la cámara dice que la tiene
pub const TARJETAS: u16 = 0x9209; // solo las que están puestas de verdad
pub const TAMANO_REAL: u16 = 0x9421; // 64 bits: vale también por encima de 4 GB
pub const GET_PARTIAL_64: u16 = 0x9431; // leer por encima de 4 GB
pub const MODO_APLICACION: u16 = 0x9435; // sin él, la ZR no deja grabar vídeo
pub const CODIGO_EMPAREJAR: u16 = 0x952B;
pub const CONFIRMAR_EMPAREJAR: u16 = 0x935A;

/// Propiedad que explica por qué no se puede grabar. El bit 10 significa "ya está grabando".
pub const PROP_ESTADO_GRABACION: u32 = 0xD0A4;
/// El "modo aplicación" de la primera generación (Z5, Z6, Z7 y Z50). Dura lo que la sesión.
pub const PROP_MODO_APLICACION: u32 = 0xD1F0;
pub const PROP_VELOCIDAD_USB: u32 = 0xD10C;
pub const PROP_BATERIA: u32 = 0x5001;
pub const BIT_GRABANDO: u32 = 1 << 10;

// Respuestas
pub const OK: u16 = 0x2001;
pub const NO_SABE: u16 = 0x2005;
pub const SESION_YA_ABIERTA: u16 = 0x201E;
/// La Z5 la da cuando interrumpe un envío, por ejemplo al hacer una foto. Ya no se recupera
/// hasta volver a conectar.
pub const CANCELADA: u16 = 0x201F;
pub const ACCESO_DENEGADO: u16 = 0x200F;
pub const TARJETA_NO_VALIDA: u16 = 0x2008;
pub const TARJETA_NO_DISPONIBLE: u16 = 0x2013;

// Avisos
pub const AVISO_ARCHIVO_NUEVO: u16 = 0x4002;
pub const AVISO_TARJETA_PUESTA: u16 = 0x4004;
pub const AVISO_TARJETA_QUITADA: u16 = 0x4005;
pub const AVISO_PROPIEDAD: u16 = 0x4006; // muy frecuente y sin interés aquí
pub const AVISO_INFO_CAMBIADA: u16 = 0x4008; // al emparejar, significa "aceptado"

const MAX_PAQUETE: usize = 64 * 1024 * 1024;

#[derive(Debug)]
pub enum Error {
    /// La cámara no nos deja entrar (perfil emparejado con otro equipo, u ocupada).
    Rechazada(u32),
    /// Contestó a una orden con un error. La conexión sigue viva.
    Respuesta(u16, u16),
    /// La conexión se ha perdido o ya no es fiable.
    Conexion(String),
    /// Problema con el disco del PC.
    Disco(String),
    /// El usuario ha pedido parar.
    Parar,
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Conexion(match e.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => {
                "la cámara ha dejado de contestar".into()
            }
            io::ErrorKind::UnexpectedEof
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::BrokenPipe => "la cámara ha cerrado la conexión".into(),
            _ => format!("fallo de red ({e})"),
        })
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Rechazada(m) => write!(f, "la cámara rechaza la conexión (motivo 0x{m:X})"),
            Error::Respuesta(o, r) => write!(f, "la orden 0x{o:04X} devolvió 0x{r:04X}"),
            Error::Conexion(t) => write!(f, "{t}"),
            Error::Disco(t) => write!(f, "problema con el disco: {t}"),
            Error::Parar => write!(f, "parado"),
        }
    }
}

pub type Res<T> = Result<T, Error>;

fn mal(t: &str) -> Error {
    Error::Conexion(t.to_string())
}

fn enviar(s: &mut TcpStream, tipo: u32, datos: &[u8]) -> io::Result<()> {
    let mut p = Vec::with_capacity(8 + datos.len());
    p.extend_from_slice(&(8 + datos.len() as u32).to_le_bytes());
    p.extend_from_slice(&tipo.to_le_bytes());
    p.extend_from_slice(datos);
    s.write_all(&p)
}

/// Lee la cabecera de un paquete: tipo y bytes que quedan por leer.
fn cabecera(s: &mut TcpStream) -> Res<(u32, usize)> {
    let mut c = [0u8; 8];
    s.read_exact(&mut c)?;
    let largo = u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize;
    let tipo = u32::from_le_bytes([c[4], c[5], c[6], c[7]]);
    if !(8..=MAX_PAQUETE).contains(&largo) {
        return Err(mal("la cámara mandó un paquete con un tamaño imposible"));
    }
    Ok((tipo, largo - 8))
}

fn paquete(s: &mut TcpStream) -> Res<(u32, Vec<u8>)> {
    let (tipo, n) = cabecera(s)?;
    let mut d = vec![0u8; n];
    s.read_exact(&mut d)?;
    Ok((tipo, d))
}

pub fn u16_en(d: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(i..i + 2)?.try_into().ok()?))
}
pub fn u32_en(d: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(i..i + 4)?.try_into().ok()?))
}

/// Una conversación con una cámara, por Wi-Fi o por cable. Las órdenes son las mismas.
pub trait Enlace {
    /// Envía una orden y devuelve el código de respuesta y los datos.
    fn orden(&mut self, codigo: u16, params: &[u32]) -> Res<(u16, Vec<u8>)>;
    /// Cambia una propiedad. Solo se usa para el modo aplicación.
    fn poner_prop(&mut self, _prop: u32, _valor: &[u8]) -> Res<u16> {
        Ok(NO_SABE)
    }
    /// Una orden que no trae datos. Por cable hay que avisarlo antes.
    fn sin_datos(&mut self, codigo: u16, params: &[u32]) -> Res<u16> {
        Ok(self.orden(codigo, params)?.0)
    }
    /// Espera a que la cámara tenga algo que enviar. A `sigue` le van llegando los avisos; si
    /// contesta false se deja de esperar (None) y esta conexión ya no sirve para nada más.
    fn siguiente(&mut self, _sigue: &mut dyn FnMut(Option<u16>) -> bool) -> Res<Option<(u16, Vec<u8>)>> {
        Ok(Some((NO_SABE, Vec::new())))
    }
    /// Espera un aviso de la cámara como mucho ese tiempo.
    fn aviso(&self, espera: Duration) -> Option<u16>;
    fn viva(&self) -> bool;

    /// Como `orden`, pero cualquier respuesta que no sea OK es un error.
    fn pedir(&mut self, codigo: u16, params: &[u32]) -> Res<Vec<u8>> {
        match self.orden(codigo, params)? {
            (OK, d) => Ok(d),
            (r, _) => Err(Error::Respuesta(codigo, r)),
        }
    }

    /// Un archivo entero, entregado a trozos.
    fn entero(&mut self, handle: u32, recibir: &mut dyn FnMut(&[u8]) -> Res<()>) -> Res<()> {
        let d = self.pedir(GET_OBJECT, &[handle])?;
        recibir(&d)
    }

    /// Por qué no se puede grabar ahora: un bit por motivo. 0 si no contesta.
    fn estado_grabacion(&mut self) -> Res<u32> {
        let (r, d) = self.orden(GET_PROP, &[PROP_ESTADO_GRABACION])?;
        Ok(if r == OK { u32_en(&d, 0).unwrap_or(0) } else { 0 })
    }

    fn leer(&mut self, handle: u32, desde: u64, cuanto: u32, tam: u64) -> Res<Vec<u8>> {
        let d = if tam > u32::MAX as u64 {
            self.pedir(
                GET_PARTIAL_64,
                &[handle, desde as u32, (desde >> 32) as u32, cuanto, 0],
            )?
        } else {
            self.pedir(GET_PARTIAL, &[handle, desde as u32, cuanto])?
        };
        if d.is_empty() || d.len() > cuanto as usize {
            return Err(Error::Respuesta(GET_PARTIAL, OK));
        }
        Ok(d)
    }
}

/// Las cámaras enchufadas por USB. Cada sistema tiene su forma de llegar a ellas.
pub trait Cables: Send + Sync {
    /// Identificadores de las que hay enchufadas ahora
    fn buscar(&self) -> Vec<String>;
    fn abrir(&self, cual: &str) -> Res<Box<dyn Enlace>>;
}

/// Una conexión con UNA cámara. Con varias cámaras hay una por cada una.
pub struct Conexion {
    ordenes: TcpStream,
    eventos: TcpStream,
    avisos: Receiver<u16>,
    viva: Arc<AtomicBool>,
    tid: u32,
    sesion: bool,
    a_medias: bool,
    espera: Duration,
}

impl Conexion {
    pub fn abrir(dir: SocketAddr, guid: &[u8; 16], nombre_pc: &str, espera: Duration) -> Res<Self> {
        let mut ordenes = TcpStream::connect_timeout(&dir, Duration::from_secs(5))?;
        ordenes.set_nodelay(true)?;
        ordenes.set_read_timeout(Some(espera))?;
        ordenes.set_write_timeout(Some(espera))?;
        let mut saludo = guid.to_vec();
        for u in nombre_pc.encode_utf16().chain([0]) {
            saludo.extend_from_slice(&u.to_le_bytes());
        }
        saludo.extend_from_slice(&0x0001_0000u32.to_le_bytes());
        enviar(&mut ordenes, 1, &saludo)?;
        let (tipo, d) = paquete(&mut ordenes)?;
        if tipo == 5 {
            return Err(Error::Rechazada(u32_en(&d, 0).unwrap_or(0)));
        }
        if tipo != 2 || d.len() < 20 {
            return Err(mal("la cámara contestó algo inesperado al saludar"));
        }

        let mut eventos = TcpStream::connect_timeout(&dir, Duration::from_secs(5))?;
        eventos.set_read_timeout(Some(espera))?;
        enviar(&mut eventos, 3, &d[..4])?;
        let (tipo, _) = paquete(&mut eventos)?;
        if tipo != 4 {
            return Err(mal("la cámara rechazó el canal de avisos"));
        }
        eventos.set_read_timeout(None)?;

        let viva = Arc::new(AtomicBool::new(true));
        let (tx, avisos) = channel();
        let (mut canal, viva2) = (eventos.try_clone()?, viva.clone());
        thread::spawn(move || {
            while let Ok((tipo, d)) = paquete(&mut canal) {
                match tipo {
                    // "¿Sigues ahí?" Hay que contestar o la cámara corta.
                    0x0D => {
                        if enviar(&mut canal, 0x0E, &[]).is_err() {
                            break;
                        }
                    }
                    8 => {
                        if let Some(c) = u16_en(&d, 0) {
                            let _ = tx.send(c);
                        }
                    }
                    _ => {}
                }
            }
            viva2.store(false, Ordering::Relaxed);
        });
        Ok(Self { ordenes, eventos, avisos, viva, tid: 0, sesion: false, a_medias: false, espera })
    }

    pub fn abrir_sesion(&mut self) -> Res<()> {
        match self.orden(OPEN_SESSION, &[1])?.0 {
            OK | SESION_YA_ABIERTA => {
                self.sesion = true;
                Ok(())
            }
            r => Err(Error::Respuesta(OPEN_SESSION, r)),
        }
    }

    /// Tras emparejar, la cámara reinicia ella la conexión: no hay que despedirse.
    pub fn sin_despedida(&mut self) {
        self.sesion = false;
    }
}

impl Enlace for Conexion {
    fn viva(&self) -> bool {
        self.viva.load(Ordering::Relaxed)
    }

    fn aviso(&self, espera: Duration) -> Option<u16> {
        match self.avisos.recv_timeout(espera) {
            Err(RecvTimeoutError::Disconnected) => {
                // Sin canal de avisos esto volvería al instante, una y otra vez
                thread::sleep(espera.min(Duration::from_millis(100)));
                None
            }
            r => r.ok(),
        }
    }

    fn orden(&mut self, codigo: u16, params: &[u32]) -> Res<(u16, Vec<u8>)> {
        self.mandar(codigo, params, None)
    }

    fn poner_prop(&mut self, prop: u32, valor: &[u8]) -> Res<u16> {
        Ok(self.mandar(SET_PROP, &[prop], Some(valor))?.0)
    }

    fn siguiente(&mut self, sigue: &mut dyn FnMut(Option<u16>) -> bool) -> Res<Option<(u16, Vec<u8>)>> {
        // Aquí puede pasar horas sin que nadie diga nada: que el sistema compruebe él que sigue ahí
        let k = socket2::TcpKeepalive::new().with_time(Duration::from_secs(20)).with_interval(Duration::from_secs(5));
        for s in [&self.ordenes, &self.eventos] {
            let _ = socket2::SockRef::from(s).set_tcp_keepalive(&k);
        }
        let tid = self.preguntar(SIGUIENTE_ENVIO, &[OK as u32], None)?;
        loop {
            match self.asoma()? {
                Some(0x0D) => {
                    let (_, n) = cabecera(&mut self.ordenes)?;
                    self.ordenes.read_exact(&mut vec![0u8; n])?;
                    enviar(&mut self.ordenes, 0x0E, &[])?;
                }
                Some(_) => return self.escuchar(tid).map(Some),
                None => {
                    if !self.viva() {
                        return Err(mal("la cámara ha cerrado la conexión"));
                    }
                    let a = self.aviso(Duration::from_millis(200));
                    if !sigue(a) {
                        return Ok(None);
                    }
                }
            }
        }
    }
}

impl Conexion {
    fn mandar(&mut self, codigo: u16, params: &[u32], salen: Option<&[u8]>) -> Res<(u16, Vec<u8>)> {
        let tid = self.preguntar(codigo, params, salen)?;
        self.escuchar(tid)
    }

    /// Tipo del paquete que está esperando a que lo leamos, si hay alguno. No lo saca.
    fn asoma(&mut self) -> Res<Option<u32>> {
        let mut c = [0u8; 8];
        self.ordenes.set_nonblocking(true)?;
        let r = self.ordenes.peek(&mut c);
        self.ordenes.set_nonblocking(false)?;
        match r {
            Ok(0) => Err(mal("la cámara ha cerrado la conexión")),
            Ok(8) => Ok(u32_en(&c, 4)),
            Ok(_) => Ok(None), // solo ha llegado un pedazo
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Manda la orden y devuelve su número. La respuesta queda pendiente.
    fn preguntar(&mut self, codigo: u16, params: &[u32], salen: Option<&[u8]>) -> Res<u32> {
        if self.a_medias {
            return Err(mal("la conexión se quedó a medias"));
        }
        let tid = self.tid;
        self.tid = self.tid.wrapping_add(1);
        let mut p = Vec::with_capacity(30);
        // 1: sin datos o de la cámara al PC. 2: del PC a la cámara
        p.extend_from_slice(&(if salen.is_some() { 2u32 } else { 1 }).to_le_bytes());
        p.extend_from_slice(&codigo.to_le_bytes());
        p.extend_from_slice(&tid.to_le_bytes());
        for v in params {
            p.extend_from_slice(&v.to_le_bytes());
        }
        self.a_medias = true;
        enviar(&mut self.ordenes, 6, &p)?;
        if let Some(d) = salen {
            let t = tid.to_le_bytes();
            enviar(&mut self.ordenes, 9, &[&t[..], &(d.len() as u64).to_le_bytes()].concat())?;
            enviar(&mut self.ordenes, 12, &[&t[..], d].concat())?;
        }
        Ok(tid)
    }

    fn escuchar(&mut self, tid: u32) -> Res<(u16, Vec<u8>)> {
        let mut datos: Vec<u8> = Vec::new();
        let mut avance = Instant::now();
        loop {
            let (tipo, n) = cabecera(&mut self.ordenes)?;
            // Un "¿sigues ahí?" no cuenta: podría repetirlo siempre sin contestar a la orden
            if tipo != 0x0D {
                avance = Instant::now();
            } else if avance.elapsed() > self.espera {
                return Err(mal("la cámara no contesta a la última orden"));
            }
            match tipo {
                // Principio de los datos: dice cuántos vienen
                9 => {
                    let mut d = vec![0u8; n];
                    self.ordenes.read_exact(&mut d)?;
                    datos.reserve((u32_en(&d, 4).unwrap_or(0) as usize).min(MAX_PAQUETE));
                }
                // Datos: van precedidos de 4 bytes con el número de orden
                0x0A | 0x0C if n >= 4 => {
                    let mut t = [0u8; 4];
                    self.ordenes.read_exact(&mut t)?;
                    let i = datos.len();
                    if i + n > 2 * MAX_PAQUETE {
                        return Err(mal("la cámara mandó demasiados datos"));
                    }
                    datos.resize(i + n - 4, 0);
                    self.ordenes.read_exact(&mut datos[i..])?;
                }
                // Respuesta final
                7 => {
                    let mut d = vec![0u8; n];
                    self.ordenes.read_exact(&mut d)?;
                    let r = u16_en(&d, 0).ok_or_else(|| mal("respuesta demasiado corta"))?;
                    if u32_en(&d, 2) != Some(tid) {
                        return Err(mal("la cámara contestó a otra orden"));
                    }
                    self.a_medias = false;
                    return Ok((r, datos));
                }
                0x0D => enviar(&mut self.ordenes, 0x0E, &[])?,
                _ => return Err(mal("la cámara mandó un paquete inesperado")),
            }
        }
    }
}

impl Drop for Conexion {
    /// Despedirse bien importa: si no, la cámara puede tardar en aceptar otra conexión.
    fn drop(&mut self) {
        if self.sesion && !self.a_medias && self.viva() {
            let _ = self.ordenes.set_read_timeout(Some(Duration::from_secs(3)));
            let _ = self.orden(CLOSE_SESSION, &[]);
        }
        let _ = self.ordenes.shutdown(Shutdown::Both);
        let _ = self.eventos.shutdown(Shutdown::Both);
    }
}
