//! Qué es cada archivo de la tarjeta y qué hay que hacer con él.

use crate::ptp::{u16_en, u32_en};
use chrono::NaiveDateTime;

#[derive(Clone, Debug, PartialEq)]
pub struct Archivo {
    pub nombre: String,
    /// Tamaño según la cámara. Vale u32::MAX si el archivo pasa de 4 GB.
    pub tam32: u32,
    /// `AAAAMMDDThhmmss`, tal como la da la cámara.
    pub fecha: String,
    pub carpeta: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tipo {
    // El orden es la prioridad: lo primero se copia antes.
    Foto,
    Proxy,
    Video,
    /// R3D, N-RAW o ProRes RAW: se queda en la tarjeta.
    Raw,
    Otro,
}

fn texto(d: &[u8], i: &mut usize) -> Option<String> {
    let n = *d.get(*i)? as usize * 2;
    let t = d.get(*i + 1..*i + 1 + n)?;
    *i += 1 + n;
    let u: Vec<u16> = t.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let s = String::from_utf16_lossy(&u);
    Some(s.split('\0').next().unwrap_or("").to_string())
}

impl Archivo {
    /// Interpreta la respuesta de GetObjectInfo.
    pub fn leer(d: &[u8]) -> Option<Self> {
        let mut i = 52;
        Some(Self {
            carpeta: u16_en(d, 4)? == 0x3001,
            tam32: u32_en(d, 8)?,
            nombre: texto(d, &mut i)?,
            fecha: texto(d, &mut i)?,
        })
    }

    pub fn ext(&self) -> String {
        self.nombre.rsplit_once('.').map(|(_, e)| e.to_ascii_uppercase()).unwrap_or_default()
    }

    pub fn raiz(&self) -> String {
        self.nombre.rsplit_once('.').map_or(&*self.nombre, |(r, _)| r).to_ascii_uppercase()
    }

    pub fn momento(&self) -> Option<NaiveDateTime> {
        NaiveDateTime::parse_from_str(self.fecha.get(..15)?, "%Y%m%dT%H%M%S").ok()
    }

    /// Con dos tarjetas, la misma foto sale dos veces y su fecha puede variar un segundo.
    pub fn es_el_mismo(&self, o: &Archivo) -> bool {
        self.nombre == o.nombre && self.tam32 == o.tam32 && fechas_iguales(&self.fecha, &o.fecha)
    }

    /// Un vídeo RAW y su proxy se llaman igual y tienen la misma fecha.
    fn es_pareja(&self, o: &Archivo) -> bool {
        self.raiz() == o.raiz() && fechas_iguales(&self.fecha, &o.fecha)
    }
}

pub fn fechas_iguales(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let f = |t: &str| NaiveDateTime::parse_from_str(t.get(..15)?, "%Y%m%dT%H%M%S").ok();
    matches!((f(a), f(b)), (Some(x), Some(y)) if (x - y).num_seconds().abs() <= 2)
}

/// Dice qué es `a`. `todos` debe incluir los archivos que se llaman igual sin la extensión.
pub fn clasificar(a: &Archivo, todos: &[&Archivo]) -> Tipo {
    let con = |exts: &[&str]| {
        todos.iter().any(|o| exts.contains(&&*o.ext()) && a.es_pareja(o))
    };
    match &*a.ext() {
        "JPG" | "JPEG" | "NEF" | "NRW" | "HIF" | "HEIF" | "TIF" | "TIFF" => Tipo::Foto,
        "R3D" | "NEV" => Tipo::Raw,
        "MP4" | "MOV" | "M4V" if con(&["R3D", "NEV"]) => Tipo::Proxy,
        // ProRes RAW: el original es .MOV y su proxy .MP4
        "MOV" if con(&["MP4"]) => Tipo::Raw,
        "MP4" if con(&["MOV"]) => Tipo::Proxy,
        "MP4" | "MOV" | "M4V" | "3GP" => Tipo::Video,
        _ => Tipo::Otro,
    }
}

/// La cámara envía en el orden en que se hicieron las fotos, pero no dice cuántas quedan. Según
/// la lista de la tarjeta: cuántas hay entre la anterior y esta, y cuántas después de esta.
/// Con los números reales de una Z5, los 14 bits bajos son el número de la foto (0: carpeta) y
/// los 4 altos distinguen el NEF de su JPG.
pub fn sitio_en_la_cola(lista: &[u32], antes: Option<u32>, esta: u32) -> Option<(usize, usize)> {
    let k = |h: u32| (h & 0x0FFF_FFFF, h);
    let fotos: Vec<_> = lista.iter().filter(|h| **h & 0x3FFF != 0).map(|h| k(*h)).collect();
    if !fotos.contains(&k(esta)) || antes.is_some_and(|a| k(a) >= k(esta)) {
        return None;
    }
    let en_medio = antes.map_or(0, |a| fotos.iter().filter(|x| **x > k(a) && **x < k(esta)).count());
    Some((en_medio, fotos.iter().filter(|x| **x > k(esta)).count()))
}

/// Lo que contesta la cámara cuando tiene algo que enviar: un byte, el número del archivo, su
/// ruta en la tarjeta, el tamaño y las fechas.
pub fn leer_envio(d: &[u8]) -> Option<(u32, Archivo)> {
    let mut i = 5;
    let ruta = texto(d, &mut i)?;
    let nombre = ruta.rsplit(['/', '\\']).next().filter(|n| !n.is_empty())?.to_string();
    let tam32 = u32_en(d, i)?;
    i += 4;
    Some((u32_en(d, 1)?, Archivo { nombre, tam32, fecha: texto(d, &mut i).unwrap_or_default(), carpeta: false }))
}

#[derive(Debug, Default)]
pub struct InfoCamara {
    pub ordenes: Vec<u16>,
    pub modelo: String,
    pub firmware: String,
    pub serie: String,
}

impl InfoCamara {
    pub fn leer(d: &[u8]) -> Option<Self> {
        let mut i = 8;
        texto(d, &mut i)?;
        i += 2;
        let mut listas = Vec::new();
        for _ in 0..5 {
            let n = u32_en(d, i)? as usize;
            i += 4;
            let l = d.get(i..i.checked_add(n.checked_mul(2)?)?)?;
            listas.push(l.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect());
            i += n * 2;
        }
        texto(d, &mut i)?; // fabricante
        Some(Self {
            ordenes: listas.swap_remove(0),
            modelo: texto(d, &mut i)?,
            firmware: texto(d, &mut i)?,
            serie: texto(d, &mut i).unwrap_or_default(),
        })
    }

