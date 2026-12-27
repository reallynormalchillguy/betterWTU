//! Textos en español e inglés.

use chrono::{DateTime, Local};
use std::sync::atomic::{AtomicBool, Ordering};

static INGLES: AtomicBool = AtomicBool::new(false);

pub fn poner_idioma(ingles: bool) {
    INGLES.store(ingles, Ordering::Relaxed);
}

pub fn en_ingles() -> bool {
    INGLES.load(Ordering::Relaxed)
}

pub fn tr(es: &'static str, en: &'static str) -> &'static str {
    if en_ingles() { en } else { es }
}

pub fn tamano(n: u64) -> String {
    let t = match n {
        100_000_000_000.. => format!("{:.0} GB", n as f64 / 1e9),
        1_000_000_000.. => format!("{:.1} GB", n as f64 / 1e9),
        _ => format!("{:.0} MB", (n as f64 / 1e6).max(1.0)),
    };
    let t = t.replace(".0 ", " ");
    if en_ingles() { t } else { t.replace('.', ",") }
}

fn uno(n: u64, es: [&str; 2], en: [&str; 2]) -> String {
    let p = if en_ingles() { en } else { es };
    format!("{n} {}", p[(n != 1) as usize])
}

pub fn fotos_y_videos(f: usize, v: usize) -> String {
    let y = tr(" y ", " and ");
    let f_ = uno(f as u64, ["foto", "fotos"], ["photo", "photos"]);
    let v_ = uno(v as u64, ["vídeo", "vídeos"], ["video", "videos"]);
    let t = match (f, v) {
        (0, 0) => return String::new(),
        (_, 0) => f_,
        (0, _) => v_,
        _ => format!("{f_}{y}{v_}"),
    };
    format!("{t}{}", tr(" hoy", " today"))
}

/// "3 vídeos R3D". Si hay de varias clases, "3 vídeos RAW".
pub fn videos_raw(l: &[&crate::motor::Raw]) -> String {
    let r3d = l.iter().all(|r| r.nombre.to_ascii_uppercase().ends_with(".R3D"));
    let c = if r3d { "R3D" } else { "RAW" };
    let n = l.len();
    if en_ingles() {
        format!("{n} {c} video{}", if n == 1 { "" } else { "s" })
    } else {
        format!("{n} vídeo{} {c}", if n == 1 { "" } else { "s" })
    }
}

/// "La ZR", pero "Mi cámara" sin artículo: a los nombres propios no les pega.
pub fn la(n: &str) -> String {
    let modelo = n.starts_with(['Z', 'D']) && n.len() <= 8 && !n[1..].chars().any(|c| c.is_lowercase() && c != 'f' && c != 'c');
    if modelo && !en_ingles() { format!("La {n}") } else { n.to_string() }
}

/// "20261223T111338" -> "23/12 11:13"
pub fn dia_y_hora(f: &str) -> String {
    match (f.get(4..6), f.get(6..8), f.get(9..11), f.get(11..13)) {
        (Some(mes), Some(dia), Some(h), Some(m)) => format!("{dia}/{mes} {h}:{m}"),
        _ => String::new(),
    }
}

pub fn archivos(n: usize) -> String {
    uno(n as u64, ["archivo", "archivos"], ["file", "files"])
}

pub fn duracion(s: u64) -> String {
    match s {
        0..=59 => uno(s.max(1), ["segundo", "segundos"], ["second", "seconds"]),
        60..=3599 => uno((s + 30) / 60, ["minuto", "minutos"], ["minute", "minutes"]),
        _ => format!("{} h {} min", s / 3600, s % 3600 / 60),
    }
}

pub fn quedan(s: u64) -> String {
    let d = duracion(s);
    if en_ingles() {
        format!("{d} left")
    } else if d.starts_with("1 ") {
        format!("Queda {d}")
    } else {
        format!("Quedan {d}")
    }
}

/// "hoy a las 14:32", "ayer" o "el 12/12"
pub fn cuando(t: i64) -> String {
    let Some(d) = DateTime::from_timestamp(t, 0).map(|d| d.with_timezone(&Local)) else { return String::new() };
    match (Local::now().date_naive() - d.date_naive()).num_days() {
        0 => format!("{}{}", tr("las ", ""), d.format("%H:%M")),
        1 => tr("ayer", "yesterday").into(),
        _ => format!("{}{}", tr("el ", ""), d.format("%d/%m")),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn frases() {
        assert_eq!([la("ZR"), la("Z5II"), la("ZR 2"), la("Zf"), la("Mi ZR"), la("Dolores")].join("|"), "La ZR|La Z5II|La ZR 2|La Zf|Mi ZR|Dolores");
        assert_eq!((tamano(48_000_000_000), tamano(1_840_000_000), tamano(212_000_000_000)), ("48 GB".into(), "1,8 GB".into(), "212 GB".into()));
        assert_eq!((quedan(1), quedan(22), quedan(60), quedan(7300)), ("Queda 1 segundo".into(), "Quedan 22 segundos".into(), "Queda 1 minuto".into(), "Quedan 2 h 1 min".into()));
        assert_eq!((fotos_y_videos(1, 0), fotos_y_videos(24, 3)), ("1 foto hoy".into(), "24 fotos y 3 vídeos hoy".into()));
    }
}
