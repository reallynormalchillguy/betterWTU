//! Guardar en el disco: copias a medias que se pueden reanudar, y carpetas ordenadas.

use crate::modelo::{nombre_seguro, Archivo, Tipo};
use crate::ptp::{Error, Res};
use chrono::{Local, TimeZone};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Cada cuánto se obliga al disco a guardar de verdad lo copiado.
const ASEGURAR_CADA: u64 = 64 * 1024 * 1024;
const RESERVA_LIBRE: u64 = 500 * 1024 * 1024;

fn disco(e: io::Error) -> Error {
    Error::Disco(e.to_string())
}

/// Un archivo a medio copiar. No lleva su nombre definitivo hasta que está entero.
pub struct Parcial {
    f: File,
    pub ruta: PathBuf,
    pub escrito: u64,
    asegurado: u64,
}

impl Parcial {
    /// Abre la copia a medias, si la hay, y sigue desde el último punto seguro.
    fn abrir(ruta: PathBuf, tam: u64) -> Res<Self> {
        let mut f = OpenOptions::new()
            .create(true).read(true).write(true).truncate(false)
            .open(&ruta)
            .map_err(disco)?;
        let marca = fs::read_to_string(ruta.with_extension("hasta"))
            .ok()
            .and_then(|t| t.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let desde = marca.min(f.metadata().map_err(disco)?.len()).min(tam);
        f.set_len(desde).map_err(disco)?;
        f.seek(SeekFrom::Start(desde)).map_err(disco)?;
        Ok(Self { f, ruta, escrito: desde, asegurado: desde })
    }

    pub fn escribir(&mut self, d: &[u8]) -> Res<()> {
        self.f.write_all(d).map_err(disco)?;
        self.escrito += d.len() as u64;
        if self.escrito - self.asegurado >= ASEGURAR_CADA {
            self.asegurar()?;
        }
        Ok(())
    }

    pub fn asegurar(&mut self) -> Res<()> {
        self.f.sync_data().map_err(disco)?;
        fs::write(self.ruta.with_extension("hasta"), self.escrito.to_string()).map_err(disco)?;
        self.asegurado = self.escrito;
        Ok(())
    }

    /// Empezar este archivo desde el principio.
    pub fn vaciar(&mut self) -> Res<()> {
        self.f.set_len(0).map_err(disco)?;
        self.f.seek(SeekFrom::Start(0)).map_err(disco)?;
        self.escrito = 0;
        self.asegurado = 0;
        let _ = fs::remove_file(self.ruta.with_extension("hasta"));
        Ok(())
    }

    pub fn tirar(mut self) {
        self.asegurado = self.escrito; // que al soltarlo no vuelva a apuntar nada
        let ruta = self.ruta.clone();
        drop(self);
        let _ = fs::remove_file(ruta.with_extension("hasta"));
        let _ = fs::remove_file(ruta);
    }
}

impl Drop for Parcial {
    fn drop(&mut self) {
        if self.escrito > self.asegurado {
            let _ = self.asegurar();
        }
    }
}

/// Cómo se reparten los archivos en carpetas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orden {
    /// false: día y dentro cámara. true: cámara y dentro día.
    pub por_camara: bool,
    pub fotos: &'static str,
    pub video: &'static str,
}

impl Default for Orden {
    fn default() -> Self {
        Self { por_camara: false, fotos: "Fotos", video: "Vídeo" }
    }
}

pub struct Almacen {
    pub raiz: PathBuf,
    turno: Mutex<()>,
}

