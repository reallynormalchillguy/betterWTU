//! Memoria de la app: qué se ha copiado ya, el número que identifica al PC y las cámaras vistas.

use crate::modelo::{fechas_iguales, Archivo};
use chrono::{Local, NaiveTime, TimeZone};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Lista de archivos ya tratados. Se guarda una línea por archivo: si se va la luz,
/// como mucho se pierde la última.
pub struct Registro {
    f: File,
    hechos: HashMap<(String, String, u32), Vec<Hecho>>,
    /// Lo último que se ha copiado: cuándo (segundos) y dónde. Lo más nuevo, al final.
    recientes: Vec<(i64, PathBuf)>,
}

/// Un archivo del que ya no hay que preocuparse. Sin ruta si el usuario prefirió no copiarlo.
struct Hecho {
    fecha: String,
    ruta: Option<PathBuf>,
}

/// Con esto basta para contar lo de hoy y enseñar las últimas fotos.
const RECIENTES: usize = 5000;

impl Registro {
    pub fn abrir(ruta: &Path) -> io::Result<Self> {
        let mut f = OpenOptions::new().read(true).append(true).create(true).open(ruta)?;
        let mut t = Vec::new();
        f.read_to_end(&mut t)?;
        if t.last().is_some_and(|c| *c != b'\n') {
            f.seek(SeekFrom::End(0))?;
            f.write_all(b"\n")?;
        }
        let mut r = Self { f, hechos: HashMap::new(), recientes: Vec::new() };
        for l in t.split(|c| *c == b'\n') {
            let Ok(v) = serde_json::from_slice::<Value>(l) else { continue };
            let s = |k: &str| v[k].as_str().map(str::to_string);
            if let (Some(c), Some(n), Some(d), Some(t)) =
                (s("camara"), s("nombre"), s("fecha"), v["tam"].as_u64())
            {
                r.hacer((c, n, t as u32), d, s("ruta").map(PathBuf::from), v["olvidar"] == true);
                if let Some(ruta) = s("ruta") {
                    r.recientes.push((v["cuando"].as_i64().unwrap_or(0), ruta.into()));
                }
            }
        }
        r.recortar();
        Ok(r)
    }

    fn recortar(&mut self) {
        if self.recientes.len() > RECIENTES {
            self.recientes.drain(..self.recientes.len() - RECIENTES);
        }
    }

    /// Fotos y vídeos copiados hoy.
    pub fn hoy(&self) -> (usize, usize) {
        let inicio = Local::now().date_naive().and_time(NaiveTime::MIN);
        let inicio = Local.from_local_datetime(&inicio).earliest().map_or(i64::MAX, |t| t.timestamp());
        let de_hoy = || self.recientes.iter().rev().take_while(|(t, _)| *t >= inicio);
        let videos = de_hoy().filter(|(_, r)| es_video(r)).count();
        (de_hoy().count() - videos, videos)
    }

    /// Las últimas copias que siguen en su sitio, la más nueva primero.
    pub fn ultimas(&self, n: usize) -> Vec<PathBuf> {
        self.recientes.iter().rev().take(200).map(|(_, r)| r).filter(|r| r.is_file()).take(n).cloned().collect()
    }

    pub fn hecho(&self, camara: &str, a: &Archivo) -> bool {
        self.buscar(camara, a).is_some()
    }

    fn buscar(&self, camara: &str, a: &Archivo) -> Option<&Hecho> {
        let v = self.hechos.get(&(camara.to_string(), a.nombre.clone(), a.tam32))?;
        v.iter().find(|h| fechas_iguales(&h.fecha, &a.fecha))
    }

    /// Dónde se copió, si se copió.
    pub fn donde(&self, camara: &str, a: &Archivo) -> Option<&Path> {
        self.buscar(camara, a)?.ruta.as_deref()
    }

    /// Se copió, pero ya no está en el PC.
    pub fn borrado(&self, camara: &str, a: &Archivo) -> bool {
        self.donde(camara, a).is_some_and(|r| !r.is_file() && disco_puesto(r))
    }