    pub fn puede(&self, orden: u16) -> bool {
        self.ordenes.contains(&orden)
    }

    /// El modelo a secas: "NIKON DSC Z6_3" es "Z6_3" y "Z 5" es "Z5".
    fn corto(&self) -> String {
        let n = self.modelo.to_ascii_uppercase().replace("NIKON", "").replace(' ', "");
        n.trim_start_matches("DSC").trim_matches('_').to_string()
    }

    /// Z5, Z6, Z7 y Z50 originales: por Wi-Fi puede que no dejen leer la tarjeta.
    pub fn primera_generacion(&self) -> bool {
        matches!(&*self.corto(), "Z5" | "Z_5" | "Z6" | "Z_6" | "Z7" | "Z_7" | "Z50" | "Z_50")
    }

    /// Nombre para las personas: "Z6III", "Z5", "D700".
    pub fn bonito(&self) -> String {
        if crate::unidades::es_unidad(&self.modelo) {
            return self.modelo.clone();
        }
        let n = self.corto();
        let n = n.strip_prefix("Z_").map(|r| format!("Z{r}")).unwrap_or(n);
        let n = match n.split_once('_') {
            Some((m, "2")) => format!("{m}II"),
            Some((m, "3")) => format!("{m}III"),
            Some((m, "2C")) => format!("{m}IIC"),
            _ => n,
        };
        match &*n {
            "" => "Nikon".into(),
            "ZF" => "Zf".into(),
            "ZFC" => "Zfc".into(),
            _ => n,
        }
    }

