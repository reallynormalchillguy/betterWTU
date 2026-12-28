//! Las pantallas del panel. Aquí solo se decide qué se ve y qué se puede pulsar; no sabe nada
//! de Windows, y por eso se puede probar en cualquier sistema.

use crate::estado::{Camara, Estado, Que, Situacion};
use crate::motor::{EstadoRaw, Fase, Raw};
use crate::pintor::{Color, Img, Letras, Lienzo, Peso, Texto};
use crate::registro::Ajustes;
use crate::revision::Revisando;
use crate::textos::{archivos, cuando, dia_y_hora, duracion, en_ingles, fotos_y_videos, la, quedan, tamano, tr, videos_raw};
use std::borrow::Cow;
use std::net::IpAddr;
use std::path::PathBuf;
use std::time::Duration;

pub const ANCHO: f32 = 360.0;
pub const FOTO: (f32, f32) = (360.0, 240.0);
pub const TIRA: (f32, f32) = (59.0, 48.0);
pub const EN_TIRA: usize = 5;

pub struct Colores {
    pub fondo: Color, pub tinta: Color, pub gris: Color, pub icono: Color, pub linea: Color, pub campo: Color,
    pub elegido: Color, pub verde: Color, pub rojo: Color, pub ambar: Color, pub aro: Color, pub boton: Color, pub en_boton: Color,
}
pub const OSCURO: Colores = Colores {
    fondo: 0xFF202427, tinta: 0xFFF1F3F4, gris: 0xFFA9B1B6, icono: 0xFFC9CFD3, linea: 0xFF363C40, campo: 0xFF2C3135,
    elegido: 0xFF4A5257, verde: 0xFF45D483, rojo: 0xFFFF6257, ambar: 0xFFFFB84A, aro: 0xFF8B949A, boton: 0xFFF1F3F4, en_boton: 0xFF1A1D1F,
};
pub const CLARO: Colores = Colores {
    fondo: 0xFFFBFCFC, tinta: 0xFF1A1D1F, gris: 0xFF59636A, icono: 0xFF434C52, linea: 0xFFDDE2E5, campo: 0xFFEEF1F2,
    elegido: 0xFFFFFFFF, verde: 0xFF15935A, rojo: 0xFFD8362B, ambar: 0xFF9A5B00, aro: 0xFF7B868D, boton: 0xFF1A1D1F, en_boton: 0xFFFFFFFF,
};