    /// Lo último que se apunta de un archivo es lo que vale.
    fn hacer(&mut self, k: (String, String, u32), fecha: String, ruta: Option<PathBuf>, olvidar: bool) {
        let v = self.hechos.entry(k).or_default();
        let i = v.iter().position(|h| fechas_iguales(&h.fecha, &fecha));
        let antes = i.map(|i| v.remove(i));
        if !olvidar {
            v.push(Hecho { fecha, ruta });
        } else if let Some(r) = antes.and_then(|h| h.ruta) {
            // Que al copiarlo otra vez no cuente doble
            self.recientes.retain(|x| x.1 != r);
        }
    }

    /// Como si nunca se hubieran copiado.
    pub fn olvidar(&mut self, camara: &str, lista: &[Archivo]) -> io::Result<()> {
        let l: Vec<_> = lista.iter().map(|a| (a, None)).collect();
        self.escribir(camara, &l, true)
    }

    /// La ruta es None cuando el usuario prefirió no copiar lo que ya había.
    pub fn apuntar(&mut self, camara: &str, lista: &[(&Archivo, Option<&Path>)]) -> io::Result<()> {
        self.escribir(camara, lista, false)
    }

    fn escribir(&mut self, camara: &str, lista: &[(&Archivo, Option<&Path>)], olvidar: bool) -> io::Result<()> {
        let mut t = String::new();
        for (a, ruta) in lista {
            let mut l = json!({
                "camara": camara, "nombre": a.nombre, "tam": a.tam32, "fecha": a.fecha,
                "ruta": ruta.map(|r| r.to_string_lossy()), "cuando": ahora(),
            });
            if olvidar {
                l["olvidar"] = json!(true);
            }
            t += &format!("{l}\n");
        }
        self.f.write_all(t.as_bytes())?;
        self.f.sync_data()?;
        for (a, ruta) in lista {
            if let Some(r) = ruta {
                self.recientes.push((ahora(), r.to_path_buf()));
            }
            let k = (camara.to_string(), a.nombre.clone(), a.tam32);
            self.hacer(k, a.fecha.clone(), ruta.map(Path::to_path_buf), olvidar);
        }
        self.recortar();
        Ok(())
    }
}

/// Si el disco no está enchufado, no se sabe nada de sus archivos: no es que se hayan borrado.
fn disco_puesto(r: &Path) -> bool {
    r.ancestors().last().is_some_and(Path::is_dir)
}

fn ahora() -> i64 {
    Local::now().timestamp()
}

pub fn es_video(r: &Path) -> bool {
    let e = r.extension().map(|e| e.to_string_lossy().to_ascii_uppercase()).unwrap_or_default();
    matches!(&*e, "MP4" | "MOV" | "M4V" | "3GP" | "R3D" | "NEV")
}

/// Qué se copia de una cámara.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reglas {
    pub copiar: bool,
    pub fotos: bool,
    pub videos: bool,
    pub proxies: bool,
    pub raw: bool,
}

/// Ajustes: identidad del PC y nombre de cada cámara.
pub struct Ajustes {
    ruta: PathBuf,
    v: Value,
    /// Nombres dados en esta sesión que aún no están guardados
    reservados: HashMap<String, String>,
}

