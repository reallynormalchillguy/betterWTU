//! Una compacta y un móvil antiguos que Windows enseña como una unidad USB, no como una cámara.
//! Solo se miran los aparatos de esta lista: cualquier otra unidad se deja en paz.
//!
//! Para el motor es una cámara más por cable: aquí se contesta a sus órdenes leyendo los archivos.
//! Solo se abren para leer, y no se queda ninguno abierto cuando no se está copiando.

use crate::ptp::*;
use std::cell::RefCell;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

struct Modelo {
    /// Palabra con la que se identifica por USB
    marca: &'static str,
    nombre: &'static str,
    /// Dónde guarda las fotos y los vídeos
    carpetas: &'static [&'static str],
}

const MODELOS: [Modelo; 2] = [
    Modelo { marca: "6500c", nombre: "Nokia 6500c", carpetas: &["Photos", "Videos"] },
    Modelo { marca: "DMC-FX3", nombre: "Lumix FX3", carpetas: &["DCIM"] },
];

const TARJETA: u32 = 0x10001;
const NO_EXISTE: u16 = 0x2009;
const NO_SE_LEE: u16 = 0x2002;
const MAX_ARCHIVOS: usize = 100_000;

/// ¿Es uno de estos aparatos?
pub fn es_unidad(modelo: &str) -> bool {
    MODELOS.iter().any(|m| m.nombre == modelo)
}

/// Lo mismo, con el identificador que usa el motor.
pub fn id_de_unidad(id: &str) -> bool {
    id.rsplit_once('#').is_some_and(|(m, _)| es_unidad(m))
}

/// Por palabras enteras: una DMC-FX35 no es una DMC-FX3.
#[cfg_attr(not(windows), allow(dead_code))]
fn reconocer(identidad: &str) -> Option<&'static Modelo> {
    identidad.split_whitespace().find_map(|p| MODELOS.iter().find(|m| m.marca.eq_ignore_ascii_case(p)))
}

struct Dentro {
    ruta: PathBuf,
    nombre: String,
    tam: u32,
    fecha: String,
}

pub struct Unidad {
    nombre: &'static str,
    /// Una de sus carpetas: si deja de estar, es que se ha desenchufado
    testigo: PathBuf,
    /// El número de cada archivo es su posición más uno
    archivos: Vec<Dentro>,
    abierto: RefCell<Option<(u32, File)>>,
}

impl Unidad {
    pub fn abrir(raiz: &Path, nombre: &str) -> Res<Self> {
        let m = MODELOS.iter().find(|m| m.nombre == nombre).ok_or_else(|| Error::Conexion("no conozco ese aparato".into()))?;
        let dirs: Vec<PathBuf> = m.carpetas.iter().map(|c| raiz.join(c)).filter(|c| c.is_dir()).collect();
        let Some(testigo) = dirs.first().cloned() else {
            return Err(Error::Conexion("aún no veo su carpeta de fotos".into()));
        };
        let mut archivos = Vec::new();
        for d in &dirs {
            listar(d, 0, &mut archivos)?;
        }
        archivos.sort_by(|a, b| a.ruta.cmp(&b.ruta));
        Ok(Self { nombre: m.nombre, testigo, archivos, abierto: RefCell::new(None) })
    }

    fn uno(&self, n: u32) -> Option<&Dentro> {
        self.archivos.get((n as usize).checked_sub(1)?)
    }

    fn trozo(&self, n: u32, desde: u64, cuanto: usize) -> std::io::Result<Vec<u8>> {
        let mut ab = self.abierto.borrow_mut();
        if ab.as_ref().is_none_or(|a| a.0 != n) {
            *ab = None;
            *ab = Some((n, File::open(&self.archivos[n as usize - 1].ruta)?));
        }
        let f = &mut ab.as_mut().unwrap().1;
        f.seek(SeekFrom::Start(desde))?;
        let mut d = Vec::with_capacity(cuanto);
        f.take(cuanto as u64).read_to_end(&mut d)?;
        Ok(d)
    }

