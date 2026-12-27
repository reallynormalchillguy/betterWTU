//! Buscar una versión nueva en GitHub y ponerla. Solo se conecta a internet si se pulsa el botón.
//!
//! Lo que llega se compara con el tamaño y la huella SHA-256 que publica GitHub. Eso descarta una
//! descarga rota o cambiada por el camino, no que alguien publique una versión mala con la cuenta
//! del proyecto.

use serde_json::Value;
use std::path::Path;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const PAGINA: &str = "https://github.com/reallynormalchillguy/betterWTU/releases/latest";
const ULTIMA: &str = "https://api.github.com/repos/reallynormalchillguy/betterWTU/releases/latest";
const DESCARGAS: &str = "https://github.com/reallynormalchillguy/betterWTU/releases/download/";
const INSTALADOR: &str = "betterWTU-setup.exe";
const MAX_INSTALADOR: u64 = 60_000_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Novedad {
    #[default]
    SinMirar,
    Mirando,
    YaEsLaUltima,
    Hay(Version),
    /// De 0 a 100
    Bajando(u8),
    Instalando,
    /// GitHub no contesta o no hay internet
    SinRespuesta,
    /// Lo que llegó no es lo que tenía que llegar
    NoCoincide,
    /// Está bien, pero Windows no la ha dejado abrir o el instalador no ha acabado
    NoInstalada,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    pub numero: String,
    url: String,
    tam: u64,
    sha256: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fallo {
    SinRespuesta,
    NoCoincide,
    NoInstalada,
}

/// De dónde se baja. Las pruebas ponen su propio servidor.
#[derive(Clone)]
pub struct Origen {
    ultima: String,
    descargas: String,
}

impl Default for Origen {
    fn default() -> Self {
        Self { ultima: ULTIMA.into(), descargas: DESCARGAS.into() }
    }
}

fn numeros(v: &str) -> Option<[u32; 3]> {
    let mut p = v.trim_start_matches('v').split('.').map(|x| x.parse().ok());
    let r = [p.next()??, p.next()??, p.next()??];
    p.next().is_none().then_some(r)
}

/// Entiende la respuesta de GitHub. Ok(None) si no hay nada más nuevo.
fn entender(d: &[u8], tengo: &str, descargas: &str) -> Result<Option<Version>, Fallo> {
    let v: Value = serde_json::from_slice(d).map_err(|_| Fallo::SinRespuesta)?;
    let etiqueta = v["tag_name"].as_str().ok_or(Fallo::SinRespuesta)?;
    let nueva = numeros(etiqueta).ok_or(Fallo::NoCoincide)?;
    if Some(nueva) <= numeros(tengo) {
        return Ok(None);
    }
    let a = v["assets"].as_array().into_iter().flatten().find(|a| a["name"] == INSTALADOR).ok_or(Fallo::NoCoincide)?;
    let url = a["browser_download_url"].as_str().unwrap_or_default();
    let sha = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).unwrap_or_default().to_ascii_lowercase();
    let tam = a["size"].as_u64().unwrap_or(0);
    let bien = url.starts_with(descargas) && sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit())
        && (1..=MAX_INSTALADOR).contains(&tam);
    if !bien {
        return Err(Fallo::NoCoincide);
    }
    Ok(Some(Version { numero: etiqueta.trim_start_matches('v').into(), url: url.into(), tam, sha256: sha }))
}

pub fn buscar(o: &Origen) -> Result<Option<Version>, Fallo> {
    let mut d = Vec::new();
    red::bajar(&o.ultima, 2_000_000, &mut |x| {
        d.extend_from_slice(x);
        true
    })?;
    entender(&d, VERSION, &o.descargas)
}

/// Baja el instalador a `a`. Si algo no cuadra, no deja nada.
pub fn bajar(v: &Version, a: &Path, avance: &mut dyn FnMut(u8)) -> Result<(), Fallo> {
    let mut d: Vec<u8> = Vec::with_capacity(v.tam as usize);
    red::bajar(&v.url, v.tam, &mut |x| {
        d.extend_from_slice(x);
        avance((d.len() as u64 * 100 / v.tam).min(100) as u8);
        true
    })?;
    if d.len() as u64 != v.tam || red::sha256(&d).as_deref() != Some(&*v.sha256) {
        return Err(Fallo::NoCoincide);
    }
    std::fs::write(a, &d).map_err(|_| Fallo::NoInstalada)
}

