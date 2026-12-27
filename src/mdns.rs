//! Buscar cámaras: se anuncian en la red por mDNS como `_ptp._tcp.local`.

use socket2::{Domain, Protocol, Socket, Type};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const SERVICIO: &str = "_ptp._tcp.local";
const DESTINO: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(224, 0, 0, 251)), 5353);

#[derive(Clone, Debug, PartialEq)]
pub struct Anuncio {
    /// Nombre completo del anuncio. Identifica a la cámara; puede llevar el número de serie.
    pub instancia: String,
    pub dir: SocketAddr,
    /// La cámara está en la pantalla de emparejar.
    pub empareja: bool,
}

fn pregunta() -> Vec<u8> {
    let mut q = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for p in SERVICIO.split('.') {
        q.push(p.len() as u8);
        q.extend_from_slice(p.as_bytes());
    }
    q.extend_from_slice(&[0, 0, 12, 0x80, 1]); // PTR, respuesta directa
    q
}

fn nombre(d: &[u8], mut i: usize) -> Option<(String, usize)> {
    let (mut partes, mut fin) = (Vec::new(), None);
    for _ in 0..128 {
        let n = *d.get(i)? as usize;
        if n == 0 {
            return Some((partes.join("."), fin.unwrap_or(i + 1)));
        }
        if n & 0xC0 == 0xC0 {
            fin.get_or_insert(i + 2);
            i = ((n & 0x3F) << 8) | *d.get(i + 1)? as usize;
            continue;
        }
        partes.push(String::from_utf8_lossy(d.get(i + 1..i + 1 + n)?).into_owned());
        i += 1 + n;
    }
    None
}

/// Saca los anuncios de cámaras de un paquete. Si está roto, devuelve lo que haya entendido.
pub fn interpretar(d: &[u8], ip: IpAddr, puerto: u16) -> Vec<Anuncio> {
    let mut sale = Vec::new();
    let _ = (|| -> Option<()> {
        let n = |i: usize| Some(u16::from_be_bytes([*d.get(i)?, *d.get(i + 1)?]) as usize);
        let (preguntas, registros) = (n(4)?, n(6)? + n(8)? + n(10)?);
        let mut i = 12;
        for _ in 0..preguntas {
            i = nombre(d, i)?.1 + 4;
        }
        for _ in 0..registros {
            let (quien, j) = nombre(d, i)?;
            let (tipo, largo) = (n(j)?, n(j + 8)?);
            let datos = d.get(j + 10..j + 10 + largo)?;
            i = j + 10 + largo;
            let Some(instancia) = quien.strip_suffix(&format!(".{SERVICIO}")) else { continue };
            if tipo != 16 {
                continue; // solo interesa el registro TXT, que dice el estado
            }
            let (mut k, mut empareja) = (0, false);
            while k < datos.len() {
                let n = datos[k] as usize;
                let t = datos.get(k + 1..k + 1 + n)?;
                empareja |= t == b"apps=PAIR";
                k += 1 + n;
            }
            sale.push(Anuncio {
                instancia: instancia.to_string(),
                dir: SocketAddr::new(ip, puerto),
                empareja,
            });
        }
        Some(())
    })();
    sale
}

fn abrir(ip: Ipv4Addr) -> std::io::Result<UdpSocket> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.bind(&SocketAddr::from((ip, 0)).into())?;
    s.set_multicast_if_v4(&ip)?;
    s.set_nonblocking(true)?;
    Ok(s.into())
}

/// Pregunta en todas las redes del PC y espera respuestas durante un rato.
pub fn buscar(tiempo: Duration, parar: &AtomicBool) -> Vec<Anuncio> {
    let ips: Vec<Ipv4Addr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.ip() {
            IpAddr::V4(v) if !v.is_loopback() => Some(v),
            _ => None,
        })
        .collect();
    let sockets: Vec<UdpSocket> = ips.into_iter().filter_map(|ip| abrir(ip).ok()).collect();
    let mut vistas: HashMap<String, Anuncio> = HashMap::new();
    let (inicio, q, mut buf) = (Instant::now(), pregunta(), [0u8; 9000]);
    let mut siguiente = inicio;
    while inicio.elapsed() < tiempo && !parar.load(Ordering::Relaxed) {
        if Instant::now() >= siguiente {
            siguiente += Duration::from_millis(700);
            for s in &sockets {
                let _ = s.send_to(&q, DESTINO);
            }
        }
        for s in &sockets {
            while let Ok((n, de)) = s.recv_from(&mut buf) {
                for a in interpretar(&buf[..n], de.ip(), crate::ptp::PUERTO) {
                    vistas.insert(a.instancia.clone(), a);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    vistas.into_values().collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn paquete(inst: &str, apps: &str) -> Vec<u8> {
        let mut q = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0];
        q.push(inst.len() as u8);
        q.extend_from_slice(inst.as_bytes());
        for p in SERVICIO.split('.') {
            q.push(p.len() as u8);
            q.extend_from_slice(p.as_bytes());
        }
        let txt = format!("apps={apps}");
        q.extend_from_slice(&[0, 0, 16, 0x80, 1, 0, 0, 0, 120, 0, txt.len() as u8 + 1]);
        q.push(txt.len() as u8);
        q.extend_from_slice(txt.as_bytes());
        q
    }

    #[test]
    fn entiende_anuncios_y_no_se_cae_con_basura() {
        let ip = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5));
        let p = paquete("NIKON_ZR_123", "PAIR");
        let a = interpretar(&p, ip, 15740);
        assert_eq!(a.len(), 1);
        assert!(a[0].empareja && a[0].instancia == "NIKON_ZR_123");
        assert!(!interpretar(&paquete("X", "$DSC"), ip, 1)[0].empareja);
        for k in 0..p.len() {
            interpretar(&p[..k], ip, 1);
        }
        interpretar(&[0xC0, 0x0C].repeat(50), ip, 1);
    }
}
