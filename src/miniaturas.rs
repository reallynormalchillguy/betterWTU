//! Sacar la vista previa que ya viene dentro de cada archivo, sin revelar el RAW.

use crate::pintor::Img;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

/// Un JPEG y cómo hay que girarlo (valor EXIF, de 1 a 8).
#[derive(Clone)]
pub struct Jpeg {
    pub datos: Vec<u8>,
    pub giro: u8,
}

/// Por encima de esto, abrir la imagen gastaría demasiada memoria.
const MAX_PIXELES: usize = 14_000_000;
const MAX_BYTES: u64 = 24 * 1024 * 1024;

/// Lector de TIFF, que es lo que hay dentro de los NEF y del EXIF.
struct Tiff<'a, F: Read + Seek> {
    f: &'a mut F,
    /// Dónde empieza dentro del archivo
    base: u64,
    grande: bool,
}

impl<F: Read + Seek> Tiff<'_, F> {
    fn leer(&mut self, en: u64, n: usize) -> Option<Vec<u8>> {
        let mut b = vec![0; n];
        self.f.seek(SeekFrom::Start(self.base.checked_add(en)?)).ok()?;
        self.f.read_exact(&mut b).ok()?;
        Some(b)
    }
    fn n16(&self, b: &[u8]) -> u32 {
        let x = [b[0], b[1]];
        (if self.grande { u16::from_be_bytes(x) } else { u16::from_le_bytes(x) }) as u32
    }
    fn n32(&self, b: &[u8]) -> u32 {
        let x = [b[0], b[1], b[2], b[3]];
        if self.grande { u32::from_be_bytes(x) } else { u32::from_le_bytes(x) }
    }
    fn abrir(f: &mut F, base: u64) -> Option<Tiff<'_, F>> {
        let mut t = Tiff { f, base, grande: false };
        let c = t.leer(0, 4)?;
        t.grande = match &c[..] {
            b"II*\0" => false,
            b"MM\0*" => true,
            _ => return None,
        };
        Some(t)
    }
    /// Etiquetas de un directorio: (etiqueta, tipo, cuántos, 4 bytes de valor). Y el siguiente.
    fn directorio(&mut self, en: u64) -> Option<(Vec<(u32, u32, u32, [u8; 4])>, u64)> {
        let c = self.leer(en, 2)?;
        let n = self.n16(&c) as usize;
        let b = self.leer(en + 2, n * 12 + 4)?;
        let l = b[..n * 12].chunks_exact(12)
            .map(|e| (self.n16(e), self.n16(&e[2..]), self.n32(&e[4..]), [e[8], e[9], e[10], e[11]]))
            .collect();
        Some((l, self.n32(&b[n * 12..]) as u64))
    }

    /// Todas las imágenes JPEG de dentro: (posición en el archivo, bytes). Y el giro.
    fn imagenes(&mut self) -> (Vec<(u64, u64)>, u8) {
        let (mut sale, mut giro) = (Vec::new(), 1);
        let Some(c) = self.leer(4, 4) else { return (sale, giro) };
        let mut cola = vec![(self.n32(&c) as u64, true)];
        let mut vueltas = 0;
        while let Some((en, seguir)) = cola.pop() {
            vueltas += 1;
            if en == 0 || vueltas > 16 {
                continue;
            }
            let Some((l, otro)) = self.directorio(en) else { continue };
            if seguir {
                cola.push((otro, true));
            }
            let (mut desde, mut largo) = ([None; 2], [None; 2]);
            for (etiqueta, tipo, n, v) in l {
                let valor = if tipo == 3 { self.n16(&v) } else { self.n32(&v) } as u64;
                match etiqueta {
                    0x112 if vueltas == 1 && (1..=8).contains(&valor) => giro = valor as u8,
                    0x201 => desde[0] = Some(valor),
                    0x202 => largo[0] = Some(valor),
                    0x111 if n == 1 => desde[1] = Some(valor),
                    0x117 if n == 1 => largo[1] = Some(valor),
                    0x14A if n == 1 => cola.push((valor, false)),
                    0x14A if n <= 8 => {
                        if let Some(b) = self.leer(valor, n as usize * 4) {
                            cola.extend(b.chunks_exact(4).map(|c| (self.n32(c) as u64, false)));
                        }
                    }
                    _ => {}
                }
            }
            for (d, l) in desde.into_iter().zip(largo) {
                if let (Some(d), Some(l)) = (d, l) {
                    sale.push((self.base + d, l));
                }
            }
        }
        (sale, giro)
    }
}