    fn info(&self) -> Vec<u8> {
        let mut d = vec![0; 8];
        texto(&mut d, "");
        d.extend([0; 2]);
        let l = [GET_DEVICE_INFO, OPEN_SESSION, CLOSE_SESSION, TARJETAS_ESTANDAR, GET_OBJECT_HANDLES, GET_OBJECT_INFO, GET_PARTIAL];
        d.extend((l.len() as u32).to_le_bytes());
        l.iter().for_each(|o| d.extend(o.to_le_bytes()));
        d.extend([0; 16]); // las otras cuatro listas, vacías
        // El número de serie no hace falta: solo hay uno de cada
        ["", self.nombre, "", "1"].iter().for_each(|t| texto(&mut d, t));
        d
    }
}

fn texto(d: &mut Vec<u8>, t: &str) {
    if t.is_empty() {
        return d.push(0);
    }
    let u: Vec<u16> = t.encode_utf16().take(254).chain([0]).collect();
    d.push(u.len() as u8);
    u.iter().for_each(|c| d.extend(c.to_le_bytes()));
}

fn listar(dir: &Path, hondo: usize, l: &mut Vec<Dentro>) -> Res<()> {
    let mal = |e: std::io::Error| Error::Conexion(format!("no puedo leer sus carpetas ({e})"));
    for e in fs::read_dir(dir).map_err(mal)? {
        let e = e.map_err(mal)?;
        let m = e.metadata().map_err(mal)?;
        let nombre = e.file_name().to_string_lossy().into_owned();
        if m.is_dir() && hondo < 4 {
            listar(&e.path(), hondo + 1, l)?;
        } else if m.is_file() && !nombre.starts_with('.') && l.len() < MAX_ARCHIVOS {
            // En estas unidades no caben archivos de 4 GB
            if let Some(tam) = u32::try_from(m.len()).ok().filter(|t| *t != u32::MAX) {
                l.push(Dentro { ruta: e.path(), nombre, tam, fecha: fecha(&m) });
            }
        }
    }
    Ok(())
}

/// La fecha tal como la escribió el aparato. Estas unidades (FAT) guardan la hora local a secas:
/// Windows la convierte con el desfase de HOY, y hay que deshacerlo igual. Con el desfase del día
/// de la foto, las de verano cambiarían una hora en invierno y se copiarían otra vez.
#[cfg(windows)]
fn fecha(m: &fs::Metadata) -> String {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
    use windows_sys::Win32::System::Time::FileTimeToSystemTime;
    let t = m.last_write_time();
    let t = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    // Seguro: las tres son estructuras simples que existen durante las llamadas
    unsafe {
        let (mut l, mut s): (FILETIME, SYSTEMTIME) = (std::mem::zeroed(), std::mem::zeroed());
        if FileTimeToLocalFileTime(&t, &mut l) == 0 || FileTimeToSystemTime(&l, &mut s) == 0 {
            return String::new();
        }
        format!("{:04}{:02}{:02}T{:02}{:02}{:02}", s.wYear, s.wMonth, s.wDay, s.wHour, s.wMinute, s.wSecond)
    }
}
#[cfg(not(windows))]
fn fecha(m: &fs::Metadata) -> String {
    m.modified().map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y%m%dT%H%M%S").to_string()).unwrap_or_default()
}

impl Enlace for Unidad {
    fn orden(&mut self, codigo: u16, p: &[u32]) -> Res<(u16, Vec<u8>)> {
        let n = p.first().copied().unwrap_or(0);
        let lista = |l: &mut dyn ExactSizeIterator<Item = u32>| {
            let mut d = (l.len() as u32).to_le_bytes().to_vec();
            l.for_each(|x| d.extend(x.to_le_bytes()));
            d
        };
        let d = match (codigo, self.uno(n)) {
            (GET_DEVICE_INFO, _) => self.info(),
            (OPEN_SESSION | CLOSE_SESSION, _) => Vec::new(),
            (TARJETAS_ESTANDAR, _) => lista(&mut [TARJETA].into_iter()),
            (GET_OBJECT_HANDLES, _) => lista(&mut (1..self.archivos.len() as u32 + 1).collect::<Vec<_>>().into_iter()),
            (GET_OBJECT_INFO, Some(a)) => {
                let mut d = vec![0; 52];
                d[8..12].copy_from_slice(&a.tam.to_le_bytes());
                texto(&mut d, &a.nombre);
                texto(&mut d, &a.fecha);
                d
            }
            (GET_PARTIAL, Some(a)) => {
                let (desde, cuanto) = (p.get(1).copied().unwrap_or(0), p.get(2).copied().unwrap_or(0));
                let acaba = desde as u64 + cuanto as u64 >= a.tam as u64;
                let r = self.trozo(n, desde as u64, cuanto as usize);
                if acaba || r.is_err() {
                    *self.abierto.borrow_mut() = None;
                }
                match r {
                    Ok(d) => d,
                    Err(_) if self.viva() => return Ok((NO_SE_LEE, Vec::new())),
                    Err(_) => return Err(Error::Conexion("se ha desenchufado".into())),
                }
            }
            (GET_OBJECT_INFO | GET_PARTIAL, None) => return Ok((NO_EXISTE, Vec::new())),
            _ => return Ok((NO_SABE, Vec::new())),
        };
        Ok((OK, d))
    }

