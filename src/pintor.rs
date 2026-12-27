//! Dibujar formas suaves en memoria, sin librerías gráficas. El texto se apunta y lo pinta
//! después el sistema: Windows con su propia letra.

use std::borrow::Cow;

/// Color 0xAARRGGBB.
pub type Color = u32;

#[derive(Clone, Copy, PartialEq, Debug, Eq, Hash)]
pub enum Peso {
    Normal,
    Medio,
    Fuerte,
}

/// Lo que hace falta saber de la letra para colocarla. Medidas en píxeles.
pub trait Letras {
    fn ancho(&mut self, t: &str, tam: f32, peso: Peso) -> f32;
}

pub struct Texto {
    pub t: Cow<'static, str>,
    pub x: f32,
    /// Centro vertical de la línea
    pub y: f32,
    pub tam: f32,
    pub peso: Peso,
    pub color: Color,
    /// Espacio extra entre letras
    pub aire: f32,
}

pub struct Img {
    pub w: usize,
    pub h: usize,
    /// 0xFFRRGGBB por filas
    pub px: Vec<u32>,
}

/// Superficie de dibujo. Las medidas que recibe son del diseño; `escala` las pasa a píxeles.
pub struct Lienzo<'a> {
    pub px: &'a mut [u32],
    pub w: usize,
    pub h: usize,
    pub escala: f32,
    pub textos: Vec<Texto>,
}

fn mezclar(fondo: u32, c: Color, cob: f32) -> u32 {
    let a = (c >> 24) as f32 / 255.0 * cob;
    if a <= 0.002 {
        return fondo;
    }
    // El fondo puede ser transparente (el icono de la bandeja): alfa premultiplicado
    let f = |s: u32| {
        let (n, v) = ((c >> s & 255) as f32, (fondo >> s & 255) as f32);
        ((n * a + v * (1.0 - a)) + 0.5) as u32
    };
    let fa = (fondo >> 24) as f32;
    ((255.0 * a + fa * (1.0 - a) + 0.5) as u32) << 24 | f(16) << 16 | f(8) << 8 | f(0)
}

impl<'a> Lienzo<'a> {
    pub fn nuevo(px: &'a mut [u32], w: usize, h: usize, escala: f32) -> Self {
        assert!(px.len() >= w * h);
        Self { px, w, h, escala, textos: Vec::new() }
    }

    pub fn limpiar(&mut self, c: Color) {
        self.px.fill(c);
    }