/// Ancho y alto de un JPEG normal. None si no lo es: los RAW llevan otro tipo de JPEG.
fn medidas(d: &[u8]) -> Option<(usize, usize)> {
    if !d.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut i = 2;
    while i + 9 < d.len() {
        if d[i] != 0xFF {
            return None;
        }
        let m = d[i + 1];
        if m == 0xFF {
            i += 1;
            continue;
        }
        if matches!(m, 0xC0..=0xC2) {
            let n = |j: usize| u16::from_be_bytes([d[j], d[j + 1]]) as usize;
            return Some((n(i + 7), n(i + 5)));
        }
        if matches!(m, 0xC3 | 0xDA | 0xD9) {
            return None;
        }
        i += 2 + u16::from_be_bytes([d[i + 2], d[i + 3]]) as usize;
    }
    None
}

/// En un JPG de cámara: dónde está el EXIF y las vistas previas añadidas al final (formato MPF).
fn partes_de_jpg(f: &mut File) -> Option<(Option<u64>, Vec<(u64, u64)>)> {
    let largo = f.metadata().ok()?.len();
    let (mut exif, mut sale, mut i) = (None, Vec::new(), 2u64);
    for _ in 0..64 {
        let mut c = [0u8; 4];
        f.seek(SeekFrom::Start(i)).ok()?;
        f.read_exact(&mut c).ok()?;
        if c[0] != 0xFF || c[1] == 0xDA {
            break;
        }
        let n = u16::from_be_bytes([c[2], c[3]]) as u64;
        let mut m = [0u8; 6];
        if n >= 8 {
            f.read_exact(&mut m).ok()?;
        }
        if c[1] == 0xE1 && &m == b"Exif\0\0" {
            exif = Some(i + 10);
        }
        if c[1] == 0xE2 && &m[..4] == b"MPF\0" {
            let base = i + 8;
            if let Some(mut t) = Tiff::abrir(f, base) {
                let en = t.leer(4, 4).map(|c| t.n32(&c) as u64)?;
                for (e, _, n, v) in t.directorio(en)?.0 {
                    if e == 0xB002 {
                        let desde = t.n32(&v) as u64;
                        let b = t.leer(desde, (n as usize).min(16 * 16))?;
                        for x in b.chunks_exact(16) {
                            let (l, d) = (t.n32(&x[4..]) as u64, t.n32(&x[8..]) as u64);
                            // La primera es la propia foto y su posición vale 0
                            sale.push(if d == 0 { (0, l) } else { (base + d, l) });
                        }
                    }
                }
            }
        }
        i += 2 + n;
    }
    if sale.is_empty() {
        sale.push((0, largo));
    }
    Some((exif, sale))
}

/// Los vídeos de Nikon guardan una foto pequeña en su índice.
fn de_video(f: &mut File) -> Option<Vec<u8>> {
    let (largo, mut i) = (f.metadata().ok()?.len(), 0u64);
    for _ in 0..64 {
        let mut c = [0u8; 16];
        if i + 16 > largo {
            return None;
        }
        f.seek(SeekFrom::Start(i)).ok()?;
        f.read_exact(&mut c).ok()?;
        let mut n = u32::from_be_bytes(c[..4].try_into().unwrap()) as u64;
        if n == 1 {
            n = u64::from_be_bytes(c[8..].try_into().unwrap());
        }
        if &c[4..8] == b"moov" && n < MAX_BYTES {
            let mut b = vec![0; n as usize];
            f.seek(SeekFrom::Start(i)).ok()?;
            f.read_exact(&mut b).ok()?;
            // Las dos posibles: vista previa y miniatura
            return [b"NCVW", b"NCTH"].iter().find_map(|q| {
                let p = b.windows(4).position(|w| w == *q)?;
                let n = u32::from_be_bytes(b.get(p.checked_sub(4)?..p)?.try_into().ok()?) as usize;
                let j = b.get(p + 4..p - 4 + n)?;
                medidas(j).map(|_| j.to_vec())
            });
        }
        if n < 8 {
            return None;
        }
        i = i.checked_add(n)?;
    }
    None
}