    /// Identificador de esta cámara. El mismo por Wi-Fi y por cable.
    pub fn id(&self) -> Option<String> {
        (!self.serie.trim_matches(['0', ' ']).is_empty()).then(|| format!("{}#{}", self.modelo, self.serie))
    }
}

/// Por cable, el modelo y el número pueden venir escritos de otra forma ("NIKON DSC ZR", ceros
/// delante). Esto dice si dos identificadores son la misma cámara.
pub fn misma_camara(a: &str, b: &str) -> bool {
    let f = |t: &str| {
        let (m, s) = t.rsplit_once('#')?;
        let i = InfoCamara { modelo: m.into(), ..Default::default() };
        let s = s.trim().trim_start_matches('0').to_string();
        (!s.is_empty()).then(|| (i.bonito(), s))
    };
    a == b || f(a).is_some_and(|x| f(b) == Some(x))
}

/// Nombre de carpeta que ha escrito el usuario: admite tildes y eñes.
pub fn nombre_carpeta(n: &str) -> Option<String> {
    let s: String = n.chars().filter(|c| c.is_alphanumeric() || "._- ".contains(*c)).take(40).collect();
    let s = s.trim_matches(['.', ' ']).to_string();
    let ascii: String = s.chars().map(|c| if c.is_ascii() { c } else { 'x' }).collect();
    (!s.is_empty() && nombre_seguro(&ascii) == ascii).then_some(s)
}

/// Nunca hay que fiarse de un nombre que llega por la red.
pub fn nombre_seguro(n: &str) -> String {
    let mut s: String = n
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || "._- ".contains(c) { c } else { '_' })
        .take(120)
        .collect();
    s = s.trim_matches(['.', ' ']).to_string();
    let base = s.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    let reservado = matches!(&*base, "CON" | "PRN" | "AUX" | "NUL")
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && base.ends_with(|c: char| c.is_ascii_digit()));
    if s.is_empty() || reservado {
        s = format!("archivo_{s}");
    }
    s
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn a(nombre: &str, fecha: &str) -> Archivo {
        Archivo { nombre: nombre.into(), tam32: 10, fecha: fecha.into(), carpeta: false }
    }

    #[test]
    fn cuantas_quedan_por_enviar() {
        // Números reales de una Z5: DSC_1525, 1526, 1528 (la 1527 está borrada) y 1549, y una carpeta
        let l = [0x1919_0000, 0x1919_45F5, 0x1919_45F6, 0x1919_45F8, 0x1919_460D];
        assert_eq!(sitio_en_la_cola(&l, None, 0x1919_45F5), Some((0, 3)));
        assert_eq!(sitio_en_la_cola(&l, Some(0x1919_45F6), 0x1919_45F8), Some((0, 1)));
        assert_eq!(sitio_en_la_cola(&l, Some(0x1919_45F5), 0x1919_460D), Some((2, 0)));
        assert_eq!(sitio_en_la_cola(&l, None, 0x1919_4700), None);
        assert_eq!(sitio_en_la_cola(&l, Some(0x1919_460D), 0x1919_45F5), None);
        // NEF y JPG de la misma foto van seguidos
        let l = [0x1919_4001, 0x1919_4002, 0x2919_4001, 0x2919_4002];
        assert_eq!(sitio_en_la_cola(&l, Some(0x1919_4001), 0x2919_4001), Some((0, 2)));
    }

    #[test]
    fn distingue_proxies() {
        let v = [
            a("DSC_0001.R3D", "20261223T110941"),
            a("DSC_0001.MP4", "20261223T110941"),
            a("DSC_0002.MOV", "20261223T110941"),
            a("DSC_0003.MOV", "20261223T110941"),
            a("DSC_0003.MP4", "20261223T110942"),
            a("DSC_0004.NEF", "20261223T110941"),
            // Mismo número de otro día: no es pareja de nadie
            a("DSC_0002.MP4", "20250101T000000"),
        ];
        let t: Vec<&Archivo> = v.iter().collect();
        let r: Vec<Tipo> = v.iter().map(|x| clasificar(x, &t)).collect();
        use Tipo::*;
        assert_eq!(r, [Raw, Proxy, Video, Raw, Proxy, Foto, Video]);
    }

    #[test]
    fn la_misma_foto_en_dos_tarjetas() {
        // Fechas reales de DSC_0329.NEF en la ZR
        assert!(a("X.NEF", "20261223T111338").es_el_mismo(&a("X.NEF", "20261223T111339")));
        assert!(!a("X.NEF", "20261223T111338").es_el_mismo(&a("X.NEF", "20261223T111345")));
        assert!(a("X.NEF", "").es_el_mismo(&a("X.NEF", "")));
    }

    #[test]
    fn nombres_peligrosos() {
        for n in ["../../a.jpg", "C:\\x.jpg", "..", "", "CON.JPG", "com1.nef", "a\0b", "ñ/ñ"] {
            let s = nombre_seguro(n);
            assert!(!s.is_empty() && !s.contains(['/', '\\', ':', '\0']) && !s.starts_with('.'));
        }
        assert_eq!(nombre_seguro("DSC_0328.MP4"), "DSC_0328.MP4");
        assert_eq!(nombre_seguro("CON.JPG"), "archivo_CON.JPG");
        assert_eq!(nombre_carpeta(" Cámara / de niño. "), Some("Cámara  de niño".into()));
        assert!(nombre_carpeta("../..").is_none() && nombre_carpeta("NUL").is_none());
    }

    #[test]
    fn datos_rotos_no_lo_tumban() {
        for n in 0..80 {
            Archivo::leer(&vec![0xFF; n]);
            InfoCamara::leer(&vec![0xFF; n]);
        }
    }

    #[test]
    fn la_misma_camara_por_cable_y_por_wifi() {
        assert!(misma_camara("ZR#1234567", "NIKON DSC ZR#0000001234567") && misma_camara("Z 5#1", "NIKON DSC Z 5#1"));
        assert!(!misma_camara("ZR#1", "ZR#2") && !misma_camara("ZR#1", "Z5#1") && !misma_camara("ZR#0", "ZR#"));
        let b = |m: &str| InfoCamara { modelo: m.into(), ..Default::default() }.bonito();
        assert_eq!([b("ZR"), b("NIKON DSC Z6_3"), b("Z_5"), b("Z5_2C"), b("NIKON D700"), b("Z f")].join(" "), "ZR Z6III Z5 Z5IIC D700 Zf");
    }
}