    /// Pinta lo que esté a menos de medio píxel del borde de la forma. `dist` es negativa dentro.
    fn forma(&mut self, caja: [f32; 4], c: Color, dist: impl Fn(f32, f32) -> f32) {
        let [x0, y0, x1, y1] = caja;
        let (x0, y0) = ((x0.floor() as i64 - 1).max(0) as usize, (y0.floor() as i64 - 1).max(0) as usize);
        let (x1, y1) = (((x1.ceil() + 1.0).max(0.0) as usize).min(self.w), ((y1.ceil() + 1.0).max(0.0) as usize).min(self.h));
        for y in y0..y1 {
            for x in x0..x1 {
                let cob = (0.5 - dist(x as f32 + 0.5, y as f32 + 0.5)).clamp(0.0, 1.0);
                if cob > 0.0 {
                    let p = &mut self.px[y * self.w + x];
                    *p = mezclar(*p, c, cob);
                }
            }
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        self.redondo(x, y, w, h, 0.0, c);
    }

    fn d_redondo(x: f32, y: f32, w: f32, h: f32, r: f32) -> impl Fn(f32, f32) -> f32 {
        let (cx, cy, mw, mh) = (x + w / 2.0, y + h / 2.0, w / 2.0 - r, h / 2.0 - r);
        move |px, py| {
            let (a, b) = ((px - cx).abs() - mw, (py - cy).abs() - mh);
            a.max(0.0).hypot(b.max(0.0)) + a.max(b).min(0.0) - r
        }
    }

    pub fn redondo(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
        let e = self.escala;
        // Los bordes rectos, en píxeles enteros para que salgan nítidos
        let (x, y, x1, y1) = ((x * e).round(), (y * e).round(), ((x + w) * e).round(), ((y + h) * e).round());
        self.forma([x, y, x1, y1], c, Self::d_redondo(x, y, x1 - x, y1 - y, r * e));
    }

    pub fn borde(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, grosor: f32, c: Color) {
        let e = self.escala;
        let (x, y, x1, y1) = ((x * e).round(), (y * e).round(), ((x + w) * e).round(), ((y + h) * e).round());
        let g = (grosor * e).round().max(1.0);
        let d = Self::d_redondo(x, y, x1 - x, y1 - y, r * e);
        self.forma([x, y, x1, y1], c, move |a, b| {
            let v = d(a, b);
            v.max(-v - g)
        });
    }

    pub fn circulo(&mut self, cx: f32, cy: f32, r: f32, c: Color) {
        let e = self.escala;
        let (cx, cy, r) = (cx * e, cy * e, r * e);
        self.forma([cx - r, cy - r, cx + r, cy + r], c, move |x, y| (x - cx).hypot(y - cy) - r);
    }

    /// Anillo de radio `r` (a la mitad del trazo). `parte` de 0 a 1, desde arriba y a la derecha.
    pub fn aro(&mut self, cx: f32, cy: f32, r: f32, grosor: f32, parte: f32, c: Color) {
        let e = self.escala;
        let (cx, cy, r, g) = (cx * e, cy * e, r * e, grosor * e / 2.0);
        let fin = parte * std::f32::consts::TAU;
        let punta = (cx + r * fin.sin(), cy - r * fin.cos());
        self.forma([cx - r - g, cy - r - g, cx + r + g, cy + r + g], c, move |x, y| {
            let mut ang = (x - cx).atan2(cy - y);
            if ang < 0.0 {
                ang += std::f32::consts::TAU;
            }
            if parte >= 1.0 || ang <= fin {
                ((x - cx).hypot(y - cy) - r).abs() - g
            } else {
                (x - cx).hypot(y - cy + r).min((x - punta.0).hypot(y - punta.1)) - g
            }
        });
    }

    /// Línea quebrada con puntas redondas.
    pub fn linea(&mut self, x: f32, y: f32, puntos: &[(f32, f32)], grosor: f32, c: Color) {
        let e = self.escala;
        let p: Vec<(f32, f32)> = puntos.iter().map(|(a, b)| ((x + a) * e, (y + b) * e)).collect();
        let g = grosor * e / 2.0;
        let min = |f: fn(&(f32, f32)) -> f32| p.iter().map(f).fold(f32::MAX, f32::min) - g;
        let max = |f: fn(&(f32, f32)) -> f32| p.iter().map(f).fold(f32::MIN, f32::max) + g;
        let caja = [min(|q| q.0), min(|q| q.1), max(|q| q.0), max(|q| q.1)];
        self.forma(caja, c, |x, y| {
            p.windows(2).map(|s| {
                let ((ax, ay), (bx, by)) = (s[0], s[1]);
                let (vx, vy) = (bx - ax, by - ay);
                let t = (((x - ax) * vx + (y - ay) * vy) / (vx * vx + vy * vy).max(1e-6)).clamp(0.0, 1.0);
                (x - ax - vx * t).hypot(y - ay - vy * t)
            }).fold(f32::MAX, f32::min) - g
        });
    }

    /// La imagen ya viene a su medida en píxeles.
    pub fn imagen(&mut self, x: f32, y: f32, i: &Img, r: f32) {
        let e = self.escala;
        let (x0, y0) = ((x * e).round(), (y * e).round());
        let d = Self::d_redondo(x0, y0, i.w as f32, i.h as f32, r * e);
        for b in 0..i.h {
            for a in 0..i.w {
                let (px, py) = (x0 as usize + a, y0 as usize + b);
                if px >= self.w || py >= self.h {
                    continue;
                }
                let cob = if r == 0.0 { 1.0 } else { (0.5 - d(px as f32 + 0.5, py as f32 + 0.5)).clamp(0.0, 1.0) };
                let p = &mut self.px[py * self.w + px];
                *p = mezclar(*p, i.px[b * i.w + a], cob);
            }
        }
    }
}