/// Busca en el archivo la vista previa más pequeña que llegue a `ancho`; si ninguna llega, la mayor.
/// Funciona también con un archivo a medio copiar, si esa parte ya ha llegado.
pub fn extraer(ruta: &Path, ext: &str, ancho: usize) -> Option<Jpeg> {
    let mut f = File::open(ruta).ok()?;
    let (sitios, giro) = match ext {
        "NEF" | "NRW" | "TIF" | "TIFF" => Tiff::abrir(&mut f, 0)?.imagenes(),
        "JPG" | "JPEG" => {
            let (exif, mut v) = partes_de_jpg(&mut f)?;
            let mut giro = 1;
            if let Some(mut t) = exif.and_then(|b| Tiff::abrir(&mut f, b)) {
                let (mini, g) = t.imagenes();
                v.extend(mini);
                giro = g;
            }
            (v, giro)
        }
        "MOV" | "MP4" | "M4V" | "3GP" => return de_video(&mut f).map(|datos| Jpeg { datos, giro: 1 }),
        _ => return None,
    };
    let fin = f.metadata().ok()?.len();
    let mut mejor: Option<(usize, (u64, u64))> = None;
    for (d, l) in sitios {
        if l < 100 || l > MAX_BYTES || d.checked_add(l)? > fin {
            continue;
        }
        let mut c = vec![0; l.min(65536 * 2) as usize];
        if f.seek(SeekFrom::Start(d)).is_err() || f.read_exact(&mut c).is_err() {
            continue;
        }
        let Some((w, h)) = medidas(&c) else { continue };
        if w * h > MAX_PIXELES {
            continue;
        }
        let gana = match mejor {
            None => true,
            Some((m, _)) if m >= ancho => w >= ancho && w < m,
            Some((m, _)) => w > m,
        };
        if gana {
            mejor = Some((w, (d, l)));
        }
    }
    let (_, (d, l)) = mejor?;
    let mut datos = vec![0; l as usize];
    f.seek(SeekFrom::Start(d)).ok()?;
    f.read_exact(&mut datos).ok()?;
    Some(Jpeg { datos, giro })
}

