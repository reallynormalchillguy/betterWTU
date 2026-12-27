//! "Comprobar tarjeta": volver a leer lo que hay en la cámara y compararlo byte a byte con las
//! copias del PC. Solo lee, en los dos lados.

use crate::modelo::{fechas_iguales, Archivo};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Resultado {
    Igual,
    Distinto,
    SinLeer,
}

/// Lo ya comparado de una cámara. Se guarda por archivo para seguir si se corta la conexión.
#[derive(Default)]
pub struct Revision {
    hechos: HashMap<(String, u32), Vec<(String, Resultado)>>,
}

impl Revision {
    pub fn de(&self, a: &Archivo) -> Option<Resultado> {
        let v = self.hechos.get(&(a.nombre.clone(), a.tam32))?;
        v.iter().find(|h| fechas_iguales(&h.0, &a.fecha)).map(|h| h.1)
    }

    pub fn apuntar(&mut self, a: &Archivo, r: Resultado) {
        self.hechos.entry((a.nombre.clone(), a.tam32)).or_default().push((a.fecha.clone(), r));
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resumen {
    pub iguales: usize,
    pub distintos: Vec<String>,
    pub sin_leer: Vec<String>,
    /// Están en la tarjeta y no en el PC
    pub raws_fuera: usize,
    pub otros_fuera: usize,
    /// Hora a la que acabó
    pub hora: String,
}

impl Resumen {
    /// Todo lo de la tarjeta está en el PC y es igual.
    pub fn perfecto(&self) -> bool {
        self.iguales > 0 && self.distintos.is_empty() && self.sin_leer.is_empty() && self.fuera() == 0
    }

    pub fn fuera(&self) -> usize {
        self.raws_fuera + self.otros_fuera
    }
}

/// Lo que se enseña de una comprobación.
#[derive(Clone, Debug, PartialEq)]
pub enum Revisando {
    EnMarcha,
    Fin(Resumen),
}

const BLOQUE: usize = 4 << 20;
const PAGINA: usize = 4096;

/// Lee una copia del PC y la compara con lo que va llegando de la cámara.
pub struct Lector {
    f: File,
    b: Vec<u8>,
    /// Dónde empieza en `b` la zona alineada, y qué parte queda por comparar
    base: usize,
    ini: usize,
    fin: usize,
}

/// En Windows se pide leer del disco de verdad: justo después de copiar, el archivo sigue en la
/// memoria y compararlo con eso no diría nada del disco.
#[cfg(windows)]
fn abrir(ruta: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const SIN_MEMORIA: u32 = 0x2000_0000; // FILE_FLAG_NO_BUFFERING
    OpenOptions::new().read(true).custom_flags(SIN_MEMORIA).open(ruta)
}
#[cfg(not(windows))]
fn abrir(ruta: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).open(ruta)
}

impl Lector {
    pub fn abrir(ruta: &Path) -> io::Result<Self> {
        let b = vec![0u8; BLOQUE + PAGINA];
        let base = b.as_ptr().align_offset(PAGINA);
        Ok(Self { f: abrir(ruta)?, b, base, ini: 0, fin: 0 })
    }

    /// ¿Es `d` lo siguiente que hay en la copia?
    pub fn igual(&mut self, mut d: &[u8]) -> io::Result<bool> {
        while !d.is_empty() {
            if self.ini == self.fin {
                self.ini = 0;
                self.fin = self.f.read(&mut self.b[self.base..self.base + BLOQUE])?;
                if self.fin == 0 {
                    return Ok(false); // la copia es más corta
                }
            }
            let n = d.len().min(self.fin - self.ini);
            if self.b[self.base + self.ini..][..n] != d[..n] {
                return Ok(false);
            }
            self.ini += n;
            d = &d[n..];
        }
        Ok(true)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn compara_a_trozos_raros() {
        let r = std::env::temp_dir().join(format!("lector_{}", std::process::id()));
        let d: Vec<u8> = (0..BLOQUE * 2 + 12_345).map(|i| (i * 7 + i / 999) as u8).collect();
        std::fs::write(&r, &d).unwrap();
        let mira = |d: &[u8], n: usize| {
            let mut l = Lector::abrir(&r).unwrap();
            d.chunks(n).all(|t| l.igual(t).unwrap())
        };
        for n in [1_000_003, BLOQUE, BLOQUE - 1, d.len()] {
            assert!(mira(&d, n), "{n}");
            // Un solo bit cambiado, en cualquier sitio
            for donde in [0, BLOQUE - 1, BLOQUE, BLOQUE + 77, d.len() - 1] {
                let mut otro = d.clone();
                otro[donde] ^= 1;
                assert!(!mira(&otro, n), "{n} {donde}");
            }
            let mut largo = d.clone();
            largo.push(0);
            assert!(!mira(&largo, n));
        }
        std::fs::remove_file(r).unwrap();
    }
}