    /// No avisa de nada: en este modo el aparato no puede hacer fotos.
    fn aviso(&self, espera: Duration) -> Option<u16> {
        if !espera.is_zero() {
            *self.abierto.borrow_mut() = None; // para que Windows deje quitarlo
            std::thread::sleep(espera);
        }
        None
    }

    fn viva(&self) -> bool {
        self.testigo.is_dir()
    }
}

/// Las unidades de esta lista que hay ahora: letra y modelo.
#[cfg(windows)]
fn enchufadas() -> Vec<(char, &'static Modelo)> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    const EXTRAIBLE: u32 = 2;
    // Seguro: los textos acaban en cero
    let letras = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| letras & (1 << i) != 0).map(|i| (b'A' + i) as char).filter_map(|l| {
        let r: Vec<u16> = format!("{l}:\\\0").encode_utf16().collect();
        if unsafe { GetDriveTypeW(r.as_ptr()) } != EXTRAIBLE {
            return None;
        }
        Some((l, reconocer(&identidad(l)?)?))
    }).collect()
}

/// Cómo dice llamarse el aparato de una unidad. No lee nada de lo que tiene dentro.
#[cfg(windows)]
fn identidad(letra: char) -> Option<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows_sys::Win32::System::IO::DeviceIoControl;
    const PREGUNTAR: u32 = 0x002D_1400; // IOCTL_STORAGE_QUERY_PROPERTY
    let r: Vec<u16> = format!("\\\\.\\{letra}:\0").encode_utf16().collect();
    let (pregunta, mut d, mut n) = ([0u32; 3], [0u8; 1024], 0u32);
    // Seguro: los tamaños que se pasan son los de verdad. Se abre sin permiso ni para leer
    unsafe {
        let h = CreateFileW(r.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut());
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let bien = DeviceIoControl(h, PREGUNTAR, pregunta.as_ptr().cast(), 12, d.as_mut_ptr().cast(), d.len() as u32, &mut n, std::ptr::null_mut());
        CloseHandle(h);
        (bien != 0).then(|| descripcion(&d[..(n as usize).min(d.len())]))
    }
}

/// Fabricante y producto, de la respuesta de Windows (STORAGE_DEVICE_DESCRIPTOR).
#[cfg_attr(not(windows), allow(dead_code))]
fn descripcion(d: &[u8]) -> String {
    let parte = |sitio: usize| -> String {
        let i = u32_en(d, sitio).unwrap_or(0) as usize;
        let t = if i == 0 { &[][..] } else { d.get(i..).unwrap_or(&[]) };
        t.iter().take_while(|b| **b != 0).map(|b| *b as char).collect()
    };
    format!("{} {}", parte(12), parte(16))
}

/// Las cámaras de verdad y estas unidades, juntas.
#[cfg(windows)]
pub struct ConUnidades<T>(pub T);

#[cfg(windows)]
impl<T: Cables> Cables for ConUnidades<T> {
    fn buscar(&self) -> Vec<String> {
        let mut l = self.0.buscar();
        l.extend(enchufadas().into_iter().map(|(l, m)| format!("unidad {l} {}", m.nombre)));
        l
    }