fn huella(partes: &[&str]) -> u64 {
    // FNV-1a: solo para dar un nombre estable a la copia a medias
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in partes.join("|").bytes() {
        h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn iguales(a: &Path, b: &Path) -> io::Result<bool> {
    let (mut x, mut y) = (BufReader::new(File::open(a)?), BufReader::new(File::open(b)?));
    let (mut p, mut q) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
    loop {
        let n = x.read(&mut p)?;
        if n == 0 {
            return Ok(y.read(&mut q)? == 0);
        }
        if y.read_exact(&mut q[..n]).is_err() || p[..n] != q[..n] {
            return Ok(false);
        }
    }
}

/// Mira si el principio del archivo es el que toca. None si no sabemos comprobarlo.
fn principio_correcto(ruta: &Path, ext: &str) -> Option<bool> {
    let mut b = [0u8; 12];
    File::open(ruta).ok()?.read_exact(&mut b).ok()?;
    match ext {
        "JPG" | "JPEG" => Some(b[..2] == [0xFF, 0xD8]),
        // Las cámaras antiguas empiezan los .MOV de otras formas
        "MOV" => Some([b"ftyp", b"mdat", b"moov", b"wide", b"free", b"skip", b"pnot"].contains(&&[b[4], b[5], b[6], b[7]])),
        "MP4" | "M4V" | "3GP" | "HIF" | "HEIF" => Some(&b[4..8] == b"ftyp"),
        "NEF" | "NRW" | "TIF" | "TIFF" => Some(&b[..4] == b"II*\0" || &b[..4] == b"MM\0*"),
        _ => None,
    }
}

/// En Windows el punto inicial no esconde nada: hay que pedirlo.
#[cfg(windows)]
fn ocultar(r: &Path) {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn SetFileAttributesW(ruta: *const u16, atributos: u32) -> i32;
    }
    let r: Vec<u16> = r.as_os_str().encode_wide().chain([0]).collect();
    // Seguro: la ruta acaba en cero y existe durante la llamada
    unsafe { SetFileAttributesW(r.as_ptr(), 0x2) };
}
#[cfg(not(windows))]
fn ocultar(_: &Path) {}

impl Almacen {
    pub fn abrir(raiz: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(raiz.join(".a_medias"))?;
        ocultar(&raiz.join(".a_medias"));
        Ok(Self { raiz, turno: Mutex::new(()) })
    }

    pub fn hay_sitio(&self, faltan: u64) -> bool {
        // Si el sistema no sabe decirlo, se intenta: escribir ya fallará si no cabe.
        fs4::available_space(&self.raiz).map_or(true, |l| l > faltan + RESERVA_LIBRE)
    }

    pub fn empezar(&self, camara: &str, a: &Archivo, tam: u64) -> Res<Parcial> {
        let h = huella(&[camara, &a.nombre, &tam.to_string(), &a.fecha]);
        Parcial::abrir(self.raiz.join(".a_medias").join(format!("{h:016x}.parte")), tam)
    }

    /// Borra las copias a medias. Solo toca los archivos que crea este programa.
    pub fn tirar_a_medias(&self) {
        for a in fs::read_dir(self.raiz.join(".a_medias")).into_iter().flatten().flatten() {
            let r = a.path();
            if r.extension().is_some_and(|e| e == "parte" || e == "hasta") {
                let _ = fs::remove_file(r);
            }
        }
        let _ = fs::remove_dir(self.raiz.join(".a_medias")); // solo si ha quedado vacía
    }

    /// Da nombre definitivo a una copia entera. Nunca pisa un archivo que ya exista.
    pub fn terminar(&self, mut p: Parcial, camara: &str, a: &Archivo, t: Tipo, o: &Orden) -> Res<(PathBuf, bool)> {
        p.f.sync_all().map_err(disco)?;
        p.asegurado = p.escrito;
        let parte = p.ruta.clone();
        drop(p); // Windows no deja renombrar un archivo abierto
        let dia = a.momento().map_or("Sin fecha".into(), |m| m.format("%Y-%m-%d").to_string());
        let sub = if t == Tipo::Foto { o.fotos } else { o.video };
        let dir = if o.por_camara { self.raiz.join(camara).join(dia) } else { self.raiz.join(dia).join(camara) };
        let dir = dir.join(sub);
        let correcto = principio_correcto(&parte, &a.ext()).unwrap_or(true);
        if let Some(m) = a.momento().and_then(|m| Local.from_local_datetime(&m).earliest()) {
            if let Ok(f) = OpenOptions::new().write(true).open(&parte) {
                let _ = f.set_modified(m.into());
            }
        }
        let _turno = self.turno.lock().unwrap_or_else(|e| e.into_inner());
        fs::create_dir_all(&dir).map_err(disco)?;
        let nombre = nombre_seguro(&a.nombre);
        let (base, ext) = nombre.rsplit_once('.').unwrap_or((&nombre, ""));
        for n in 1.. {
            let destino = dir.join(match (n, ext) {
                (1, _) => nombre.clone(),
                (_, "") => format!("{base} ({n})"),
                _ => format!("{base} ({n}).{ext}"),
            });
            if !destino.exists() {
                fs::rename(&parte, &destino).map_err(disco)?;
                let _ = fs::remove_file(parte.with_extension("hasta"));
                return Ok((destino, correcto));
            }
            if iguales(&parte, &destino).unwrap_or(false) {
                // Ya estaba, por ejemplo si se perdió el registro
                let _ = fs::remove_file(&parte);
                let _ = fs::remove_file(parte.with_extension("hasta"));
                return Ok((destino, correcto));
            }
        }
        unreachable!()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn reanuda_y_no_pisa() {
        let d = std::env::temp_dir().join(format!("motor_alm_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let al = Almacen::abrir(d.clone()).unwrap();
        let a = Archivo {
            nombre: "DSC_1.JPG".into(), tam32: 6, fecha: "20261223T111338".into(), carpeta: false,
        };
        let mut p = al.empezar("ZR", &a, 6).unwrap();
        p.escribir(&[0xFF, 0xD8, 1]).unwrap();
        drop(p);
        let mut p = al.empezar("ZR", &a, 6).unwrap();
        assert_eq!(p.escrito, 3);
        p.escribir(&[2, 3, 4]).unwrap();
        // Lo escrito después del último punto seguro no cuenta tras un corte
        let marca = fs::read_to_string(p.ruta.with_extension("hasta")).unwrap();
        assert_eq!(marca, "3");
        let (r, _) = al.terminar(p, "ZR", &a, Tipo::Foto, &Orden::default()).unwrap();
        assert!(r.ends_with("2026-12-23/ZR/Fotos/DSC_1.JPG"));
        assert_eq!(fs::read(&r).unwrap(), [0xFF, 0xD8, 1, 2, 3, 4]);
        for (datos, espera) in [([0xFF, 0xD8, 1, 2, 3, 4], "DSC_1.JPG"), ([9; 6], "DSC_1 (2).JPG")] {
            let mut p = al.empezar("ZR", &a, 6).unwrap();
            assert_eq!(p.escrito, 0);
            p.escribir(&datos).unwrap();
            assert!(al.terminar(p, "ZR", &a, Tipo::Foto, &Orden::default()).unwrap().0.ends_with(espera));
        }
        assert_eq!(fs::read_dir(d.join(".a_medias")).unwrap().count(), 0);
        let mut p = al.empezar("ZR", &a, 6).unwrap();
        p.escribir(&[9; 6]).unwrap();
        let o = Orden { por_camara: true, ..Default::default() };
        assert!(al.terminar(p, "ZR", &a, Tipo::Foto, &o).unwrap().0.ends_with("ZR/2026-12-23/Fotos/DSC_1.JPG"));
    }
}