/// Abre el JPEG y lo deja recortado y reducido justo a la medida pedida.
pub fn preparar(j: &Jpeg, w: usize, h: usize) -> Option<Img> {
    let (iw, ih) = medidas(&j.datos)?;
    if iw * ih > MAX_PIXELES || iw < 8 || ih < 8 || w == 0 || h == 0 {
        return None;
    }
    let o = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut dec = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(&j.datos[..]), o);
    let px = dec.decode().ok()?;
    let inf = dec.info()?;
    let (iw, ih) = (inf.width as usize, inf.height as usize);
    if px.len() < iw * ih * 3 {
        return None;
    }
    // Las miniaturas de 160x120 llevan franjas negras arriba y abajo: la foto es 3:2
    let (y0, iha) = if iw * 3 == ih * 4 && iw <= 640 { let q = iw * 2 / 3; ((ih - q) / 2, q) } else { (0, ih) };
    let girada = j.giro >= 5;
    let (gw, gh) = if girada { (iha, iw) } else { (iw, iha) };
    // Trozo de la foto que se ve, manteniendo las proporciones
    let k = (gw as f32 / w as f32).min(gh as f32 / h as f32);
    let (cw, ch) = (w as f32 * k, h as f32 * k);
    let (cx, cy) = ((gw as f32 - cw) / 2.0, (gh as f32 - ch) / 2.0);
    let punto = |x: usize, y: usize| -> [f32; 3] {
        let (x, y) = (x.min(gw - 1), y.min(gh - 1));
        let (a, b) = match j.giro {
            2 => (iw - 1 - x, y),
            3 => (iw - 1 - x, iha - 1 - y),
            4 => (x, iha - 1 - y),
            5 => (y, x),
            6 => (y, iha - 1 - x),
            7 => (iw - 1 - y, iha - 1 - x),
            8 => (iw - 1 - y, x),
            _ => (x, y),
        };
        let i = ((b + y0) * iw + a) * 3;
        [px[i] as f32, px[i + 1] as f32, px[i + 2] as f32]
    };
    let mut sale = Vec::with_capacity(w * h);
    // Al reducir, media de varios puntos; al ampliar, mezcla de los cuatro vecinos
    let n = (k.ceil() as usize).clamp(1, 6);
    for y in 0..h {
        for x in 0..w {
            let mut s = [0f32; 3];
            for j in 0..n {
                for i in 0..n {
                    let fx = (cx + (x as f32 + (i as f32 + 0.5) / n as f32) * k - 0.5).max(0.0);
                    let fy = (cy + (y as f32 + (j as f32 + 0.5) / n as f32) * k - 0.5).max(0.0);
                    let (x0, y0) = (fx as usize, fy as usize);
                    let (u, v) = (fx - x0 as f32, fy - y0 as f32);
                    let c = [punto(x0, y0), punto(x0 + 1, y0), punto(x0, y0 + 1), punto(x0 + 1, y0 + 1)];
                    for (q, s) in s.iter_mut().enumerate() {
                        *s += (c[0][q] * (1.0 - u) + c[1][q] * u) * (1.0 - v)
                            + (c[2][q] * (1.0 - u) + c[3][q] * u) * v;
                    }
                }
            }
            let m = (n * n) as f32;
            let c = s.map(|v| (v / m + 0.5) as u32);
            sale.push(0xFF00_0000 | c[0] << 16 | c[1] << 8 | c[2]);
        }
    }
    Some(Img { w, h, px: sale })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// JPEG mínimo que solo sirve para leer sus medidas.
    fn falso(w: u16, h: u16, marca: u8, n: usize) -> Vec<u8> {
        let mut d = vec![0xFF, 0xD8, 0xFF, marca, 0, 11, 8];
        d.extend(h.to_be_bytes());
        d.extend(w.to_be_bytes());
        d.resize(n, 7);
        d
    }

    fn nef(giro: u16) -> Vec<u8> {
        // IFD0 con miniatura y dos subdirectorios: vista previa y RAW (JPEG sin pérdidas)
        let mut d = b"MM\0*\0\0\0\x08".to_vec();
        let e = |t: u16, k: u16, n: u32, v: u32| {
            let mut b = [t.to_be_bytes(), k.to_be_bytes()].concat();
            b.extend(n.to_be_bytes());
            b.extend(if k == 3 { [(v as u16).to_be_bytes(), [0, 0]].concat() } else { v.to_be_bytes().to_vec() });
            b
        };
        d.extend(4u16.to_be_bytes());
        for x in [e(0x111, 4, 1, 1000), e(0x112, 3, 1, giro as u32), e(0x117, 4, 1, 200), e(0x14A, 4, 2, 100)] {
            d.extend(x);
        }
        d.extend([0; 4]);
        d.resize(100, 0);
        d.extend(300u32.to_be_bytes());
        d.extend(400u32.to_be_bytes());
        for (en, desde, n) in [(300, 2000, 500), (400, 3000, 900)] {
            d.resize(en, 0);
            d.extend(2u16.to_be_bytes());
            d.extend(e(0x201, 4, 1, desde));
            d.extend(e(0x202, 4, 1, n));
            d.extend([0; 4]);
        }
        for (en, j) in [(1000, falso(160, 120, 0xC0, 200)), (2000, falso(1620, 1080, 0xC0, 500)), (3000, falso(6048, 4032, 0xC3, 900))] {
            d.resize(en, 0);
            d.extend(j);
        }
        d
    }

    #[test]
    fn vista_previa_de_un_nef() {
        let r = std::env::temp_dir().join(format!("mini_{}.NEF", std::process::id()));
        let d = nef(6);
        std::fs::write(&r, &d).unwrap();
        let j = extraer(&r, "NEF", 480).unwrap();
        assert_eq!((medidas(&j.datos), j.giro), (Some((1620, 1080)), 6));
        assert_eq!(medidas(&extraer(&r, "NEF", 100).unwrap().datos), Some((160, 120)));
        // A medio copiar: la que haya llegado. Y nunca se cae con un archivo roto
        std::fs::write(&r, &d[..2100]).unwrap();
        assert_eq!(medidas(&extraer(&r, "NEF", 480).unwrap().datos), Some((160, 120)));
        for n in (0..d.len()).step_by(7) {
            std::fs::write(&r, &d[..n]).unwrap();
            for e in ["NEF", "JPG", "MOV"] {
                extraer(&r, e, 480);
            }
        }
        let _ = std::fs::remove_file(r);
    }
}