    fn abrir(&self, cual: &str) -> Res<Box<dyn Enlace>> {
        match cual.strip_prefix("unidad ").and_then(|r| r.split_once(' ')) {
            Some((l, nombre)) => Ok(Box::new(Unidad::abrir(Path::new(&format!("{l}:\\")), nombre)?)),
            None => self.0.abrir(cual),
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::modelo::{Archivo, InfoCamara};

    #[test]
    fn solo_reconoce_los_suyos() {
        let de = |t: &str| reconocer(t).map(|m| m.nombre);
        assert_eq!(de("Nokia Nokia 6500c"), Some("Nokia 6500c"));
        assert_eq!(de("Nokia   Nokia 6500c     "), Some("Nokia 6500c"));
        assert_eq!(de("MATSHITA DMC-FX3"), Some("Lumix FX3"));
        for t in ["", "Generic- SD/MMC", "Generic- Compact Flash", "MATSHITA DMC-FX35", "Nokia 6500s", "Kingston DataTraveler 3.0"] {
            assert_eq!(de(t), None, "{t}");
        }
        assert!(id_de_unidad("Nokia 6500c#1") && !id_de_unidad("NIKON ZR#1") && !id_de_unidad(""));
    }

    #[test]
    fn entiende_a_windows() {
        let mut d = vec![0u8; 36];
        d[12..16].copy_from_slice(&36u32.to_le_bytes());
        d[16..20].copy_from_slice(&45u32.to_le_bytes());
        d.extend(b"Nokia   \0Nokia 6500c     \0");
        assert_eq!(reconocer(&descripcion(&d)).unwrap().nombre, "Nokia 6500c");
        for n in 0..d.len() {
            descripcion(&d[..n]); // cortada: no falla
        }
        d[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(reconocer(&descripcion(&d)).is_none());
    }

    #[test]
    fn contesta_como_una_camara() {
        let r = std::env::temp_dir().join(format!("unidad_{}", std::process::id()));
        fs::create_dir_all(r.join("Photos/Álbum")).unwrap();
        fs::create_dir_all(r.join("Music")).unwrap();
        fs::write(r.join("Photos/a.jpg"), [1, 2, 3, 4, 5]).unwrap();
        fs::write(r.join("Photos/Álbum/ñ.jpg"), [9; 10]).unwrap();
        fs::write(r.join("Music/no.jpg"), [0; 3]).unwrap();
        let mut u = Unidad::abrir(&r, "Nokia 6500c").unwrap();
        let i = InfoCamara::leer(&u.pedir(GET_DEVICE_INFO, &[]).unwrap()).unwrap();
        assert_eq!((&*i.bonito(), i.id().as_deref()), ("Nokia 6500c", Some("Nokia 6500c#1")));
        assert_eq!(u.pedir(GET_OBJECT_HANDLES, &[TARJETA, 0, 0]).unwrap().len(), 4 + 2 * 4);
        let mut l: Vec<_> = (1..3).map(|n| (Archivo::leer(&u.pedir(GET_OBJECT_INFO, &[n]).unwrap()).unwrap(), n)).collect();
        l.sort_by_key(|x| x.0.tam32);
        assert_eq!((&*l[0].0.nombre, l[0].0.tam32, &*l[1].0.nombre), ("a.jpg", 5, "ñ.jpg"));
        assert!(l[0].0.momento().is_some());
        assert_eq!(u.leer(l[0].1, 1, 2, 5).unwrap(), [2, 3]);
        assert!(u.abierto.borrow().is_some());
        assert_eq!(u.leer(l[0].1, 3, 100, 5).unwrap(), [4, 5]);
        assert!(u.abierto.borrow().is_none()); // al acabar no se queda abierto
        assert!(matches!(u.pedir(GET_OBJECT_INFO, &[0]), Err(Error::Respuesta(..))));
        assert!(matches!(u.pedir(GET_PARTIAL, &[3, 0, 1]), Err(Error::Respuesta(..))));
        assert!(u.viva());
        fs::remove_dir_all(&r).unwrap();
        assert!(!u.viva() && matches!(u.leer(l[0].1, 0, 5, 5), Err(Error::Conexion(_))));
        assert!(Unidad::abrir(&r, "Nokia 6500c").is_err());
    }
}
