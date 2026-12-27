//! Dibuja todas las pantallas en imágenes, sin Windows: cargo run --release --example pantallas -- SALIDA FOTOS
use betterwtu::estado::{Central, Que};
use betterwtu::miniaturas::{extraer, preparar};
use betterwtu::motor::{Datos, EstadoRaw, Fase, Interfaz, Raw};
use betterwtu::panel::*;
use betterwtu::pintor::{Letras, Lienzo, Peso};
use betterwtu::registro::Ajustes;
use fontdue::{Font, FontSettings};
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Inter([Font; 3]);
impl Letras for Inter {
    fn ancho(&mut self, t: &str, tam: f32, p: Peso) -> f32 {
        t.chars().map(|c| self.0[p as usize].metrics(c, tam).advance_width).sum()
    }
}
fn guardar(r: &Path, px: &[u32], w: usize, h: usize) {
    let mut e = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(r).unwrap()), w as u32, h as u32);
    e.set_color(png::ColorType::Rgb);
    let d: Vec<u8> = px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
    e.write_header().unwrap().write_image_data(&d).unwrap();
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (sale, fotos) = (PathBuf::from(&a[1]), PathBuf::from(&a[2]));
    std::fs::create_dir_all(&sale).unwrap();
    let f = |n: &str| Font::from_bytes(std::fs::read(format!("/usr/share/fonts/opentype/inter/Inter-{n}.otf")).unwrap(), FontSettings::default()).unwrap();
    let mut le = Inter([f("Regular"), f("Medium"), f("SemiBold")]);
    let escala: f32 = a.get(3).and_then(|e| e.parse().ok()).unwrap_or(1.0);
    let m = |v: f32| (v * escala).round() as usize;
    let mut rutas: Vec<PathBuf> = std::fs::read_dir(&fotos).unwrap().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "jpg")).collect();
    rutas.sort();
    let grande = preparar(&extraer(&rutas[0], "JPG", m(360.0)).unwrap(), m(FOTO.0), m(FOTO.1)).unwrap();
    let mut ultimas: Vec<_> = rutas.iter().map(|r| (r.clone(), extraer(r, "JPG", 60).and_then(|j| preparar(&j, m(TIRA.0), m(TIRA.1))))).collect();
    ultimas.insert(3, ("V.MOV".into(), None));

    let ip = std::net::IpAddr::from([192, 168, 0, 79]);
    let nuevo = |n: &str| {
        let d = sale.join(format!("datos_{n}"));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let aj = Ajustes::abrir(&d.join("a.json"), &[]).unwrap();
        (Arc::new(Central::nueva(&d.join("i.txt"), Box::new(|| {}))), aj)
    };
    for (idioma, claro) in [("es", false), ("es", true), ("en", false), ("en", true)] {
        let tema = if claro { "claro" } else { "oscuro" };
        betterwtu::textos::poner_idioma(idioma == "en");
        let mut n = 0;
        let mut pintar = |c: &Central, aj: &Ajustes, foto: bool, red: bool, p: &mut Panel| {
            n += 1;
            let e = c.estado.lock().unwrap();
            let v = Vista { e: &e, aj, carpeta: if idioma == "en" { "Pictures\\Nikon" } else { "Imágenes\\Nikon" }.into(), hoy: (24, 3), foto: foto.then_some(&grande), ultimas: &ultimas,
                red: red.then(|| "Casa 5G".into()), hay_red: true, otro_programa: (!red).then(|| "Wireless Transmitter Utility".into()), inicio: true };
            let h = m(p.alto(escala, &mut le, &v));
            let w = m(ANCHO);
            let mut px = vec![0u32; w * h];
            let (t, _) = p.dibujar(Lienzo::nuevo(&mut px, w, h, escala), &mut le, if claro { &CLARO } else { &OSCURO }, &v);
            for t in t {
                let f = &le.0[t.peso as usize];
                let l = f.horizontal_line_metrics(t.tam).unwrap();
                let (mut x, base) = (t.x, t.y + (l.ascent + l.descent) / 2.0);
                for ch in t.t.chars() {
                    let (q, b) = f.rasterize(ch, t.tam);
                    for j in 0..q.height {
                        for i in 0..q.width {
                            let (a, y) = ((x + q.xmin as f32).round() as i32 + i as i32, (base - q.ymin as f32 - q.height as f32).round() as i32 + j as i32);
                            if a < 0 || y < 0 || a as usize >= w || y as usize >= h { eprintln!("SE SALE: {:?} en la pantalla {n}", t.t); continue }
                            let k = b[j * q.width + i] as u32;
                            let o = &mut px[y as usize * w + a as usize];
                            let z = |s: u32| ((t.color >> s & 255) * k + (*o >> s & 255) * (255 - k)) / 255;
                            *o = z(16) << 16 | z(8) << 8 | z(0);
                        }
                    }
                    x += q.advance_width + t.aire;
                }
            }
            guardar(&sale.join(format!("{idioma}_{tema}_{n:02}.png")), &px, w, h);
        };
        let mut p = Panel::default();
        let (c, aj) = nuevo(idioma);
        pintar(&c, &aj, false, true, &mut p);
        p.ir(Pantalla::Anadir);
        pintar(&c, &aj, false, true, &mut p);
        p.ir(Pantalla::NoAparece);
        p.editando = Some((Campo::Ip, "192.168.0.".into()));
        p.error = Some(betterwtu::textos::tr("Son cuatro números separados por puntos", "Four numbers separated by dots"));
        pintar(&c, &aj, false, false, &mut p);
        for q in [Que::Codigo { modelo: "ZR".into(), codigo: "1652".into() }, Que::Primera { camara: "ZR".into(), n: 14, bytes: 1_800_000_000 }] {
            let d = c.clone();
            let h = std::thread::spawn(move || match q {
                Que::Codigo { modelo, codigo } => d.confirmar_codigo(&modelo, &codigo, &|| true),
                Que::Primera { camara, n, bytes } => d.copiar_lo_que_hay(&camara, n, bytes, &|| true),
                Que::Borrados { .. } => false,
            });
            while c.estado.lock().unwrap().preguntas.is_empty() { std::thread::yield_now() }
            pintar(&c, &aj, false, true, &mut p);
            let k = c.estado.lock().unwrap().preguntas[0].num;
            c.contestar(k, true);
            h.join().unwrap();
        }
        let (c, mut aj) = nuevo(idioma);
        for (i, n) in [("ZR#1", "ZR"), ("Z 8#1", "Z8"), ("Z5_2#2", "Z5II de la boda del primo de Vilnius")] { aj.recordar_camara(i, n).unwrap(); }
        aj.poner_visto("Z 8#1");
        p.ir(Pantalla::Principal);
        pintar(&c, &aj, false, true, &mut p);
        c.conectada("ZR#1", "ZR", Some(ip));
        c.raws("ZR#1", [(328, 28_659_642_880, EstadoRaw::EnTarjeta), (321, 4_800_000_000, EstadoRaw::Pedido), (320, 9_120_000_000, EstadoRaw::Copiado), (315, 1_200_000_000, EstadoRaw::EnTarjeta), (314, 800_000_000, EstadoRaw::EnTarjeta), (300, 900_000_000, EstadoRaw::EnTarjeta)]
            .map(|(n, tam, estado)| Raw { nombre: format!("DSC_0{n}.R3D"), fecha: "20261223T111338".into(), tam, estado }).to_vec());
        c.datos("ZR#1", Datos { bateria: Some(80), libres: vec![(1, 212_000_000_000), (2, 48_300_000_000)], sin_copia: Some((1, 2)) });
        c.fase("ZR#1", "ZR", Fase::Copiando { cual: 3, total: 12, hecho: 0.58, segundos: 22, vel: 13.2 });
        pintar(&c, &aj, true, true, &mut p);
        pintar(&c, &aj, false, true, &mut p);
        p.ir(Pantalla::Camaras);
        pintar(&c, &aj, true, true, &mut p);
        p.ir(Pantalla::Raws("ZR#1".into()));
        pintar(&c, &aj, true, true, &mut p);
        p.ir(Pantalla::Camara("ZR#1".into()));
        pintar(&c, &aj, true, true, &mut p);
        p.editando = Some((Campo::Nombre("ZR#1".into()), "Mi ZR".into()));
        p.olvidar = true;
        pintar(&c, &aj, true, true, &mut p);
        p.ir(Pantalla::Principal);
        c.fase("ZR#1", "ZR", Fase::Grabando);
        pintar(&c, &aj, true, true, &mut p);
        c.fase("ZR#1", "ZR", Fase::SinSitio { faltan: 4_200_000_000 });
        pintar(&c, &aj, true, true, &mut p);
        c.fase("ZR#1", "ZR", Fase::AlDia);
        pintar(&c, &aj, true, true, &mut p);
        // Comprobar la tarjeta: sin hacer, en marcha y los resultados
        use betterwtu::revision::{Resumen, Revisando};
        let hora = || "13:40".to_string();
        let l = |n: &[u32]| n.iter().map(|n| format!("DSC_0{n}.NEF")).collect::<Vec<_>>();
        c.revision("ZR#1", Some(Revisando::EnMarcha));
        c.fase("ZR#1", "ZR", Fase::Comprobando { hecho: 0.41, segundos: 700 });
        pintar(&c, &aj, true, true, &mut p);
        p.ir(Pantalla::Camara("ZR#1".into()));
        pintar(&c, &aj, true, true, &mut p);
        c.fase("ZR#1", "ZR", Fase::AlDia);
        c.revision("ZR#1", Some(Revisando::Fin(Resumen { iguales: 143, hora: hora(), ..Default::default() })));
        pintar(&c, &aj, true, true, &mut p);
        p.ir(Pantalla::Revision("ZR#1".into()));
        pintar(&c, &aj, true, true, &mut p);
        p.ir(Pantalla::Camara("ZR#1".into()));
        c.revision("ZR#1", Some(Revisando::Fin(Resumen { iguales: 143, distintos: l(&[329, 330, 331, 332, 333, 334, 335]), sin_leer: l(&[340]), raws_fuera: 8, otros_fuera: 1, hora: hora() })));
        pintar(&c, &aj, true, true, &mut p);
        p.ir(Pantalla::Revision("ZR#1".into()));
        pintar(&c, &aj, true, true, &mut p);
        p.ir(Pantalla::Principal);
        pintar(&c, &aj, true, true, &mut p);
        c.revision("ZR#1", None);
        c.borrados("ZR#1", "ZR", 12);
        pintar(&c, &aj, true, true, &mut p);
        c.quitar_borrados("ZR#1");
        c.fase("ZR#1", "ZR", Fase::Fuera);
        c.conectada("Z 5#1", "Z5", Some(ip));
        c.recibe("Z 5#1");
        c.fase("Z 5#1", "Z5", Fase::AlDia);
        pintar(&c, &aj, true, true, &mut p);
        pintar(&c, &aj, false, true, &mut p);
        c.fase("Z 5#1", "Z5", Fase::Fuera);
        c.incompatible("Z5");
        c.fase("ZR#1", "ZR", Fase::Fuera);
        pintar(&c, &aj, true, true, &mut p);
        p.ir(Pantalla::Anadir);
        pintar(&c, &aj, true, true, &mut p);
        p.ir(Pantalla::Ajustes);
        p.foco = Some(2);
        pintar(&c, &aj, true, true, &mut p);
        use betterwtu::actualizar::{Novedad::*, Version};
        for n in [YaEsLaUltima, Hay(Version::de_muestra("0.5.0")), Bajando(47), Instalando, NoCoincide, SinRespuesta] {
            c.cambiar(|e| e.novedad = n);
            pintar(&c, &aj, true, true, &mut p);
        }
    }
    // Los iconos, ampliados y a su tamaño
    use betterwtu::estado::Situacion::*;
    let s = [Esperando, Copiando { camara: "ZR".into(), cual: 6, total: 9, hecho: 0.2, segundos: 3 }, AlDia, Grabando("ZR".into()), SinSitio { faltan: 1 }];
    let (w, h) = (5 * 100, 200);
    let mut px = vec![0xFF202427u32; w * h];
    for (fila, claro) in [false, true].into_iter().enumerate() {
        for (i, s) in s.iter().enumerate() {
            for (lado, x0, y0) in [(48, 10, 26), (16, 72, 42)] {
                let mut b = vec![0u32; lado * lado];
                icono(s, false, claro, &mut b, lado);
                for y in 0..lado { for x in 0..lado {
                    let q = b[y * lado + x];
                    let f = if claro { 0xE9EDEFu32 } else { 0x202427 };
                    let k = 255 - (q >> 24);
                    let z = |s: u32| ((q >> s & 255) + (f >> s & 255) * k / 255).min(255);
                    px[(fila * 100 + y0 + y) * w + i * 100 + x0 + x] = z(16) << 16 | z(8) << 8 | z(0);
                } }
            }
        }
    }
    guardar(&sale.join("iconos.png"), &px, w, h);
    // El icono del programa: el mismo aro sobre un fondo propio, para que se vea en cualquier tema
    let mut ico: Vec<u8> = vec![0, 0, 1, 0, 6, 0];
    let mut dibujos = Vec::new();
    for lado in [16usize, 24, 32, 48, 64, 256] {
        // Se dibuja 4 veces mayor y se reduce, para que quede suave
        let (g, dentro) = (lado * 4, (lado * 4 * 84 / 100) & !1);
        let mut m = vec![0u32; dentro * dentro];
        icono(&s[1], false, false, &mut m, dentro);
        let mut f = vec![0u32; g * g];
        Lienzo::nuevo(&mut f, g, g, g as f32 / 16.0).redondo(0.0, 0.0, 16.0, 16.0, 3.6, OSCURO.fondo);
        let mg = (g - dentro) / 2;
        for y in 0..dentro { for x in 0..dentro {
            let (q, o) = (m[y * dentro + x], &mut f[(y + mg) * g + x + mg]);
            let k = 255 - (q >> 24);
            let z = |s: u32| ((q >> s & 255) + (*o >> s & 255) * k / 255).min(255) << s;
            *o = z(24) | z(16) | z(8) | z(0);
        } }
        let b: Vec<u32> = (0..lado * lado).map(|i| {
            let z = |s: u32| (0..16).map(|k| f[(i / lado * 4 + k / 4) * g + i % lado * 4 + k % 4] >> s & 255).sum::<u32>() / 16 << s;
            z(24) | z(16) | z(8) | z(0)
        }).collect();
        let mut p = Vec::new();
        let mut e = png::Encoder::new(&mut p, lado as u32, lado as u32);
        e.set_color(png::ColorType::Rgba);
        let d: Vec<u8> = b.iter().flat_map(|p| { let a = (p >> 24).max(1); let f = |s: u32| ((p >> s & 255) * 255 / a).min(255) as u8; [f(16), f(8), f(0), (p >> 24) as u8] }).collect();
        e.write_header().unwrap().write_image_data(&d).unwrap();
        dibujos.push((lado, p));
    }
    let mut en = 6 + 16 * dibujos.len();
    for (lado, p) in &dibujos {
        ico.extend([*lado as u8, *lado as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend((p.len() as u32).to_le_bytes());
        ico.extend((en as u32).to_le_bytes());
        en += p.len();
    }
    dibujos.iter().for_each(|(_, p)| ico.extend(p));
    std::fs::write(sale.join("icono.ico"), ico).unwrap();
}