#[derive(Clone, Debug, PartialEq)]
pub enum Pantalla {
    Principal,
    Camaras,
    Camara(String),
    Raws(String),
    /// Resultado de comprobar la tarjeta
    Revision(String),
    Anadir,
    NoAparece,
    Ajustes,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Campo {
    Ip,
    Nombre(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Accion {
    Ir(Pantalla),
    Editar(Campo),
    Aceptar,
    PedirOlvidar,
    Recordar,
    Pagina(usize),
    // Las siguientes las hace la app
    /// Número de pregunta, sí o no, y si vale para las próximas cámaras
    Contestar(u32, bool, bool),
    OtraVez(String, bool),
    Nuevas(Option<bool>),
    /// Cámara, vídeos (nombre y fecha), y si se piden o se dejan de pedir
    PedirRaw(String, Vec<(String, String)>, bool),
    AbrirCarpeta,
    Abrir(PathBuf),
    ElegirCarpeta,
    Alternar(&'static str, bool),
    AlternarCamara(String, &'static str, bool),
    PorCamara(bool),
    Ingles(bool),
    Inicio(bool),
    Olvidar(String),
    Renombrar(String, String),
    Probar(IpAddr),
    Buscar,
    BuscarVersion,
    Actualizar,
    /// Comparar la tarjeta con las copias, o dejarlo
    Comprobar(String, bool),
}

pub struct Zona {
    pub x: f32, pub y: f32, pub w: f32, pub h: f32,
    pub accion: Accion,
}

/// Lo que el panel necesita saber para dibujarse.
pub struct Vista<'a> {
    pub e: &'a Estado,
    pub aj: &'a Ajustes,
    pub carpeta: String,
    pub hoy: (usize, usize),
    /// Foto grande: lo que se copia o lo último copiado
    pub foto: Option<&'a Img>,
    /// Las últimas copias. La primera es la de la foto grande.
    pub ultimas: &'a [(PathBuf, Option<Img>)],
    /// Nombre de la red Wi-Fi de este PC, si se sabe
    pub red: Option<String>,
    /// Este PC tiene alguna red
    pub hay_red: bool,
    /// Otro programa abierto que puede estar usando la cámara
    pub otro_programa: Option<String>,
    pub inicio: bool,
}

pub struct Panel {
    pub pantalla: Pantalla,
    pub zonas: Vec<Zona>,
    /// Lo que está bajo el ratón y lo elegido con el teclado
    pub encima: Option<usize>,
    pub foco: Option<usize>,
    pub editando: Option<(Campo, String)>,
    pub error: Option<&'static str>,
    pub olvidar: bool,
    /// "Hacer lo mismo con las próximas cámaras"
    pub recordar: bool,
    pub pagina: usize,
}

struct D<'a, 'b> {
    l: Lienzo<'b>,
    le: &'a mut dyn Letras,
    c: &'a Colores,
    zonas: Vec<Zona>,
    y: f32,
    encima: Option<usize>,
}

use Peso::*;

impl D<'_, '_> {
    fn ancho(&mut self, t: &str, tam: f32, p: Peso) -> f32 {
        let e = self.l.escala;
        self.le.ancho(t, tam * e, p) / e
    }

    /// Texto en una línea, centrado en `cy`. Si no cabe en `max`, se corta con puntos suspensivos.
    fn texto(&mut self, x: f32, cy: f32, max: f32, tam: f32, peso: Peso, color: Color, t: impl Into<Cow<'static, str>>) -> f32 {
        let mut t = t.into();
        let mut w = self.ancho(&t, tam, peso);
        if w > max {
            let mut s: Vec<char> = t.chars().collect();
            while w > max && !s.is_empty() {
                s.pop();
                let corto = format!("{}…", s.iter().collect::<String>().trim_end());
                w = self.ancho(&corto, tam, peso);
                t = corto.into();
            }
        }
        let e = self.l.escala;
        self.l.textos.push(Texto { t, x: x * e, y: cy * e, tam: tam * e, peso, color, aire: 0.0 });
        w
    }

    fn a_la_derecha(&mut self, der: f32, cy: f32, tam: f32, peso: Peso, color: Color, t: impl Into<Cow<'static, str>>) -> f32 {
        let t = t.into();
        let w = self.ancho(&t, tam, peso);
        self.texto(der - w, cy, w + 1.0, tam, peso, color, t);
        w
    }

    /// Párrafo que salta de línea solo. Devuelve lo que ocupa de alto.
    fn parrafo(&mut self, x: f32, y: f32, w: f32, (tam, alto): (f32, f32), peso: Peso, color: Color, t: &str) -> f32 {
        let (mut lineas, mut l) = (Vec::new(), String::new());
        for p in t.split(' ') {
            let junto = if l.is_empty() { p.to_string() } else { format!("{l} {p}") };
            if !l.is_empty() && self.ancho(&junto, tam, peso) > w {
                lineas.push(std::mem::replace(&mut l, p.to_string()));
            } else {
                l = junto;
            }
        }
        lineas.push(l);
        let n = lineas.len() as f32;
        for (i, l) in lineas.into_iter().enumerate() {
            self.texto(x, y + alto * (i as f32 + 0.5), w, tam, peso, color, l);
        }
        n * alto
    }

    /// Apunta algo que se puede pulsar. Devuelve si tiene el ratón encima.
    fn zona(&mut self, x: f32, y: f32, w: f32, h: f32, accion: Accion) -> bool {
        self.zonas.push(Zona { x, y, w, h, accion });
        self.encima == Some(self.zonas.len() - 1)
    }

    fn luz(&mut self, x: f32, cy: f32, color: Option<Color>) {
        match color {
            Some(c) => self.l.circulo(x + 4.5, cy, 4.5, c),
            None => self.l.aro(x + 4.5, cy, 3.75, 1.5, 1.0, self.c.aro),
        }
    }

    /// Titular con su luz y una línea debajo.
    fn frase(&mut self, luz: Option<Color>, titulo: impl Into<Cow<'static, str>>, abajo: &str, arriba: f32) {
        self.y += arriba;
        self.luz(20.0, self.y + 13.0, luz);
        let titulo = titulo.into();
        self.y += self.parrafo(39.0, self.y, 301.0, (20.0, 26.0), Fuerte, self.c.tinta, &titulo) + 4.0;
        if !abajo.is_empty() {
            self.y += self.parrafo(39.0, self.y, 301.0, (14.0, 20.0), Normal, self.c.gris, abajo);
        }
    }

    fn icono(&mut self, x: f32, accion: Accion, dibujo: fn(&mut Lienzo, f32, f32, Color)) {
        if self.zona(x, self.y + 4.0, 44.0, 44.0, accion) {
            self.l.redondo(x, self.y + 4.0, 44.0, 44.0, 8.0, self.c.campo);
        }
        dibujo(&mut self.l, x + 12.0, self.y + 16.0, self.c.icono);
    }

    fn pie(&mut self, izquierda: String) {
        self.y += 14.0;
        let w = self.ancho(&izquierda, 14.0, Medio).min(200.0);
        if self.zona(8.0, self.y + 4.0, w + 24.0, 44.0, Accion::Ir(Pantalla::Camaras)) {
            self.l.redondo(8.0, self.y + 4.0, w + 24.0, 44.0, 8.0, self.c.campo);
        }
        self.texto(20.0, self.y + 26.0, 200.0, 14.0, Medio, self.c.tinta, izquierda);
        self.icono(264.0, Accion::AbrirCarpeta, |l, x, y, c| {
            l.linea(x, y, &[(3.5, 4.5), (7.5, 4.5), (9.5, 6.5), (16.5, 6.5), (17.5, 7.5), (17.5, 14.5), (16.5, 15.5),
                (3.5, 15.5), (2.5, 14.5), (2.5, 5.5), (3.5, 4.5)], 1.5, c)
        });
        self.icono(308.0, Accion::Ir(Pantalla::Ajustes), |l, x, y, c| {
            for (a, b, h, cx) in [(3.0, 10.0, 6.0, 12.5), (15.0, 17.0, 6.0, 12.5), (3.0, 5.0, 14.0, 7.5), (10.0, 17.0, 14.0, 7.5)] {
                l.linea(x, y, &[(a, h), (b, h)], 1.5, c);
                if b == 10.0 || b == 5.0 {
                    l.aro(x + cx, y + h, 2.2, 1.5, 1.0, c);
                }
            }
        });
        self.y += 52.0;
    }

    fn cabecera(&mut self, titulo: String, atras: Pantalla) {
        self.icono(8.0, Accion::Ir(atras), |l, x, y, c| l.linea(x, y, &[(12.0, 4.5), (6.5, 10.0), (12.0, 15.5)], 1.6, c));
        self.texto(54.0, 26.0 + self.y, 290.0, 16.0, Fuerte, self.c.tinta, titulo);
        self.y += 52.0;
    }

    fn boton(&mut self, x: f32, w: f32, t: impl Into<Cow<'static, str>>, principal: bool, a: Accion) {
        let t = t.into();
        let (c, encima) = (self.c, self.zona(x, self.y, w, 44.0, a));
        if principal {
            self.l.redondo(x, self.y, w, 44.0, 8.0, c.boton);
        } else {
            if encima {
                self.l.redondo(x, self.y, w, 44.0, 8.0, c.campo);
            }
            self.l.borde(x, self.y, w, 44.0, 8.0, 1.0, c.aro);
        }
        let aw = self.ancho(&t, 14.0, Medio).min(w - 12.0);
        self.texto(x + (w - aw) / 2.0, self.y + 22.0, w - 12.0, 14.0, Medio, if principal { c.en_boton } else { c.tinta }, t);
    }

    /// Botón tan ancho como su texto. Devuelve dónde acaba.
    fn boton_justo(&mut self, x: f32, t: &'static str, principal: bool, a: Accion) -> f32 {
        let w = self.ancho(t, 14.0, Medio).ceil() + 38.0;
        self.boton(x, w, t, principal, a);
        x + w
    }

    fn separador(&mut self) {
        self.l.rect(20.0, self.y + 8.0, 320.0, 1.0, self.c.linea);
        self.y += 17.0;
    }

    /// Fila de texto. Avanza y devuelve su centro vertical.
    fn fila(&mut self, titulo: impl Into<Cow<'static, str>>, abajo: &str, hueco: f32) -> f32 {
        let titulo = titulo.into();
        let alto = if abajo.is_empty() { 44.0 } else { 59.0 };
        let cy = self.y + alto / 2.0;
        if abajo.is_empty() {
            self.texto(20.0, cy, 320.0 - hueco, 14.0, Normal, self.c.tinta, titulo);
        } else {
            self.texto(20.0, cy - 9.5, 320.0 - hueco, 14.0, Normal, self.c.tinta, titulo);
            self.texto(20.0, cy + 10.5, 320.0 - hueco, 13.0, Normal, self.c.gris, abajo.to_string());
        }
        self.y += alto;
        cy
    }

    fn enlace(&mut self, der: f32, cy: f32, t: impl Into<Cow<'static, str>>, a: Accion) -> f32 {
        let t = t.into();
        let w = self.ancho(&t, 13.0, Medio).min(200.0);
        let encima = self.zona(der - w - 8.0, cy - 22.0, w + 16.0, 44.0, a);
        self.texto(der - w, cy, 200.5, 13.0, Medio, self.c.tinta, t);
        self.l.rect(der - w, cy + 9.0, w, 1.0, if encima { self.c.tinta } else { self.c.aro });
        w
    }

    fn interruptor(&mut self, cy: f32, si: bool, a: Accion) {
        // Toda la fila vale para pulsar
        self.zona(12.0, cy - 22.0, 336.0, 44.0, a);
        let c = self.c;
        let (fondo, bola) = if si { (c.boton, c.en_boton) } else if c.fondo == CLARO.fondo { (0xFFB9C2C7, c.fondo) } else { (c.elegido, c.icono) };
        self.l.redondo(304.0, cy - 10.0, 36.0, 20.0, 10.0, fondo);
        self.l.circulo(if si { 330.0 } else { 314.0 }, cy, 7.0, bola);
    }

    /// Dos opciones juntas, con una elegida.
    fn par(&mut self, cy: f32, a: (&'static str, Accion), b: (&'static str, Accion), primera: bool) {
        self.varias(cy, 12.0, vec![a, b], !primera as usize);
    }

    /// Varias opciones juntas, con una elegida.
    fn varias(&mut self, cy: f32, margen: f32, l: Vec<(&'static str, Accion)>, cual: usize) {
        let c = self.c;
        let anchos: Vec<f32> = l.iter().map(|o| self.ancho(o.0, 13.0, Medio).ceil() + margen * 2.0).collect();
        let total: f32 = anchos.iter().sum::<f32>() + 4.0;
        let mut x = 340.0 - total;
        self.l.redondo(x, cy - 20.0, total, 40.0, 8.0, if c.fondo == CLARO.fondo { c.linea } else { c.campo });
        x += 2.0;
        for (i, ((t, a), w)) in l.into_iter().zip(anchos).enumerate() {
            let si = i == cual;
            self.zona(x, cy - 18.0, w, 36.0, a);
            if si {
                self.l.redondo(x, cy - 18.0, w, 36.0, 6.0, c.elegido);
            }
            self.texto(x + margen, cy, w, 13.0, Medio, if si { c.tinta } else { c.icono }, t);
            x += w;
        }
    }

    fn flecha(&mut self, x: f32, cy: f32) {
        self.l.linea(x, cy - 8.0, &[(6.0, 3.5), (10.5, 8.0), (6.0, 12.5)], 1.5, self.c.icono);
    }

    fn entrada(&mut self, x: f32, w: f32, texto: &str, ejemplo: &'static str, activa: bool, a: Accion) {
        let c = self.c;
        self.zona(x, self.y, w, 44.0, a);
        self.l.redondo(x, self.y, w, 44.0, 8.0, c.campo);
        self.l.borde(x, self.y, w, 44.0, 8.0, if activa { 2.0 } else { 1.0 }, if activa { c.tinta } else { c.aro });
        let cy = self.y + 22.0;
        // Si no cabe, se ve el final, que es donde se escribe
        let mut t = texto.to_string();
        while self.ancho(&t, 14.0, Normal) > w - 28.0 && !t.is_empty() {
            t.remove(0);
        }
        let aw = self.ancho(&t, 14.0, Normal);
        if t.is_empty() && !activa {
            self.texto(x + 12.0, cy, w - 24.0, 14.0, Normal, c.aro, ejemplo);
        } else {
            self.texto(x + 12.0, cy, w, 14.0, Normal, c.tinta, t);
        }
        if activa {
            self.l.rect(x + 13.0 + aw, cy - 9.0, 1.0, 18.0, c.tinta);
        }
    }
}

/// Foto con su progreso: la parte que falta se ve apagada.
fn foto(d: &mut D, i: Option<&Img>, hecho: Option<f32>, cargando: bool) {
    let (w, h) = FOTO;
    match i {
        Some(i) => d.l.imagen(0.0, d.y, i, 0.0),
        None => {
            // Vídeos sin vista previa
            d.l.rect(0.0, d.y, w, h, d.c.linea);
            if !cargando {
                d.l.linea(w / 2.0 - 12.0, d.y + h / 2.0 - 16.0, &[(0.0, 0.0), (28.0, 16.0), (0.0, 32.0), (0.0, 0.0)], 2.5, d.c.aro);
            }
        }
    }
    if let Some(p) = hecho {
        let x = (w * p.clamp(0.0, 1.0)).round();
        d.l.rect(x, d.y, w - x, h, 0xC2000000 | (d.c.fondo & 0xFFFFFF));
    }
    d.y += h;
}

impl Default for Panel {
    fn default() -> Self {
        Self { pantalla: Pantalla::Principal, zonas: Vec::new(), encima: None, foco: None, editando: None, error: None, olvidar: false, recordar: true, pagina: 0 }
    }
}

impl Panel {
    /// Alto que necesita la pantalla actual, en medidas del diseño.
    pub fn alto(&mut self, escala: f32, le: &mut dyn Letras, v: &Vista) -> f32 {
        let (_, alto) = self.dibujar(Lienzo::nuevo(&mut [], 0, 0, escala), le, &OSCURO, v);
        alto
    }

    /// Dibuja y devuelve los textos que hay que pintar encima.
    pub fn dibujar(&mut self, l: Lienzo, le: &mut dyn Letras, c: &Colores, v: &Vista) -> (Vec<Texto>, f32) {
        let mut d = D { l, le, c, zonas: Vec::new(), y: 0.0, encima: self.encima };
        d.l.limpiar(c.fondo);
        if let Some(p) = v.e.preguntas.first() {
            pregunta(&mut d, p.num, &p.que, self.recordar);
        } else {
            match self.pantalla.clone() {
                Pantalla::Principal => principal(&mut d, v),
                Pantalla::Camaras => camaras(&mut d, v),
                Pantalla::Camara(id) => self.camara(&mut d, v, &id),
                Pantalla::Raws(id) => raws(&mut d, v, &id, self.pagina),
                Pantalla::Revision(id) => resultado(&mut d, v, &id),
                Pantalla::Anadir => anadir(&mut d, v),
                Pantalla::NoAparece => self.no_aparece(&mut d, v),
                Pantalla::Ajustes => ajustes(&mut d, v),
            }
        }
        if let Some(z) = self.foco.and_then(|i| d.zonas.get(i)) {
            d.l.borde(z.x + 1.0, z.y + 1.0, z.w - 2.0, z.h - 2.0, 7.0, 2.0, c.tinta);
        }
        self.zonas = d.zonas;
        (d.l.textos, d.y)
    }

    pub fn en(&self, x: f32, y: f32) -> Option<usize> {
        // La última dibujada es la de encima
        self.zonas.iter().rposition(|z| x >= z.x && x < z.x + z.w && y >= z.y && y < z.y + z.h)
    }

    pub fn ir(&mut self, p: Pantalla) {
        self.pantalla = p;
        self.foco = None;
        self.encima = None;
        self.editando = None;
        self.error = None;
        self.olvidar = false;
        self.recordar = true;
        self.pagina = 0;
    }

    /// Hace lo que es cosa del panel. Devuelve lo que tiene que hacer la app.
    pub fn pulsar(&mut self, a: Accion) -> Option<Accion> {
        match a {
            Accion::Ir(p) => {
                let buscar = p == Pantalla::Anadir;
                self.ir(p);
                buscar.then_some(Accion::Buscar)
            }
            Accion::Editar(c) => {
                if self.editando.as_ref().is_none_or(|(o, _)| *o != c) {
                    self.editando = Some((c, String::new()));
                }
                self.error = None;
                self.foco = None;
                None
            }
            Accion::Aceptar => match self.editando.clone() {
                Some((Campo::Ip, t)) => match t.trim().parse() {
                    Ok(ip) => {
                        self.error = None;
                        Some(Accion::Probar(ip))
                    }
                    Err(_) => {
                        self.error = Some(tr("Son cuatro números separados por puntos", "Four numbers separated by dots"));
                        None
                    }
                },
                Some((Campo::Nombre(id), t)) => Some(Accion::Renombrar(id, t)),
                None => {
                    self.editando = Some((Campo::Ip, String::new()));
                    None
                }
            },
            Accion::Recordar => {
                self.recordar = !self.recordar;
                None
            }
            Accion::Pagina(n) => {
                self.pagina = n;
                self.foco = None;
                None
            }
            Accion::PedirOlvidar => {
                self.olvidar = true;
                None
            }
            Accion::Buscar => {
                self.ir(Pantalla::Anadir);
                Some(Accion::Buscar)
            }
            a => Some(a),
        }
    }

    /// Una tecla de escribir. Devuelve si ha cambiado algo.
    pub fn letra(&mut self, c: char) -> bool {
        let Some((campo, t)) = &mut self.editando else { return false };
        self.error = None;
        if c == '\u{8}' {
            return t.pop().is_some();
        }
        let vale = match campo {
            Campo::Ip => c.is_ascii_digit() || c == '.' || c == ',',
            Campo::Nombre(_) => c.is_alphanumeric() || " ._-".contains(c),
        };
        if vale && t.chars().count() < 40 {
            t.push(if c == ',' && *campo == Campo::Ip { '.' } else { c });
        }
        vale
    }

    pub fn siguiente(&mut self, atras: bool) {
        let n = self.zonas.len();
        if n > 0 {
            self.foco = Some(match (self.foco, atras) {
                (None, false) => 0,
                (None, true) => n - 1,
                (Some(i), false) => (i + 1) % n,
                (Some(i), true) => (i + n - 1) % n,
            });
        }
    }

    fn camara(&mut self, d: &mut D, v: &Vista, id: &str) {
        let viva = v.e.conectadas().find(|c| c.id == id);
        let nombre = v.aj.nombre_camara(id).or(viva.map(|c| c.nombre.clone())).unwrap_or_default();
        d.cabecera(nombre.clone(), Pantalla::Camaras);
        let estado = match viva {
            Some(c) => match c.dir {
                Some(i) => format!("{}, {i}", tr("Por Wi-Fi", "Over Wi-Fi")),
                None => tr("Por cable USB", "Over a USB cable").into(),
            },
            None => sin_conexion(v, id),
        };
        d.fila(tr("Conexión", "Connection"), &estado, 0.0);
        match &self.editando {
            Some((Campo::Nombre(q), t)) if q == id => {
                let t = t.clone();
                d.texto(20.0, d.y + 13.0, 320.0, 13.0, Normal, d.c.gris, tr("Nombre de su carpeta", "Folder name"));
                d.y += 28.0;
                let g = tr("Guardar", "Save");
                let w = d.ancho(g, 14.0, Medio).ceil() + 38.0;
                d.entrada(20.0, 312.0 - w, &t, "", true, Accion::Editar(Campo::Nombre(id.into())));
                d.boton(340.0 - w, w, g, false, Accion::Aceptar);
                d.y += 52.0;
                if let Some(e) = self.error {
                    d.y += d.parrafo(20.0, d.y - 2.0, 320.0, (13.0, 18.0), Normal, d.c.ambar, e) + 4.0;
                }
            }
            _ => {
                let cy = d.fila(tr("Nombre de su carpeta", "Folder name"), "", 160.0);
                d.enlace(340.0, cy, nombre, Accion::Editar(Campo::Nombre(id.into())));
            }
        }
        d.separador();
        if let Some(c) = viva.filter(|c| !c.datos.libres.is_empty() || c.datos.bateria.is_some()) {
            if let Some(b) = c.datos.bateria {
                let cy = d.fila(tr("Batería", "Battery"), "", 100.0);
                d.a_la_derecha(340.0, cy, 13.0, Normal, d.c.gris, if crate::textos::en_ingles() { format!("{b}%") } else { format!("{b} %") });
            }
            for (i, (_, libre)) in c.datos.libres.iter().enumerate() {
                let cy = d.fila(if i == 0 { tr("Tarjeta 1", "Card 1") } else { tr("Tarjeta 2", "Card 2") }, "", 120.0);
                d.a_la_derecha(340.0, cy, 13.0, Normal, d.c.gris, format!("{} {}", tamano(*libre), tr("libres", "free")));
            }
            if let Some((t, n)) = c.datos.sin_copia {
                let cual = c.datos.libres.iter().position(|x| x.0 == t).unwrap_or(0) + 1;
                let aviso = match (crate::textos::en_ingles(), n) {
                    (false, 1) => format!("1 vídeo R3D existe solo en la tarjeta {cual}"),
                    (false, _) => format!("{n} vídeos R3D existen solo en la tarjeta {cual}"),
                    (true, 1) => format!("1 R3D video exists only on card {cual}"),
                    (true, _) => format!("{n} R3D videos exist only on card {cual}"),
                };
                d.y += d.parrafo(20.0, d.y + 2.0, 320.0, (13.0, 18.0), Normal, d.c.ambar, &aviso) + 8.0;
            }
            d.separador();
        }
        if let Some(c) = viva.filter(|c| !c.raws.is_empty()) {
            let l: Vec<&Raw> = c.raws.iter().collect();
            let cy = d.fila(videos_raw(&l), "", 100.0);
            d.enlace(340.0, cy, tr("Elegir", "Choose"), Accion::Ir(Pantalla::Raws(id.into())));
        }
        if let Some(c) = v.e.camaras.iter().find(|c| c.id == id) {
            comprobacion(d, c);
        }
        // Una unidad USB no tiene RAW ni se empareja: para dejar de usarla, basta el interruptor
        let unidad = crate::unidades::id_de_unidad(id);
        if !unidad {
            let raw = v.aj.opcion(id, "raw", false);
            let cy = d.fila(tr("Vídeos RAW", "RAW videos"), "", 190.0);
            let a = |si| Accion::AlternarCamara(id.into(), "raw", si);
            d.par(cy, (tr("Solo proxy", "Proxy only"), a(false)), (tr("Los dos", "Both"), a(true)), !raw);
        }
        let copiar = v.aj.opcion(id, "copiar", true);
        let cy = d.fila(tr("Copiar de esta cámara", "Copy from this camera"), "", 60.0);
        d.interruptor(cy, copiar, Accion::AlternarCamara(id.into(), "copiar", !copiar));
        d.y += 16.0;
        if unidad {
            return;
        }
        if self.olvidar {
            let t = tr("No se conectará hasta que la emparejes otra vez. Lo copiado se queda en el PC.",
                "It won't connect until you pair it again. Copied files stay on this PC.");
            d.y += d.parrafo(20.0, d.y, 320.0, (13.0, 18.0), Normal, d.c.gris, t) + 12.0;
            d.boton(20.0, 156.0, tr("Olvidarla", "Forget it"), true, Accion::Olvidar(id.into()));
            d.boton(184.0, 156.0, tr("Cancelar", "Cancel"), false, Accion::Ir(Pantalla::Camara(id.into())));
        } else {
            d.boton(20.0, 156.0, tr("Emparejar otra vez", "Pair again"), false, Accion::Ir(Pantalla::Anadir));
            d.boton(184.0, 156.0, tr("Olvidarla", "Forget it"), false, Accion::PedirOlvidar);
        }
        d.y += 64.0;
    }

    fn no_aparece(&mut self, d: &mut D, v: &Vista) {
        d.cabecera(tr("No aparece", "Not showing up").into(), Pantalla::Anadir);
        d.y += 14.0;
        let mut punto = |bien: bool, a: &str, b: &str| {
            if bien {
                d.l.linea(20.0, d.y + 1.0, &[(3.5, 9.5), (7.0, 13.0), (14.5, 5.0)], 1.8, d.c.verde);
            } else {
                d.l.redondo(28.0, d.y + 3.5, 2.0, 8.5, 1.0, d.c.ambar);
                d.l.circulo(29.0, d.y + 15.2, 1.4, d.c.ambar);
            }
            d.y += d.parrafo(50.0, d.y, 290.0, (15.0, 20.0), Medio, d.c.tinta, a);
            if !b.is_empty() {
                d.y += 3.0;
                d.y += d.parrafo(50.0, d.y, 290.0, (13.0, 18.0), Normal, d.c.gris, b);
            }
            d.y += 16.0;
        };
        match (&v.red, v.hay_red) {
            (Some(r), _) => punto(true, &format!("{} {r}", tr("Este PC está en", "This PC is on")), ""),
            (None, true) => punto(true, tr("Este PC tiene red", "This PC is online"), ""),
            _ => punto(false, tr("Este PC no tiene red", "This PC has no network"),
                tr("Conéctalo al mismo router que la cámara.", "Connect it to the same router as the camera.")),
        }
        match &v.otro_programa {
            None => punto(true, tr("Ningún otro programa usa la cámara", "No other program is using the camera"), ""),
            Some(p) => punto(false, &format!("{p} {}", tr("está abierto", "is open")),
                tr("Ciérralo: la cámara solo habla con un programa a la vez.", "Close it: the camera talks to one program at a time.")),
        }
        if let Some((m, _)) = v.e.incompatible.as_ref().filter(|x| x.1.elapsed() < Duration::from_secs(600)) {
            let t = if en_ingles() { format!("I couldn't read {m}'s card over Wi-Fi") } else { format!("{} no me deja leer la tarjeta por Wi-Fi", la(m)) };
            punto(false, &t, tr("Conéctala con un cable USB.", "Connect it with a USB cable."));
        } else if v.e.no_acepta.as_ref().is_some_and(|x| x.1.elapsed() < Duration::from_secs(120)) {
            punto(false, tr("Hay una cámara que no acepta este PC", "A camera does not accept this PC"),
                tr("Está emparejada con otro programa. Crea en ella un perfil nuevo.", "It is paired with something else. Create a new profile on it."));
        } else if v.e.conectadas().next().is_some() {
            punto(true, tr("Ya hay una cámara conectada", "A camera is already connected"), "");
        } else {
            let red = v.red.as_ref().map_or(tr("la misma red", "the same network").to_string(), |r| r.clone());
            punto(false, tr("Ninguna cámara contesta en esta red", "No camera answers on this network"), &if crate::textos::en_ingles() {
                format!("Check that it is on and connected to {red}. On a guest network, devices can't see each other.")
            } else {
                format!("Mira que esté encendida y en {red}. En una red de invitados los aparatos no se ven entre ellos.")
            });
        }
        d.y += 4.0;
        d.texto(20.0, d.y + 9.0, 320.0, 13.0, Normal, d.c.gris, tr("Dirección IP que sale en la cámara", "IP address shown on the camera"));
        d.y += 26.0;
        let (t, activa) = match &self.editando {
            Some((Campo::Ip, t)) => (t.clone(), true),
            _ => (String::new(), false),
        };
        let b = tr("Probar", "Try");
        let w = d.ancho(b, 14.0, Medio).ceil() + 38.0;
        d.entrada(20.0, 312.0 - w, &t, "192.168.0.79", activa, Accion::Editar(Campo::Ip));
        d.boton(340.0 - w, w, b, false, Accion::Aceptar);
        d.y += 52.0;
        let nota = match (self.error, v.e.direccion) {
            (Some(e), _) => Some((d.c.ambar, e.to_string())),
            (_, Some((ip, None))) => Some((d.c.gris, format!("{} {ip}…", tr("Probando", "Trying")))),
            (_, Some((ip, Some(false)))) => Some((d.c.ambar, format!("{} {ip}", tr("Nada contesta en", "Nothing answers at")))),
            (_, Some((_, Some(true)))) => Some((d.c.verde, tr("Ha contestado. Espera un momento", "It answered. One moment").into())),
            _ => None,
        };
        if let Some((c, t)) = nota {
            d.y += d.parrafo(20.0, d.y, 320.0, (13.0, 18.0), Normal, c, &t) + 4.0;
        }
        d.y += 16.0;
        d.boton(20.0, 320.0, tr("Buscar otra vez", "Search again"), true, Accion::Buscar);
        d.y += 64.0;
    }
}

/// Comparar la tarjeta con las copias del PC: el botón, cómo va y cómo salió.
fn comprobacion(d: &mut D, c: &Camara) {
    let viva = c.fase != Fase::Fuera;
    match &c.revision {
        Some(Revisando::EnMarcha) => {
            let abajo = match c.fase {
                Fase::Comprobando { hecho, segundos } => format!("{}, {}", por_ciento(hecho), quedan(segundos).to_lowercase()),
                Fase::Copiando { .. } => tr("Primero copio lo nuevo", "Copying what's new first").into(),
                Fase::Fuera => tr("A medias. Sigo cuando vuelva", "Halfway. I'll go on when it's back").into(),
                _ if c.recibe => tr("A medias. Sigo por cable", "Halfway. I'll go on over USB").into(),
                _ => tr("Empezando", "Starting").into(),
            };
            let cy = d.fila(tr("Comprobando la tarjeta", "Checking the card"), &abajo, 90.0);
            d.enlace(340.0, cy, tr("Cancelar", "Cancel"), Accion::Comprobar(c.id.clone(), false));
        }
        _ if c.recibe && viva => {
            d.fila(tr("Comprobar tarjeta", "Check card"), tr("Por Wi-Fi no puedo. Conéctala por cable", "Not over Wi-Fi. Connect it over USB"), 0.0);
        }
        Some(Revisando::Fin(s)) => {
            let t = if s.perfecto() { tr("Todo igual, a las", "Everything matches, at") } else { tr("Mira el resultado, a las", "See the result, at") };
            let cy = d.fila(tr("Tarjeta comprobada", "Card checked"), &format!("{t} {}", s.hora), 60.0);
            d.enlace(340.0, cy, tr("Ver", "See"), Accion::Ir(Pantalla::Revision(c.id.clone())));
        }
        None if viva => {
            let cy = d.fila(tr("Comprobar tarjeta", "Check card"), tr("Byte a byte, antes de formatear", "Byte by byte, before you format"), 90.0);
            d.enlace(340.0, cy, tr("Empezar", "Start"), Accion::Comprobar(c.id.clone(), true));
        }
        None => {}
    }
}

/// Cómo salió la comprobación.
fn resultado(d: &mut D, v: &Vista, id: &str) {
    d.cabecera(tr("Tarjeta comprobada", "Card checked").into(), Pantalla::Camara(id.into()));
    let Some(c) = v.e.camaras.iter().find(|c| c.id == id) else { return };
    let Some(Revisando::Fin(s)) = &c.revision else {
        d.y += 8.0;
        return comprobacion(d, c);
    };
    let (gris, ambar, verde) = (d.c.gris, d.c.ambar, d.c.verde);
    let en = en_ingles();
    let mut lineas = Vec::new();
    let nombres = |l: &[String]| {
        let t = l.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
        match l.len() {
            0..=5 => t,
            n => format!("{t} {} {}", tr("y", "and"), if en_ingles() { format!("{} more", n - 5) } else { format!("{} más", n - 5) }),
        }
    };
    match s.iguales {
        0 if s.distintos.is_empty() && s.sin_leer.is_empty() => lineas.push((gris, tr("Aún no hay copias que comprobar.", "There are no copies to check yet.").to_string())),
        0 => {}
        n => lineas.push((verde, format!("{} {}", archivos(n), match (en, n) {
            (false, 1) => "igual byte a byte.",
            (false, _) => "iguales byte a byte.",
            (true, 1) => "matches byte by byte.",
            (true, _) => "match byte by byte.",
        }))),
    }
    if !s.distintos.is_empty() {
        let l = nombres(&s.distintos);
        lineas.push((ambar, if en {
            format!("Different on this PC: {l}. If you didn't edit them, delete those copies and I'll offer to copy them again.")
        } else {
            format!("Distintos en el PC: {l}. Si no los has editado, borra esas copias y te ofreceré copiarlos otra vez.")
        }));
    }
    if !s.sin_leer.is_empty() {
        lineas.push((ambar, format!("{} {}.", tr("No he podido leer:", "I couldn't read:"), nombres(&s.sin_leer))));
    }
    if s.fuera() > 0 {
        let r = match (s.raws_fuera, en) {
            (0, _) => String::new(),
            (1, false) => "1 vídeo RAW".into(),
            (n, false) => format!("{n} vídeos RAW"),
            (1, true) => "1 RAW video".into(),
            (n, true) => format!("{n} RAW videos"),
        };
        let o = if s.otros_fuera > 0 { archivos(s.otros_fuera) } else { String::new() };
        let y = if r.is_empty() || o.is_empty() { "" } else { tr(" y ", " and ") };
        lineas.push((ambar, format!("{} {r}{y}{o}.", tr("Solo en la tarjeta, no en el PC:", "Only on the card, not on this PC:"))));
    }
    lineas.push((gris, format!("{}, {} {}", c.nombre, tr("a las", "at"), s.hora)));
    d.y += 10.0;
    for (color, t) in lineas {
        d.y += d.parrafo(20.0, d.y, 320.0, (14.0, 20.0), Normal, color, &t) + 12.0;
    }
    if c.fase != Fase::Fuera && !c.recibe {
        d.y += 6.0;
        d.boton(20.0, 320.0, tr("Comprobar otra vez", "Check again"), false, Accion::Comprobar(id.into(), true));
        d.y += 52.0;
    }
    d.y += 12.0;
}

fn por_ciento(x: f32) -> String {
    let n = (x * 100.0) as u32;
    if en_ingles() { format!("{n}%") } else { format!("{n} %") }
}

fn principal(d: &mut D, v: &Vista) {
    let c = d.c;
    let s = v.e.situacion();
    let nombre = |n: &str, es: &str, en: &str| {
        if crate::textos::en_ingles() { format!("{n} {en}") } else { format!("{} {es}", la(n)) }
    };
    match &s {
        Situacion::Copiando { cual, total, hecho, segundos, .. } => {
            foto(d, v.foto, Some(*hecho), v.e.mini.is_some());
            let t = if *total == 1 {
                tr("Copiando 1 archivo", "Copying 1 file").to_string()
            } else {
                copiando(*cual, *total)
            };
            let abajo = if *total == 0 { tr("La cámara aún no dice cuántos faltan", "The camera hasn't said how many are left").into() } else { quedan(*segundos) };
            d.frase(Some(c.verde), t, &abajo, 18.0);
        }
        Situacion::Grabando(n) => {
            if v.e.mini.is_some() && v.foto.is_some() {
                foto(d, v.foto, Some(0.0), true);
            }
            d.frase(Some(c.rojo), nombre(n, "está grabando", "is recording"),
                tr("Copio cuando termines", "I'll copy when you finish"), if d.y > 0.0 { 18.0 } else { 22.0 });
        }
        Situacion::Ocupada(n) => d.frase(Some(c.rojo), nombre(n, "está ocupada", "is busy"),
            tr("Seguramente grabando. Espero a que termines", "Probably recording. I'll wait until you finish"), 22.0),
        Situacion::SinSitio { faltan } => {
            let t = if crate::textos::en_ingles() {
                format!("{} more needed to copy the rest. Your files are still on the camera.", tamano(*faltan))
            } else {
                format!("Faltan {} para copiar el resto. Los archivos siguen en la cámara.", tamano(*faltan))
            };
            d.frase(Some(c.ambar), tr("No queda sitio en el disco", "The disk is full"), &t, 22.0);
            d.y += 18.0;
            d.boton_justo(39.0, tr("Elegir otra carpeta", "Choose another folder"), true, Accion::ElegirCarpeta);
            d.y += 48.0;
        }
        Situacion::NoAcepta(n) => {
            d.frase(Some(c.ambar), nombre(n, "no acepta este PC", "does not accept this PC"),
                tr("Suele pasar si la emparejaste con otro programa.", "This happens after pairing it with another program."), 22.0);
            d.y += 18.0;
            d.boton_justo(39.0, tr("Emparejar otra vez", "Pair again"), true, Accion::Ir(Pantalla::Anadir));
            d.y += 48.0;
        }
        Situacion::SinCarpeta(r) => {
            d.frase(Some(c.ambar), tr("No encuentro la carpeta", "I can't find the folder"), &format!("{r}. {}",
                tr("Conecta ese disco o elige otra.", "Connect that drive or choose another one.")), 22.0);
            d.y += 18.0;
            d.boton_justo(39.0, tr("Elegir otra carpeta", "Choose another folder"), true, Accion::ElegirCarpeta);
            d.y += 48.0;
        }
        Situacion::Emparejando(n) => {
            let t = if crate::textos::en_ingles() { format!("Press OK on {n}") } else { format!("Pulsa OK en la {n}") };
            d.frase(Some(c.verde), t, tr("Reiniciará su Wi-Fi y volverá sola en unos segundos",
                "It will restart its Wi-Fi and come back in a few seconds"), 22.0)
        }
        Situacion::Incompatible(n) => d.frase(Some(c.ambar), nombre(n, "no me deja leer la tarjeta", "won't let me read its card"),
            tr("Por Wi-Fi no lo he conseguido. Prueba con el cable USB.", "I couldn't do it over Wi-Fi. Try the USB cable."), 22.0),
        Situacion::Comprobando { hecho, segundos, .. } => d.frase(Some(c.verde),
            tr("Comprobando la tarjeta", "Checking the card"),
            &format!("{}, {}", por_ciento(*hecho), quedan(*segundos).to_lowercase()), 22.0),
        Situacion::Preparando(n) => d.frase(Some(c.verde), nombre(n, "acaba de conectarse", "just connected"),
            tr("Miro qué hay de nuevo", "Checking what's new"), 22.0),
        Situacion::AlDia => {
            if let (Some(i), Some((r, _))) = (v.foto, v.ultimas.first()) {
                d.zona(0.0, 0.0, FOTO.0, FOTO.1, Accion::Abrir(r.clone()));
                foto(d, Some(i), None, true);
            }
            let hoy = fotos_y_videos(v.hoy.0, v.hoy.1);
            let abajo = if hoy.is_empty() { tr("Haz una foto y llegará sola", "Take a photo and it will arrive by itself").into() } else { hoy };
            d.frase(None, tr("Todo al día", "All caught up"), &abajo, if d.y > 0.0 { 18.0 } else { 22.0 });
            if v.foto.is_some() && v.ultimas.len() > 1 {
                d.y += 16.0;
                for (i, (r, img)) in v.ultimas.iter().skip(1).take(EN_TIRA).enumerate() {
                    let x = 20.0 + i as f32 * (TIRA.0 + 6.25);
                    d.zona(x, d.y, TIRA.0, TIRA.1, Accion::Abrir(r.clone()));
                    match img {
                        Some(img) => d.l.imagen(x, d.y, img, 4.0),
                        None => {
                            d.l.redondo(x, d.y, TIRA.0, TIRA.1, 4.0, c.linea);
                            if crate::registro::es_video(r) {
                                d.l.linea(x + 25.0, d.y + 17.0, &[(0.0, 0.0), (11.0, 7.0), (0.0, 14.0), (0.0, 0.0)], 1.5, c.icono);
                            }
                        }
                    }
                }
                d.y += TIRA.1;
            }
        }
        Situacion::Esperando if v.aj.camaras().is_empty() => {
            d.frase(None, tr("Conecta tu cámara", "Connect your camera"),
                tr("Por Wi-Fi solo hay que hacerlo una vez. O enchúfala por USB.", "Over Wi-Fi you only do this once. Or plug it in over USB."), 22.0);
            d.y += 18.0;
            d.boton_justo(39.0, tr("Empezar", "Start"), true, Accion::Ir(Pantalla::Anadir));
            d.y += 48.0;
        }
        Situacion::Esperando => d.frase(None, tr("Enciende tu cámara", "Turn on your camera"),
            tr("Se conecta sola y copio lo nuevo", "It connects by itself and I copy what's new"), 22.0),
    }
    if s == Situacion::AlDia {
        if let Some(cam) = v.e.conectadas().find(|c| c.recibe) {
            let t = if en_ingles() {
                format!("Over Wi-Fi, {} only sends the photos you mark on it. Use the cable for the whole card.", cam.nombre)
            } else {
                format!("Por Wi-Fi, {} solo envía las fotos que marques en ella. Para toda la tarjeta, usa el cable.", la(&cam.nombre).replacen("La ", "la ", 1))
            };
            d.y += 14.0;
            d.y += d.parrafo(20.0, d.y, 320.0, (13.0, 18.0), Normal, c.gris, &t);
        }
    }
    if s == Situacion::AlDia {
        for cam in v.e.conectadas() {
            let Some(Revisando::Fin(r)) = &cam.revision else { continue };
            d.y += 12.0;
            let cy = d.y + 16.0;
            d.texto(20.0, cy, 270.0, 14.0, Normal, if r.perfecto() { c.verde } else { c.tinta },
                if r.perfecto() { tr("Tarjeta comprobada: todo igual", "Card checked: everything matches") } else { tr("Tarjeta comprobada", "Card checked") });
            d.enlace(340.0, cy, tr("Ver", "See"), Accion::Ir(Pantalla::Revision(cam.id.clone())));
            d.y += 26.0;
        }
    }
    // Los RAW se quedan en la tarjeta, pero se pueden pedir
    if s == Situacion::AlDia {
        for cam in v.e.conectadas() {
            let l: Vec<&Raw> = cam.raws.iter().filter(|r| r.estado == EstadoRaw::EnTarjeta).collect();
            if !l.is_empty() {
                d.y += 12.0;
                let t = tr("Importar", "Import");
                let w = d.ancho(t, 13.0, Medio);
                let cy = d.y + 16.0;
                d.texto(20.0, cy, 300.0 - w, 14.0, Normal, c.tinta, format!("{} {}", videos_raw(&l), tr("sin copiar", "not copied")));
                d.enlace(340.0, cy, t, Accion::Ir(Pantalla::Raws(cam.id.clone())));
                d.y += 26.0;
            }
        }
    }
    let vivas: Vec<&str> = v.e.conectadas().map(|c| &*c.nombre).collect();
    d.pie(match &vivas[..] {
        [] => tr("Cámaras", "Cameras").into(),
        [n] => n.to_string(),
        l => format!("{} {}", l.len(), tr("cámaras", "cameras")),
    });
}

fn copiando(cual: usize, total: usize) -> String {
    match total {
        0 => format!("{} {cual}", tr("Copiando el archivo", "Copying file")),
        _ => format!("{} {cual} {} {total}", tr("Copiando", "Copying"), tr("de", "of")),
    }
}

/// De 0 a 1. Si no se sabe cuántos son, lo que va del archivo actual.
pub fn avance(cual: usize, total: usize, hecho: f32) -> f32 {
    if total == 0 { hecho } else { (cual as f32 - 1.0 + hecho) / total as f32 }
}

fn pregunta(d: &mut D, num: u32, q: &Que, recordar: bool) {
    let c = d.c;
    d.y = 24.0;
    match q {
        Que::Codigo { modelo, codigo } => {
            let t = if crate::textos::en_ingles() { format!("Does {modelo} show this number?") } else { format!("¿Sale este número en la {modelo}?") };
            d.y += d.parrafo(24.0, d.y, 312.0, (20.0, 26.0), Fuerte, c.tinta, &t) + 18.0;
            // Que quepan también códigos más largos
            let mut tam = 76.0;
            while d.ancho(codigo, tam, Medio) + tam * 0.12 * codigo.len() as f32 > 312.0 {
                tam -= 2.0;
            }
            let e = d.l.escala;
            d.l.textos.push(Texto { t: codigo.clone().into(), x: 21.0 * e, y: (d.y + 38.0) * e, tam: tam * e, peso: Medio, color: c.tinta, aire: tam * 0.12 * e });
            d.y += 94.0;
            let x = d.boton_justo(24.0, tr("Sí, es el mismo", "Yes, same number"), true, Accion::Contestar(num, true, false));
            d.boton_justo(x + 8.0, "No", false, Accion::Contestar(num, false, false));
            d.y += 62.0;
            d.y += d.parrafo(24.0, d.y, 312.0, (14.0, 20.0), Normal, c.gris, tr(
                "Después pulsa OK en la cámara. Solo hay que hacerlo una vez.", "Then press OK on the camera. You only do this once.")) + 24.0;
        }
        Que::Borrados { id, camara, n } => {
            let t = match (en_ingles(), n) {
                (false, 1) => "Falta en el PC 1 archivo que ya copié".into(),
                (false, _) => format!("Faltan en el PC {n} archivos que ya copié"),
                (true, 1) => "1 file I had copied is gone from this PC".into(),
                (true, _) => format!("{n} files I had copied are gone from this PC"),
            };
            d.y += d.parrafo(24.0, d.y, 312.0, (20.0, 26.0), Fuerte, c.tinta, &t) + 6.0;
            let t = if en_ingles() { format!("They are still on {camara}'s card.") } else { format!("{} los sigue teniendo en la tarjeta.", la(camara)) };
            d.y += d.parrafo(24.0, d.y, 312.0, (14.0, 20.0), Normal, c.gris, &t) + 18.0;
            opcion(d, tr("Copiarlos otra vez", "Copy them again"), tr("Vuelven a su carpeta", "Back to their folder").into(), Accion::OtraVez(id.clone(), true));
            opcion(d, tr("Dejarlos así", "Leave them"), tr("No volveré a preguntar por estos", "I won't ask about these again").into(), Accion::OtraVez(id.clone(), false));
            d.y += 16.0;
        }
        Que::Primera { camara, n, bytes } => {
            let t = if crate::textos::en_ingles() { format!("{camara} already has {}", archivos(*n)) } else { format!("{} ya tiene {}", la(camara), archivos(*n)) };
            d.y += d.parrafo(24.0, d.y, 312.0, (20.0, 26.0), Fuerte, c.tinta, &t) + 18.0;
            // A unos 13 MB/s, que es lo medido
            let tiempo = duracion(bytes / 13_000_000);
            let ops = [
                (if *n == 1 { tr("Copiarlo", "Copy it") } else { tr("Copiarlos todos", "Copy them all") },
                    format!("{}, {} {tiempo}", tamano(*bytes), tr("unos", "about")), true),
                (tr("Solo lo que haga desde ahora", "Only what I shoot from now on"),
                    tr("Lo anterior se queda en la tarjeta", "The rest stays on the card").into(), false),
            ];
            for (a, b, si) in ops {
                opcion(d, a, b, Accion::Contestar(num, si, recordar));
            }
            // Casilla: lo que se elija vale también para las próximas
            d.zona(12.0, d.y, 336.0, 44.0, Accion::Recordar);
            let cy = d.y + 22.0;
            if recordar {
                d.l.redondo(24.0, cy - 9.0, 18.0, 18.0, 4.0, c.boton);
                d.l.linea(24.0, cy - 9.0, &[(4.5, 9.3), (7.8, 12.5), (13.5, 5.8)], 1.8, c.en_boton);
            } else {
                d.l.borde(24.0, cy - 9.0, 18.0, 18.0, 4.0, 1.5, c.aro);
            }
            d.texto(52.0, cy, 290.0, 14.0, Normal, c.tinta, tr("Hacer lo mismo con las próximas cámaras", "Do the same with the next cameras"));
            d.y += 60.0;
        }
    }
}

/// Un botón grande con una línea debajo que explica qué pasa.
fn opcion(d: &mut D, a: &'static str, b: String, accion: Accion) {
    let c = d.c;
    let encima = d.zona(24.0, d.y, 312.0, 64.0, accion);
    d.l.redondo(24.0, d.y, 312.0, 64.0, 8.0, if encima { c.linea } else { c.campo });
    d.texto(41.0, d.y + 22.0, 280.0, 15.0, Medio, c.tinta, a);
    d.texto(41.0, d.y + 43.0, 280.0, 13.0, Normal, c.gris, b);
    d.y += 72.0;
}

const RAWS_POR_PAGINA: usize = 5;

/// Vídeos RAW de una cámara, para elegir cuáles se copian.
fn raws(d: &mut D, v: &Vista, id: &str, pagina: usize) {
    let c = d.c;
    d.cabecera(tr("Vídeos RAW", "RAW videos").into(), Pantalla::Camara(id.into()));
    let vacio = Vec::new();
    let viva = v.e.conectadas().find(|c| c.id == id);
    let l = viva.map_or(&vacio, |c| &c.raws);
    if l.is_empty() {
        let t = if viva.is_some() { tr("No hay ninguno en la cámara.", "There are none on the camera.") } else { tr("Conecta la cámara para verlos.", "Connect the camera to see them.") };
        d.y += d.parrafo(20.0, d.y + 8.0, 320.0, (14.0, 20.0), Normal, c.gris, t) + 28.0;
        return;
    }
    let copiando = viva.is_some_and(|c| matches!(c.fase, Fase::Copiando { .. }));
    let solos = v.aj.opcion(id, "raw", false);
    let pagina = pagina.min((l.len() - 1) / RAWS_POR_PAGINA);
    for r in l.iter().skip(pagina * RAWS_POR_PAGINA).take(RAWS_POR_PAGINA) {
        let uno = |si| Accion::PedirRaw(id.into(), vec![(r.nombre.clone(), r.fecha.clone())], si);
        let cy = d.y + 28.0;
        let w = match r.estado {
            EstadoRaw::EnTarjeta if solos => d.a_la_derecha(340.0, cy, 13.0, Normal, c.gris, tr("En cola", "Queued")),
            EstadoRaw::EnTarjeta => d.enlace(340.0, cy, tr("Importar", "Import"), uno(true)),
            EstadoRaw::Pedido => d.enlace(340.0, cy, tr("Cancelar", "Cancel"), uno(false)),
            EstadoRaw::Copiado => d.a_la_derecha(340.0, cy, 13.0, Normal, c.gris, tr("Importado", "Imported")),
        };
        d.texto(20.0, cy - 10.0, 300.0 - w, 14.0, Medio, c.tinta, r.nombre.clone());
        let mut t = format!("{}, {}", tamano(r.tam), dia_y_hora(&r.fecha));
        if r.estado == EstadoRaw::Pedido {
            t += if copiando { tr(", en cola", ", queued") } else { tr(", pendiente", ", pending") };
        }
        d.texto(20.0, cy + 10.0, 300.0 - w, 13.0, Normal, c.gris, t);
        d.y += 56.0;
    }
    if l.len() > RAWS_POR_PAGINA {
        let ultima = (l.len() - 1) / RAWS_POR_PAGINA;
        let cy = d.y + 22.0;
        d.texto(20.0, cy, 160.0, 13.0, Normal, c.gris, format!("{} {} {}", pagina + 1, tr("de", "of"), ultima + 1));
        let mut der = 340.0;
        if pagina < ultima {
            der -= d.enlace(der, cy, tr("Anteriores", "Older"), Accion::Pagina(pagina + 1)) + 24.0;
        }
        if pagina > 0 {
            d.enlace(der, cy, tr("Más nuevos", "Newer"), Accion::Pagina(pagina - 1));
        }
        d.y += 44.0;
    }
    let quedan: Vec<&Raw> = l.iter().filter(|r| r.estado == EstadoRaw::EnTarjeta).collect();
    d.y += 12.0;
    if !quedan.is_empty() && !solos {
        let total: u64 = quedan.iter().map(|r| r.tam).sum();
        let cuales = quedan.iter().map(|r| (r.nombre.clone(), r.fecha.clone())).collect();
        let t = if quedan.len() == 1 { tr("Importarlo", "Import it") } else { tr("Importar todos", "Import all") };
        d.boton(20.0, 320.0, format!("{t} ({})", tamano(total)), false, Accion::PedirRaw(id.into(), cuales, true));
        d.y += 64.0;
    } else {
        d.y += 8.0;
    }
}

fn sin_conexion(v: &Vista, id: &str) -> String {
    match v.aj.visto(id) {
        Some(t) => format!("{} {}", tr("Desconectada desde", "Disconnected since"), cuando(t)),
        None => tr("Desconectada", "Disconnected").into(),
    }
}

fn camaras(d: &mut D, v: &Vista) {
    let c = d.c;
    d.cabecera(tr("Cámaras", "Cameras").into(), Pantalla::Principal);
    let lista = v.aj.camaras();
    for (id, nombre) in &lista {
        let viva = v.e.conectadas().find(|c| c.id == *id);
        let (luz, texto) = match viva.map(|c| (&c.fase, c.datos.bateria)) {
            None => (None, sin_conexion(v, id)),
            Some((f, b)) => {
                let (luz, mut t) = match f {
                    Fase::Copiando { vel, .. } => {
                        let t = format!("{} {vel:.0} MB/s", tr("Copiando a", "Copying at"));
                        (Some(c.verde), t)
                    }
                    Fase::Grabando | Fase::Ocupada => (Some(c.rojo), tr("Grabando", "Recording").to_string()),
                    Fase::Comprobando { hecho, .. } => (Some(c.verde), format!("{} {}", tr("Comprobando la tarjeta,", "Checking the card,"), por_ciento(*hecho))),
                    Fase::SinSitio { .. } => (Some(c.ambar), tr("Sin sitio en el disco", "Disk full").to_string()),
                    _ if !v.aj.opcion(id, "copiar", true) => (Some(c.verde), tr("Conectada, sin copiar", "Connected, not copying").to_string()),
                    _ if viva.is_some_and(|c| c.dir.is_none()) => (Some(c.verde), tr("Por cable", "Over USB").to_string()),
                    _ => (Some(c.verde), tr("Por Wi-Fi", "Over Wi-Fi").to_string()),
                };
                if let Some(b) = b {
                    t += &if crate::textos::en_ingles() { format!(", battery {b}%") } else { format!(", batería al {b} %") };
                }
                (luz, t)
            }
        };
        if d.zona(8.0, d.y, 344.0, 60.0, Accion::Ir(Pantalla::Camara(id.clone()))) {
            d.l.redondo(8.0, d.y, 344.0, 60.0, 8.0, c.campo);
        }
        d.luz(20.0, d.y + 30.0, luz);
        d.texto(39.0, d.y + 20.0, 270.0, 15.0, Fuerte, c.tinta, nombre.clone());
        d.texto(39.0, d.y + 40.0, 270.0, 13.0, Normal, c.gris, texto);
        d.flecha(328.0, d.y + 30.0);
        d.y += 60.0;
    }
    if lista.is_empty() {
        d.y += d.parrafo(20.0, d.y + 8.0, 320.0, (14.0, 20.0), Normal, c.gris, tr("Todavía no hay ninguna.", "None yet.")) + 8.0;
    }
    d.y += 12.0;
    let t = if lista.is_empty() { tr("Conectar una cámara", "Connect a camera") } else { tr("Conectar otra cámara", "Connect another camera") };
    d.boton(20.0, 320.0, t, lista.is_empty(), Accion::Ir(Pantalla::Anadir));
    d.y += 64.0;
}

fn anadir(d: &mut D, v: &Vista) {
    let c = d.c;
    d.cabecera(tr("Conectar una cámara", "Connect a camera").into(), Pantalla::Camaras);
    d.y += 14.0;
    let red = match &v.red {
        Some(r) => (format!("{} {r}", tr("Elige la red", "Choose the network")), tr("Es la misma que usa este PC", "The same one this PC uses")),
        None => (tr("Elige tu red Wi-Fi", "Choose your Wi-Fi network").to_string(), tr("La del mismo router que este PC", "From the same router as this PC")),
    };
    let pasos = [
        (tr("Abre Connect to computer", "Open Connect to computer").to_string(), tr("Está en el menú de red de la cámara", "It is in the camera's network menu")),
        (tr("Crea un perfil nuevo", "Create a new profile").to_string(), "Network settings, Create profile, Search for Wi-Fi network"),
        red,
    ];
    for (i, (a, b)) in pasos.into_iter().enumerate() {
        d.texto(20.0, d.y + 10.0, 14.0, 15.0, Fuerte, c.gris, format!("{}", i + 1));
        d.y += d.parrafo(48.0, d.y, 292.0, (15.0, 20.0), Medio, c.tinta, &a) + 2.0;
        d.y += d.parrafo(48.0, d.y, 292.0, (13.0, 18.0), Normal, c.gris, b) + 18.0;
    }
    d.y += 8.0;
    let hace = |t: &std::time::Instant, s| t.elapsed() < Duration::from_secs(s);
    let (luz, a, b) = if let Some((m, _)) = v.e.incompatible.as_ref().filter(|x| hace(&x.1, 60)) {
        (Some(c.ambar), if en_ingles() { format!("I found a {m}") } else { format!("He encontrado una {m}") },
            tr("No me deja leer la tarjeta por Wi-Fi", "It won't let me read its card over Wi-Fi"))
    } else if v.e.no_acepta.as_ref().is_some_and(|x| hace(&x.1, 90)) {
        (Some(c.ambar), tr("Hay una que no acepta este PC", "One does not accept this PC").to_string(), tr("Crea en ella un perfil nuevo", "Create a new profile on it"))
    } else {
        (None, tr("Buscando", "Searching").to_string(), tr("Cuando aparezca, te enseñaré un código", "When it shows up, you'll see a code"))
    };
    d.l.redondo(20.0, d.y, 320.0, 60.0, 8.0, c.campo);
    d.luz(36.0, d.y + 30.0, luz);
    d.texto(57.0, d.y + 20.0, 270.0, 15.0, Fuerte, c.tinta, a);
    d.texto(57.0, d.y + 40.0, 270.0, 13.0, Normal, c.gris, b);
    d.y += 68.0;
    d.y += 4.0;
    d.y += d.parrafo(20.0, d.y, 320.0, (13.0, 18.0), Normal, c.gris, tr("O conéctala con un cable USB y enciéndela: no hay que configurar nada.", "Or connect it with a USB cable and turn it on: there's nothing to set up."));
    let t = tr("No aparece", "It doesn't show up");
    let w = d.ancho(t, 13.0, Medio);
    let cy = d.y + 22.0;
    d.enlace(20.0 + w, cy, t, Accion::Ir(Pantalla::NoAparece));
    d.y += 56.0;
}

fn ajustes(d: &mut D, v: &Vista) {
    d.cabecera(tr("Ajustes", "Settings").into(), Pantalla::Principal);
    let cy = d.fila(tr("Guardar en", "Save to"), &v.carpeta, 90.0);
    d.enlace(340.0, cy, tr("Cambiar", "Change"), Accion::ElegirCarpeta);
    let cy = d.fila(tr("Una carpeta por", "One folder per"), "", 180.0);
    let por = v.aj.texto("orden").as_deref() == Some("camara");
    d.par(cy, (tr("Día", "Day"), Accion::PorCamara(false)), (tr("Cámara", "Camera"), Accion::PorCamara(true)), !por);
    d.separador();
    for (k, t) in [("fotos", tr("Fotos", "Photos")), ("videos", tr("Vídeos normales", "Regular videos")),
        ("proxies", tr("Proxies de vídeos RAW", "Proxies of RAW videos"))] {
        let si = v.aj.si(k, true);
        let cy = d.fila(t, "", 60.0);
        d.interruptor(cy, si, Accion::Alternar(k, !si));
    }
    d.separador();
    let cy = d.fila(tr("Cámara nueva", "New camera"), "", 205.0);
    let cual = match v.aj.nuevas() { None => 0, Some(true) => 1, Some(false) => 2 };
    d.varias(cy, 9.0, vec![(tr("Preguntar", "Ask"), Accion::Nuevas(None)), (tr("Todo", "All"), Accion::Nuevas(Some(true))),
        (tr("Lo nuevo", "New only"), Accion::Nuevas(Some(false)))], cual);
    let cy = d.fila(tr("Abrir con Windows", "Start with Windows"), "", 60.0);
    d.interruptor(cy, v.inicio, Accion::Inicio(!v.inicio));
    let si = v.aj.si("avisar", false);
    let cy = d.fila(tr("Avisarme al terminar", "Notify me when done"), "", 60.0);
    d.interruptor(cy, si, Accion::Alternar("avisar", !si));
    let cy = d.fila(tr("Idioma", "Language"), "", 180.0);
    let en = crate::textos::en_ingles();
    d.par(cy, ("Español", Accion::Ingles(false)), ("English", Accion::Ingles(true)), !en);
    use crate::actualizar::{Novedad, VERSION};
    let titulo = format!("{} {VERSION}", tr("Versión", "Version"));
    let (abajo, boton) = match &v.e.novedad {
        Novedad::SinMirar => (String::new(), Some((tr("Buscar actualización", "Check for updates"), Accion::BuscarVersion))),
        Novedad::Mirando => (tr("Mirando si hay una nueva", "Checking for a new one").into(), None),
        Novedad::YaEsLaUltima => (tr("Es la última", "It's the latest").into(), Some((tr("Volver a mirar", "Check again"), Accion::BuscarVersion))),
        Novedad::Hay(n) => (format!("{} {}", tr("Hay una nueva, la", "There is a new one,"), n.numero), Some((tr("Actualizar", "Update"), Accion::Actualizar))),
        Novedad::Bajando(n) => (format!("{} {n} %", tr("Descargando la nueva,", "Downloading the new one,")), None),
        Novedad::Instalando => (tr("Se cierra y vuelve en unos segundos", "Closing, back in a few seconds").into(), None),
        Novedad::SinRespuesta => (tr("GitHub no contesta", "GitHub doesn't answer").into(), Some((tr("Reintentar", "Try again"), Accion::BuscarVersion))),
        Novedad::NoInstalada => (tr("No se ha podido instalar", "It could not be installed").into(), Some((tr("Reintentar", "Try again"), Accion::BuscarVersion))),
        Novedad::NoCoincide => (tr("Llegó mal, no instalada", "Damaged, not installed").into(), Some((tr("Reintentar", "Try again"), Accion::BuscarVersion))),
    };
    let cy = d.fila(titulo, &abajo, if boton.is_some() { 145.0 } else { 0.0 });
    if let Some((t, a)) = boton {
        d.enlace(340.0, cy, t, a);
    }
    d.texto(20.0, d.y + 19.0, 320.0, 13.0, Normal, d.c.gris, tr("Nunca borro nada de la cámara", "I never delete anything on the camera"));
    d.y += 44.0;
}

/// Los cinco dibujos del icono de la bandeja. Se distinguen por la forma, no solo por el color.
pub fn icono(s: &Situacion, pregunta: bool, claro: bool, px: &mut [u32], lado: usize) {
    let c = if claro { &CLARO } else { &OSCURO };
    let mut l = Lienzo::nuevo(px, lado, lado, lado as f32 / 16.0);
    l.limpiar(0);
    let t = if claro { 0xFF1A1D1F } else { 0xFFF1F3F4 };
    let va = match s {
        _ if pregunta => None,
        Situacion::Copiando { cual, total, hecho, .. } => Some(avance(*cual, *total, *hecho)),
        Situacion::Comprobando { hecho, .. } => Some(*hecho),
        _ => None,
    };
    let parte = if let Some(x) = va {
        l.aro(8.0, 8.0, 6.2, 1.5, 1.0, (t & 0xFFFFFF) | 0x59000000);
        x.clamp(0.03, 1.0)
    } else {
        1.0
    };
    l.aro(8.0, 8.0, 6.2, 1.5, parte, t);
    let pide = |l: &mut Lienzo| {
        let ambar = if claro { 0xFFB26A00 } else { c.ambar };
        l.linea(8.0, 0.0, &[(0.0, 5.3), (0.0, 7.9)], 1.8, ambar);
        l.circulo(8.0, 11.0, 1.1, ambar);
    };
    match s {
        _ if pregunta => pide(&mut l),
        Situacion::SinSitio { .. } | Situacion::NoAcepta(_) | Situacion::SinCarpeta(_) | Situacion::Incompatible(_) => pide(&mut l),
        Situacion::Copiando { .. } => l.circulo(8.0, 8.0, 2.6, c.verde),
        Situacion::Grabando(_) | Situacion::Ocupada(_) => l.circulo(8.0, 8.0, 4.0, c.rojo),
        Situacion::AlDia | Situacion::Preparando(_) | Situacion::Emparejando(_) | Situacion::Comprobando { .. } => l.circulo(8.0, 8.0, 2.0, t),
        Situacion::Esperando => {}
    }
}

/// Frase corta para cuando se pasa el ratón por el icono.
pub fn resumen(e: &Estado) -> String {
    let t = match e.situacion() {
        _ if e.urge() => tr("Una cámara te espera", "A camera is waiting for you").into(),
        _ if !e.preguntas.is_empty() => tr("Faltan archivos en el PC", "Files are missing from this PC").into(),
        Situacion::SinSitio { .. } => tr("No queda sitio en el disco", "The disk is full").into(),
        Situacion::Copiando { cual, total, .. } => copiando(cual, total),
        Situacion::Grabando(n) => format!("{n}: {}", tr("grabando", "recording")),
        Situacion::Ocupada(n) => format!("{n}: {}", tr("ocupada", "busy")),
        Situacion::SinCarpeta(_) => tr("No encuentro la carpeta", "I can't find the folder").into(),
        Situacion::Comprobando { camara, .. } => format!("{camara}: {}", tr("comprobando la tarjeta", "checking the card")),
        Situacion::Preparando(_) | Situacion::Emparejando(_) => tr("Conectando", "Connecting").into(),
        Situacion::NoAcepta(n) => format!("{n}: {}", tr("no acepta este PC", "does not accept this PC")),
        Situacion::Incompatible(n) => format!("{n}: {}", tr("no me deja leer la tarjeta", "won't let me read its card")),
        Situacion::AlDia => tr("Todo al día", "All caught up").into(),
        Situacion::Esperando => tr("Esperando a la cámara", "Waiting for the camera").into(),
    };
    format!("betterWTU\n{t}")
}