fn guid_de_texto(t: &str) -> Option<[u8; 16]> {
    let h: String = t.chars().filter(|c| *c != '-').collect();
    if h.len() != 32 || !h.is_ascii() {
        return None;
    }
    let mut g = [0u8; 16];
    for (i, b) in g.iter_mut().enumerate() {
        *b = u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(g)
}

impl Ajustes {
    /// Si no hay identidad, reutiliza la de la prueba en Python para no emparejar otra vez.
    pub fn abrir(ruta: &Path, heredar: &[PathBuf]) -> io::Result<Self> {
        let v = match fs::read(ruta) {
            Ok(t) => serde_json::from_slice(&t).map_err(|_| {
                io::Error::other(format!("{} está dañado; no lo toco", ruta.display()))
            })?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => json!({}),
            Err(e) => return Err(e),
        };
        let mut a = Self { ruta: ruta.to_path_buf(), v, reservados: HashMap::new() };
        if a.guid().is_none() {
            let heredada = heredar.iter().find_map(|r| {
                let v: Value = serde_json::from_slice(&fs::read(r).ok()?).ok()?;
                let t = v["guid"].as_str()?;
                guid_de_texto(t)?;
                Some(t.to_string())
            });
            let guid = match heredada {
                Some(g) => g,
                None => {
                    let mut b = [0u8; 16];
                    getrandom::fill(&mut b).map_err(|e| io::Error::other(e.to_string()))?;
                    b.iter().map(|x| format!("{x:02x}")).collect()
                }
            };
            a.v["guid"] = json!(guid);
            a.guardar()?;
        }
        Ok(a)
    }

    fn guardar(&self) -> io::Result<()> {
        let tmp = self.ruta.with_extension("tmp");
        let mut f = File::create(&tmp)?;
        f.write_all(serde_json::to_string_pretty(&self.v)?.as_bytes())?;
        f.sync_all()?;
        drop(f);
        fs::rename(tmp, &self.ruta)
    }

    pub fn guid(&self) -> Option<[u8; 16]> {
        guid_de_texto(self.v["guid"].as_str()?)
    }

    /// Nombre para mostrar y para las carpetas. None si es la primera vez que la vemos.
    pub fn nombre_camara(&self, id: &str) -> Option<String> {
        self.v["camaras"][id].as_str().map(str::to_string)
    }

    /// Dos cámaras del mismo modelo se llamarán "ZR" y "ZR 2", aunque lleguen a la vez.
    pub fn reservar_nombre(&mut self, id: &str, modelo: &str) -> String {
        if let Some(n) = self.reservados.get(id) {
            return n.clone();
        }
        let base = crate::modelo::nombre_seguro(modelo);
        let guardados = self.v["camaras"].as_object();
        let usados: Vec<&str> = guardados
            .into_iter()
            .flat_map(|m| m.values().filter_map(Value::as_str))
            .chain(self.reservados.values().map(String::as_str))
            .collect();
        let libre = (1..)
            .map(|n| if n == 1 { base.clone() } else { format!("{base} {n}") })
            .find(|n| !usados.contains(&&**n))
            .unwrap();
        self.reservados.insert(id.to_string(), libre.clone());
        libre
    }

    /// Todas las cámaras emparejadas: identificador y nombre, por orden alfabético.
    pub fn camaras(&self) -> Vec<(String, String)> {
        let mut v: Vec<_> = self.v["camaras"].as_object().into_iter().flatten()
            .filter_map(|(i, n)| Some((i.clone(), n.as_str()?.to_string()))).collect();
        v.sort_by(|a, b| a.1.cmp(&b.1));
        v
    }

    /// Cambia el nombre con el que se guarda. false si no vale o ya lo tiene otra.
    pub fn renombrar(&mut self, id: &str, nuevo: &str) -> bool {
        let Some(n) = crate::modelo::nombre_carpeta(nuevo) else { return false };
        let igual = |o: &str| o.to_lowercase() == n.to_lowercase();
        if self.camaras().iter().any(|(i, o)| i != id && igual(o)) {
            return false;
        }
        self.reservados.remove(id);
        self.recordar_camara(id, &n).is_ok()
    }

    /// La quita de la lista. No se vuelve a conectar hasta que se empareje otra vez.
    pub fn olvidar(&mut self, id: &str) {
        self.reservados.remove(id);
        for k in ["camaras", "opciones", "visto", "pedidos"] {
            if let Some(m) = self.v[k].as_object_mut() {
                m.remove(id);
            }
        }
        let mut l = self.lista("olvidadas");
        l.push(id.to_string());
        self.poner("olvidadas", json!(l));
    }

    pub fn olvidada(&self, id: &str) -> bool {
        self.lista("olvidadas").iter().any(|o| o == id)
    }

    /// Al emparejar una cámara, vuelven a valer las de ese modelo que se olvidaron.
    pub fn recuperar(&mut self, modelo: &str) {
        let mut l = self.lista("olvidadas");
        let antes = l.len();
        l.retain(|o| o.split('#').next() != Some(modelo));
        if l.len() != antes {
            self.poner("olvidadas", json!(l));
        }
    }

    pub fn lista(&self, clave: &str) -> Vec<String> {
        self.v[clave].as_array().into_iter().flatten().filter_map(|t| Some(t.as_str()?.to_string())).collect()
    }

    pub fn si(&self, clave: &str, por_defecto: bool) -> bool {
        self.v[clave].as_bool().unwrap_or(por_defecto)
    }

    pub fn texto(&self, clave: &str) -> Option<String> {
        self.v[clave].as_str().map(str::to_string)
    }

    /// Guarda un ajuste. Si el disco falla, vale al menos hasta cerrar.
    pub fn poner(&mut self, clave: &str, v: Value) {
        self.v[clave] = v;
        let _ = self.guardar();
    }

    pub fn opcion(&self, id: &str, clave: &str, por_defecto: bool) -> bool {
        self.v["opciones"][id][clave].as_bool().unwrap_or(por_defecto)
    }

    pub fn poner_opcion(&mut self, id: &str, clave: &str, si: bool) {
        self.v["opciones"][id][clave] = json!(si);
        let _ = self.guardar();
    }

    /// El nombre con el que ya conocemos a esta cámara, aunque ahora venga por otro camino.
    pub fn conocida(&self, id: &str) -> String {
        if self.nombre_camara(id).is_some() || self.olvidada(id) {
            return id.into();
        }
        let otra = self.camaras().into_iter().map(|c| c.0).chain(self.lista("olvidadas"))
            .find(|o| crate::modelo::misma_camara(o, id));
        otra.unwrap_or_else(|| id.into())
    }

    /// Qué hacer con lo que ya tiene una cámara nueva. None: preguntar.
    pub fn nuevas(&self) -> Option<bool> {
        match self.v["nuevas"].as_str() {
            Some("todo") => Some(true),
            Some("nuevo") => Some(false),
            _ => None,
        }
    }

    /// Vídeos RAW que se ha pedido copiar a mano. Se guardan por si la cámara se apaga a medias.
    pub fn pedido(&self, id: &str, a: &Archivo) -> bool {
        self.v["pedidos"][id].as_array().into_iter().flatten()
            .any(|p| p[0] == a.nombre && p[1].as_str().is_some_and(|f| fechas_iguales(f, &a.fecha)))
    }

    pub fn pedir(&mut self, id: &str, nombre: &str, fecha: &str, si: bool) {
        let mut l = self.v["pedidos"][id].as_array().cloned().unwrap_or_default();
        l.retain(|p| p[0] != nombre || p[1] != fecha);
        if si {
            l.push(json!([nombre, fecha]));
        }
        self.v["pedidos"][id] = json!(l);
        let _ = self.guardar();
    }

    pub fn visto(&self, id: &str) -> Option<i64> {
        self.v["visto"][id].as_i64()
    }

    pub fn poner_visto(&mut self, id: &str) {
        if self.nombre_camara(id).is_some() {
            self.v["visto"][id] = json!(ahora());
            let _ = self.guardar();
        }
    }

    pub fn reglas(&self, id: &str) -> Reglas {
        Reglas {
            copiar: self.opcion(id, "copiar", true),
            fotos: self.si("fotos", true),
            videos: self.si("videos", true),
            proxies: self.si("proxies", true),
            raw: self.opcion(id, "raw", false),
        }
    }

    pub fn recordar_camara(&mut self, id: &str, nombre: &str) -> io::Result<()> {
        self.v["camaras"][id] = json!(nombre);
        self.guardar()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn carpeta(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("motor_{n}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn el_registro_sobrevive_a_un_corte() {
        let r = carpeta("reg").join("r.jsonl");
        let a = |n: &str| Archivo {
            nombre: n.into(), tam32: 5, fecha: "20261223T111338".into(), carpeta: false,
        };
        Registro::abrir(&r).unwrap().apuntar("c", &[(&a("1.NEF"), None)]).unwrap();
        // Línea a medias, como si se hubiera ido la luz
        OpenOptions::new().append(true).open(&r).unwrap().write_all(b"{\"camara\":\"c\",\"no").unwrap();
        Registro::abrir(&r).unwrap().apuntar("c", &[(&a("2.NEF"), None)]).unwrap();
        let x = Registro::abrir(&r).unwrap();
        assert!(x.hecho("c", &a("1.NEF")) && x.hecho("c", &a("2.NEF")));
        assert!(!x.hecho("otra", &a("1.NEF")) && !x.hecho("c", &a("3.NEF")));
        // Lo de hoy y lo último: solo cuenta lo que se copió de verdad
        let (f, v) = (r.with_file_name("F.NEF"), r.with_file_name("V.MOV"));
        fs::write(&f, "x").unwrap();
        let mut x = x;
        x.apuntar("c", &[(&a("F.NEF"), Some(&f)), (&a("V.MOV"), Some(&v))]).unwrap();
        for y in [&x, &Registro::abrir(&r).unwrap()] {
            assert_eq!((y.hoy(), y.ultimas(5)), ((1, 1), vec![f.clone()]));
        }
        // Borrar del PC: se nota, y vale tanto "otra vez" como "déjalo"
        let mut x = x;
        assert!(!x.borrado("c", &a("F.NEF")) && x.borrado("c", &a("V.MOV")));
        fs::remove_file(&f).unwrap();
        assert!(x.borrado("c", &a("F.NEF")) && !x.borrado("c", &a("no.NEF")));
        x.olvidar("c", &[a("F.NEF")]).unwrap();
        x.apuntar("c", &[(&a("V.MOV"), None)]).unwrap();
        for y in [&x, &Registro::abrir(&r).unwrap()] {
            assert_eq!(y.hoy(), (0, 1));
            assert!(!y.hecho("c", &a("F.NEF")) && y.hecho("c", &a("V.MOV")) && !y.borrado("c", &a("V.MOV")));
        }
    }

    #[test]
    fn hereda_la_identidad_de_la_prueba() {
        let d = carpeta("aj");
        fs::write(d.join("id.json"), r#"{"guid":"00112233-4455-6677-8899-aabbccddeeff"}"#).unwrap();
        let mut a = Ajustes::abrir(&d.join("a.json"), &[d.join("no"), d.join("id.json")]).unwrap();
        // Mismo orden que uuid.bytes de Python
        assert_eq!(a.guid().unwrap()[..4], [0, 0x11, 0x22, 0x33]);
        a.recordar_camara("x", "ZR").unwrap();
        let mut b = Ajustes::abrir(&d.join("a.json"), &[]).unwrap();
        assert_eq!(b.guid(), a.guid());
        assert_eq!((b.nombre_camara("x"), b.reservar_nombre("y", "ZR")), (Some("ZR".into()), "ZR 2".into()));
        assert_eq!(b.reservar_nombre("z", "ZR"), "ZR 3");
        assert_eq!(b.reservar_nombre("y", "ZR"), "ZR 2");
        fs::write(d.join("roto.json"), "{").unwrap();
        assert!(Ajustes::abrir(&d.join("roto.json"), &[]).is_err());
        // Renombrar, olvidar y opciones
        assert!(b.renombrar("x", "Cámara A") && !b.renombrar("x", "..") && b.reglas("x").copiar);
        b.recordar_camara("ZR#1", "ZR").unwrap();
        assert!(!b.renombrar("ZR#1", "cámara a"));
        b.poner_opcion("ZR#1", "raw", true);
        b.olvidar("ZR#1");
        let mut c = Ajustes::abrir(&d.join("a.json"), &[]).unwrap();
        assert!(c.olvidada("ZR#1") && !c.reglas("ZR#1").raw && c.nombre_camara("ZR#1").is_none());
        c.recuperar("ZR");
        assert!(!c.olvidada("ZR#1") && c.camaras() == [("x".into(), "Cámara A".into())]);
    }
}