#[cfg(windows)]
mod red {
    use super::{Fallo, VERSION};
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Networking::WinHttp::*;
    use windows_sys::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};

    fn w(t: &str) -> Vec<u16> {
        t.encode_utf16().chain([0]).collect()
    }

    struct Asa(*mut c_void);
    impl Asa {
        fn de(h: *mut c_void) -> Result<Self, Fallo> {
            if h.is_null() { Err(Fallo::SinRespuesta) } else { Ok(Self(h)) }
        }
    }
    impl Drop for Asa {
        fn drop(&mut self) {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }

    /// Pide una dirección con lo que ya trae Windows, que comprueba también el certificado.
    /// Falla si llegan más de `max` bytes.
    pub fn bajar(url: &str, max: u64, recibir: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), Fallo> {
        let (segura, resto) = match (url.strip_prefix("https://"), url.strip_prefix("http://")) {
            (Some(r), _) => (true, r),
            (_, Some(r)) => (false, r), // solo en las pruebas
            _ => return Err(Fallo::NoCoincide),
        };
        let (sitio, ruta) = resto.split_once('/').ok_or(Fallo::NoCoincide)?;
        let (nombre, puerto) = match sitio.split_once(':') {
            Some((n, p)) => (n, p.parse().map_err(|_| Fallo::NoCoincide)?),
            None => (sitio, if segura { 443u16 } else { 80 }),
        };
        let si = |r: i32| if r == 0 { Err(Fallo::SinRespuesta) } else { Ok(()) };
        // Seguro: los textos acaban en cero y las asas se cierran al salir, en orden inverso
        unsafe {
            let s = Asa::de(WinHttpOpen(w(&format!("betterWTU/{VERSION}")).as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))?;
            si(WinHttpSetTimeouts(s.0, 10_000, 10_000, 15_000, 20_000))?;
            let c = Asa::de(WinHttpConnect(s.0, w(nombre).as_ptr(), puerto, 0))?;
            let p = Asa::de(WinHttpOpenRequest(c.0, w("GET").as_ptr(), w(&format!("/{ruta}")).as_ptr(), null(), null(), null(),
                if segura { WINHTTP_FLAG_SECURE } else { 0 }))?;
            si(WinHttpSendRequest(p.0, null(), 0, null(), 0, 0, 0))?;
            si(WinHttpReceiveResponse(p.0, null_mut()))?;
            let (mut codigo, mut n) = (0u32, 4u32);
            si(WinHttpQueryHeaders(p.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), (&mut codigo as *mut u32).cast(), &mut n, null_mut()))?;
            if codigo != 200 {
                return Err(Fallo::SinRespuesta);
            }
            let (mut b, mut total) = (vec![0u8; 64 * 1024], 0u64);
            loop {
                let mut n = 0u32;
                si(WinHttpReadData(p.0, b.as_mut_ptr().cast(), b.len() as u32, &mut n))?;
                if n == 0 {
                    return Ok(());
                }
                total += n as u64;
                if total > max || !recibir(&b[..n as usize]) {
                    return Err(Fallo::NoCoincide);
                }
            }
        }
    }

    pub fn sha256(d: &[u8]) -> Option<String> {
        let mut h = [0u8; 32];
        // Seguro: los tamaños que se pasan son los de verdad
        let r = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, null(), 0, d.as_ptr(), d.len() as u32, h.as_mut_ptr(), 32) };
        (r == 0).then(|| h.iter().map(|b| format!("{b:02x}")).collect())
    }
}

#[cfg(not(windows))]
mod red {
    use super::Fallo;
    pub fn bajar(_: &str, _: u64, _: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), Fallo> {
        Err(Fallo::SinRespuesta)
    }
    pub fn sha256(_: &[u8]) -> Option<String> {
        None
    }
}

impl Version {
    /// Solo para dibujar el panel de muestra.
    pub fn de_muestra(n: &str) -> Self {
        Self { numero: n.into(), url: String::new(), tam: 1, sha256: String::new() }
    }
}

impl Origen {
    /// Solo para pruebas: un servidor en este mismo PC.
    pub fn local(puerto: u16) -> Self {
        Self { ultima: format!("http://127.0.0.1:{puerto}/latest"), descargas: format!("http://127.0.0.1:{puerto}/") }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn respuesta(tag: &str, url: &str, sha: &str, tam: u64) -> Vec<u8> {
        serde_json::json!({"tag_name": tag, "assets": [
            {"name": "betterWTU.exe", "browser_download_url": "https://x/otro", "digest": "sha256:0", "size": 1},
            {"name": INSTALADOR, "browser_download_url": url, "digest": sha, "size": tam},
        ]}).to_string().into_bytes()
    }

    #[test]
    fn solo_acepta_lo_que_debe() {
        let (sha, url) = (format!("sha256:{}", "aB".repeat(32)), format!("{DESCARGAS}v0.10.0/{INSTALADOR}"));
        let e = |tag: &str, url: &str, sha: &str, tam| entender(&respuesta(tag, url, sha, tam), "0.9.9", DESCARGAS);
        let v = e("v0.10.0", &url, &sha, 9).unwrap().unwrap();
        assert_eq!((&*v.numero, v.tam, &*v.sha256), ("0.10.0", 9, &*"ab".repeat(32)));
        // Ni la misma ni una anterior
        assert_eq!(e("v0.9.9", &url, &sha, 9), Ok(None));
        assert_eq!(e("v0.9.10", &url, &sha, 9).unwrap().unwrap().numero, "0.9.10");
        assert_eq!(e("v0.8.20", &url, &sha, 9), Ok(None));
        // De otro sitio, sin huella, con un tamaño imposible o con una etiqueta rara
        for r in [e("v1.0.0", "https://github.com/otro/betterWTU/releases/download/x", &sha, 9), e("v1.0.0", &url, "", 9), e("v1.0.0", &url, "sha256:zz", 9),
            e("v1.0.0", &url, &sha, 0), e("v1.0.0", &url, &sha, MAX_INSTALADOR + 1), e("v1.0", &url, &sha, 9), e("nueva", &url, &sha, 9)] {
            assert_eq!(r, Err(Fallo::NoCoincide));
        }
        assert_eq!(entender(b"<html>", "0.9.9", DESCARGAS), Err(Fallo::SinRespuesta));
        assert_eq!(entender(br#"{"message":"Not Found"}"#, "0.9.9", DESCARGAS), Err(Fallo::SinRespuesta));
        assert!(numeros(VERSION).is_some());
    }

    #[cfg(windows)]
    #[test]
    fn huella() {
        assert_eq!(red::sha256(b"abc").as_deref(), Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
    }
}
