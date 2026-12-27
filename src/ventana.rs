//! La parte de Windows: icono de la bandeja, ventana del panel, letra, menú y diálogos.
//! Todo ocurre en un solo hilo; el motor solo manda un mensaje de "hay algo nuevo".

use crate::app::{carpeta_normal, App};
use crate::estado::{Aviso, Estado, Situacion};
use crate::miniaturas::{extraer, preparar, Jpeg};
use crate::motor::cerrojo;
use crate::panel::*;
use crate::pintor::{Img, Letras, Lienzo, Peso, Texto};
use crate::textos::{archivos, en_ingles, poner_idioma, tr};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::core::{GUID, PCWSTR};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*};
use windows_sys::Win32::NetworkManagement::IpHelper::*;
use windows_sys::Win32::System::Com::*;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASE: &str = "betterWTU_bandeja";
const CLASE_PANEL: &str = "betterWTU_panel";
const M_NUEVO: u32 = WM_APP + 1;
const M_ICONO: u32 = WM_APP + 2;
const M_ABRIR: u32 = WM_APP + 3;
const M_IMAGEN: u32 = WM_APP + 4;
const M_RED: u32 = WM_APP + 5;
const RELOJ: usize = 1;

/// La ventana escondida que recibe los mensajes. 0 si aún no existe.
static BANDEJA: AtomicIsize = AtomicIsize::new(0);
static AVISADA: AtomicBool = AtomicBool::new(false);

fn w(t: &str) -> Vec<u16> {
    t.encode_utf16().chain([0]).collect()
}
fn w_ruta(r: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    r.as_os_str().encode_wide().chain([0]).collect()
}
fn copiar_en<const N: usize>(d: &mut [u16; N], t: &str) {
    let v: Vec<u16> = t.encode_utf16().take(N - 1).collect();
    d[..v.len()].copy_from_slice(&v);
    d[v.len()] = 0;
}

fn mandar(m: u32, dato: isize) {
    let h = BANDEJA.load(Ordering::Acquire);
    if h != 0 {
        // Seguro: solo deja un mensaje en la cola de la ventana
        unsafe { PostMessageW(h as HWND, m, 0, dato) };
    }
}

// ---------------------------------------------------------------- letra

struct LetrasGdi {
    dc: HDC,
    cache: HashMap<(i32, Peso), (HFONT, i32)>,
    normal: Vec<u16>,
    fuerte: Vec<u16>,
}

unsafe extern "system" fn hay_letra(_: *const LOGFONTW, _: *const TEXTMETRICW, _: u32, p: LPARAM) -> i32 {
    *(p as *mut bool) = true;
    0
}

impl LetrasGdi {
    fn nueva() -> Self {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            SetBkMode(dc, TRANSPARENT as i32);
            let existe = |n: &str| {
                let mut lf: LOGFONTW = std::mem::zeroed();
                lf.lfCharSet = DEFAULT_CHARSET;
                copiar_en(&mut lf.lfFaceName, n);
                let mut si = false;
                EnumFontFamiliesExW(dc, &lf, Some(hay_letra), &mut si as *mut bool as LPARAM, 0);
                si
            };
            // La de Windows 11, la de Windows 10 y una de reserva
            let elegir = |l: &[&str]| w(l.iter().find(|n| existe(n)).unwrap_or(&"Segoe UI"));
            let normal = elegir(&["Segoe UI Variable Text", "Segoe UI", "Inter"]);
            let fuerte = elegir(&["Segoe UI Variable Text Semibold", "Segoe UI Semibold", "Inter"]);
            Self { dc, cache: HashMap::new(), normal, fuerte }
        }
    }

    fn poner(&mut self, tam: f32, p: Peso) -> i32 {
        let alto = tam.round() as i32;
        let (h, a) = *self.cache.entry((alto, p)).or_insert_with(|| unsafe {
            let (cara, peso) = if p == Peso::Normal { (&self.normal, FW_NORMAL) } else { (&self.fuerte, FW_SEMIBOLD) };
            let h = CreateFontW(-alto, 0, 0, 0, peso as i32, 0, 0, 0, DEFAULT_CHARSET as u32, OUT_TT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32, CLEARTYPE_QUALITY as u32, 0, cara.as_ptr());
            SelectObject(self.dc, h);
            let mut m: TEXTMETRICW = std::mem::zeroed();
            GetTextMetricsW(self.dc, &mut m);
            (h, m.tmHeight)
        });
        unsafe { SelectObject(self.dc, h) };
        a
    }

    fn pintar(&mut self, dc: HDC, textos: &[Texto]) {
        for t in textos {
            let alto = self.poner(t.tam, t.peso);
            let s: Vec<u16> = t.t.encode_utf16().collect();
            unsafe {
                SelectObject(dc, GetCurrentObject(self.dc, OBJ_FONT as u32));
                let c = t.color;
                SetTextColor(dc, (c >> 16 & 255) | (c & 0xFF00) | (c & 255) << 16);
                SetTextCharacterExtra(dc, t.aire.round() as i32);
                TextOutW(dc, t.x.round() as i32, (t.y - alto as f32 / 2.0).round() as i32, s.as_ptr(), s.len() as i32);
            }
        }
    }
}

impl Letras for LetrasGdi {
    fn ancho(&mut self, t: &str, tam: f32, peso: Peso) -> f32 {
        self.poner(tam, peso);
        let s: Vec<u16> = t.encode_utf16().collect();
        let mut z = SIZE { cx: 0, cy: 0 };
        unsafe { GetTextExtentPoint32W(self.dc, s.as_ptr(), s.len() as i32, &mut z) };
        z.cx as f32
    }
}

impl Drop for LetrasGdi {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            for (h, _) in self.cache.values() {
                DeleteObject(*h);
            }
        }
    }
}

/// Imagen en memoria en la que dibujamos nosotros y también Windows (el texto).
struct Superficie {
    dc: HDC,
    bmp: HBITMAP,
    antes: HGDIOBJ,
    bits: *mut u32,
    w: usize,
    h: usize,
}

impl Superficie {
    fn nueva(w: usize, h: usize) -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let mut bits: *mut c_void = null_mut();
            let bmp = CreateDIBSection(dc, &formato(w, h), DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let antes = SelectObject(dc, bmp);
            SetBkMode(dc, TRANSPARENT as i32);
            Some(Self { dc, bmp, antes, bits: bits.cast(), w, h })
        }
    }

    fn px(&mut self) -> &mut [u32] {
        // Seguro: Windows reservó w*h píxeles y GdiFlush asegura que ya no escribe en ellos
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, self.w * self.h)
        }
    }
}

impl Drop for Superficie {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.antes);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

fn formato(w: usize, h: usize) -> BITMAPINFO {
    let mut b: BITMAPINFO = unsafe { std::mem::zeroed() };
    b.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    b.bmiHeader.biWidth = w as i32;
    b.bmiHeader.biHeight = -(h as i32); // de arriba abajo
    b.bmiHeader.biPlanes = 1;
    b.bmiHeader.biBitCount = 32;
    b.bmiHeader.biCompression = BI_RGB;
    b
}

fn crear_icono(px: &[u32], lado: usize) -> HICON {
    unsafe {
        let mut bits: *mut c_void = null_mut();
        let color = CreateDIBSection(null_mut(), &formato(lado, lado), DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if color.is_null() || bits.is_null() {
            return null_mut();
        }
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits.cast(), lado * lado);
        let ceros = vec![0u8; lado.div_ceil(16) * 2 * lado];
        let mascara = CreateBitmap(lado as i32, lado as i32, 1, 1, ceros.as_ptr().cast());
        let i = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mascara, hbmColor: color };
        let h = CreateIconIndirect(&i);
        DeleteObject(color);
        DeleteObject(mascara);
        h
    }
}

// ---------------------------------------------------------------- preguntas al sistema

fn leer_registro(clave: &str, valor: &str) -> Option<Vec<u8>> {
    let (mut n, mut tipo) = (2048u32, 0);
    let mut b = vec![0u8; n as usize];
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, w(clave).as_ptr(), w(valor).as_ptr(), RRF_RT_ANY, &mut tipo, b.as_mut_ptr().cast(), &mut n)
    };
    b.truncate(n as usize);
    (r == 0).then_some(b)
}

fn tema_claro(valor: &str) -> bool {
    let b = leer_registro(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", valor);
    b.is_none_or(|b| b.first() != Some(&0))
}

const ARRANQUE: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn orden_de_arranque() -> Vec<u16> {
    let exe = std::env::current_exe().unwrap_or_default();
    let mut v = vec![b'"' as u16];
    v.extend(w_ruta(&exe));
    v.pop();
    v.extend([b'"' as u16, 0]);
    v
}

fn abre_con_windows() -> bool {
    let quiero: Vec<u8> = orden_de_arranque().iter().flat_map(|c| c.to_le_bytes()).collect();
    leer_registro(ARRANQUE, "betterWTU").is_some_and(|b| b == quiero)
}

fn poner_arranque(si: bool) {
    let v = orden_de_arranque();
    unsafe {
        if si {
            RegSetKeyValueW(HKEY_CURRENT_USER, w(ARRANQUE).as_ptr(), w("betterWTU").as_ptr(), REG_SZ, v.as_ptr().cast(), v.len() as u32 * 2);
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, w(ARRANQUE).as_ptr(), w("betterWTU").as_ptr());
        }
    }
}

/// Función número `i` de un objeto COM. Los números salen de las cabeceras de Windows.
unsafe fn metodo<T: Copy>(o: *mut c_void, i: usize) -> T {
    std::mem::transmute_copy(&*(*(o as *mut *mut *mut c_void)).add(i))
}
unsafe fn soltar(o: *mut c_void) {
    if !o.is_null() {
        metodo::<unsafe extern "system" fn(*mut c_void) -> u32>(o, 2)(o);
    }
}

/// Lo que sabe de la red: si hay, y el nombre del Wi-Fi si no hay duda de cuál es.
#[derive(Clone, Default)]
struct Red {
    hay: bool,
    nombre: Option<String>,
}

fn mirar_red() -> Red {
    let hay = if_addrs::get_if_addrs().unwrap_or_default().iter()
        .any(|i| matches!(i.ip(), IpAddr::V4(v) if !v.is_loopback() && !v.is_link_local()));
    let mut wifi = false;
    unsafe {
        let mut n = 32 * 1024u32;
        // En trozos de 8 bytes para que la memoria quede bien alineada
        let mut b = vec![0u64; n as usize / 8];
        if GetAdaptersAddresses(2, GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER, null(), b.as_mut_ptr().cast(), &mut n) == 0 {
            let mut a: *const IP_ADAPTER_ADDRESSES_LH = b.as_ptr().cast();
            while !a.is_null() {
                wifi |= (*a).IfType == 71 && (*a).OperStatus == 1;
                a = (*a).Next;
            }
        }
    }
    if !hay || !wifi {
        return Red { hay, nombre: None };
    }
    let mut nombres = redes_conectadas();
    // Con cable y Wi-Fi a la vez no se sabe cuál es cuál
    let nombre = (nombres.len() == 1).then(|| nombres.remove(0)).filter(|n| !n.trim().is_empty());
    Red { hay, nombre }
}

/// Nombres de las redes a las que está conectado el PC, tal como los enseña Windows.
fn redes_conectadas() -> Vec<String> {
    let mut nombres = Vec::new();
    unsafe {
        const LISTA: GUID = GUID::from_u128(0xdcb00c01_570f_4a9b_8d69_199fdba5723b);
        const I_LISTA: GUID = GUID::from_u128(0xdcb00000_570f_4a9b_8d69_199fdba5723b);
        CoInitializeEx(null(), COINIT_MULTITHREADED as u32);
        let mut l: *mut c_void = null_mut();
        if CoCreateInstance(&LISTA, null_mut(), CLSCTX_ALL, &I_LISTA, &mut l) >= 0 && !l.is_null() {
            let mut e: *mut c_void = null_mut();
            // GetNetworks(solo las conectadas)
            let r = metodo::<unsafe extern "system" fn(*mut c_void, i32, *mut *mut c_void) -> i32>(l, 7)(l, 1, &mut e);
            if r >= 0 && !e.is_null() {
                for _ in 0..8 {
                    let (mut red, mut n): (*mut c_void, u32) = (null_mut(), 0);
                    let r = metodo::<unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void, *mut u32) -> i32>(e, 8)(e, 1, &mut red, &mut n);
                    if r != 0 || red.is_null() {
                        break;
                    }
                    let mut t: *mut u16 = null_mut();
                    if metodo::<unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> i32>(red, 7)(red, &mut t) >= 0 && !t.is_null() {
                        nombres.push(de_puntero(t));
                        SysFreeString(t);
                    }
                    soltar(red);
                }
                soltar(e);
            }
            soltar(l);
        }
        CoUninitialize();
    }
    nombres
}

#[link(name = "oleaut32")]
extern "system" {
    fn SysFreeString(t: *mut u16);
}

unsafe fn de_puntero(t: *const u16) -> String {
    let mut n = 0;
    while *t.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(t, n))
}

/// Programas que ocupan la cámara.
fn otro_programa() -> Option<String> {
    unsafe {
        let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if s == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut p: PROCESSENTRY32W = std::mem::zeroed();
        p.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let (mut sale, mut hay) = (None, Process32FirstW(s, &mut p));
        while hay != 0 && sale.is_none() {
            let n = de_puntero(p.szExeFile.as_ptr()).to_lowercase().replace([' ', '_', '-'], "");
            sale = [("wirelesstransmitter", "Wireless Transmitter Utility"), ("wtu.exe", "Wireless Transmitter Utility"),
                ("nxtether", "NX Tether"), ("openzcine", "OpenZCine"), ("motor.exe", "motor.exe")]
                .into_iter()
                .find(|(q, _)| if q.ends_with(".exe") { n == *q } else { n.starts_with(q) })
                .map(|(_, n)| n.to_string());
            hay = Process32NextW(s, &mut p);
        }
        CloseHandle(s);
        sale
    }
}

fn elegir_carpeta(dueno: HWND, actual: &Path) -> Option<PathBuf> {
    const DIALOGO: GUID = GUID::from_u128(0xdc1c5a9c_e88a_4dde_a5a1_60f82a20aef7);
    const I_DIALOGO: GUID = GUID::from_u128(0xd57c7288_d4ad_4768_be02_9d969532d960);
    const I_COSA: GUID = GUID::from_u128(0x43826d1e_e718_42ee_bc55_a1e261c37bfe);
    unsafe {
        let mut d: *mut c_void = null_mut();
        if CoCreateInstance(&DIALOGO, null_mut(), CLSCTX_INPROC_SERVER, &I_DIALOGO, &mut d) < 0 || d.is_null() {
            return None;
        }
        type Num = unsafe extern "system" fn(*mut c_void, u32) -> i32;
        type Sale = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
        type Pone = unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32;
        const CARPETAS_DEL_DISCO: u32 = 0x20 | 0x40;
        metodo::<Num>(d, 9)(d, CARPETAS_DEL_DISCO);
        let mut c: *mut c_void = null_mut();
        if SHCreateItemFromParsingName(w_ruta(actual).as_ptr(), null_mut(), &I_COSA, &mut c) >= 0 && !c.is_null() {
            metodo::<Pone>(d, 12)(d, c);
            soltar(c);
        }
        let mut sale = None;
        if metodo::<unsafe extern "system" fn(*mut c_void, HWND) -> i32>(d, 3)(d, dueno) >= 0 {
            let mut r: *mut c_void = null_mut();
            if metodo::<Sale>(d, 20)(d, &mut r) >= 0 && !r.is_null() {
                let mut t: *mut u16 = null_mut();
                const RUTA: u32 = 0x8005_8000;
                if metodo::<unsafe extern "system" fn(*mut c_void, u32, *mut *mut u16) -> i32>(r, 5)(r, RUTA, &mut t) >= 0 && !t.is_null() {
                    use std::os::windows::ffi::OsStringExt;
                    let mut n = 0;
                    while *t.add(n) != 0 {
                        n += 1;
                    }
                    sale = Some(PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(t, n))));
                    CoTaskMemFree(t.cast());
                }
                soltar(r);
            }
        }
        soltar(d);
        sale
    }
}

fn abrir(r: &Path) {
    unsafe { ShellExecuteW(null_mut(), w("open").as_ptr(), w_ruta(r).as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

fn pegar() -> String {
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return String::new();
        }
        let mut t = String::new();
        let h = GetClipboardData(13); // texto Unicode
        if !h.is_null() {
            let p = GlobalLock(h) as *const u16;
            if !p.is_null() {
                let s = std::slice::from_raw_parts(p, GlobalSize(h) / 2);
                t = String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())]);
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        t
    }
}

// ---------------------------------------------------------------- la app

/// Imágenes ya reducidas que llegan de un hilo aparte.
struct Imagenes {
    /// Número de la imagen en curso, si es de una copia en marcha
    mini: Option<(u32, Option<Img>)>,
    /// Si no: la foto grande y las últimas
    ultimas: Option<(Option<Img>, Vec<(PathBuf, Option<Img>)>)>,
}

struct Ui {
    app: Arc<App>,
    ventana: Cell<HWND>,
    panel: RefCell<Panel>,
    sup: RefCell<Option<Superficie>>,
    letras: RefCell<Option<LetrasGdi>>,
    escala: Cell<f32>,
    icono: Cell<(HICON, u32)>,
    puesto: Cell<bool>,
    m_barra: u32,
    /// Cuándo se cerró el panel, para que el mismo clic no lo vuelva a abrir
    cerrado: Cell<Instant>,
    dialogo: Cell<bool>,
    abajo: Cell<Option<usize>>,
    fuera: Cell<bool>,
    hubo_pregunta: Cell<bool>,
    conexiones: Cell<u32>,
    // Imágenes
    mini: RefCell<Option<Img>>,
    mini_num: Cell<u32>,
    grande: RefCell<Option<Img>>,
    ultimas: RefCell<Vec<(PathBuf, Option<Img>)>>,
    copias: Cell<u32>,
    cargando: Cell<bool>,
    red: RefCell<Red>,
    otro: RefCell<Option<String>>,
}

thread_local!(static UI: Cell<*const Ui> = const { Cell::new(null()) });

fn ui() -> Option<&'static Ui> {
    // Seguro: se crea una vez, no se libera nunca y solo se usa en este hilo
    UI.with(|u| unsafe { u.get().as_ref() })
}

impl Ui {
    fn bandeja(&self) -> HWND {
        BANDEJA.load(Ordering::Acquire) as HWND
    }

    fn datos_icono(&self) -> NOTIFYICONDATAW {
        let mut n: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        n.hWnd = self.bandeja();
        n.uID = 1;
        n
    }

    fn actualizar_icono(&self, forzar: bool) {
        let (s, pregunta, texto) = {
            let e = cerrojo(&self.app.central.estado);
            (e.situacion(), !e.preguntas.is_empty(), resumen(&e))
        };
        let claro = tema_claro("SystemUsesLightTheme");
        // Solo se vuelve a dibujar si se notaría: el aro avanza en 24 pasos
        let mut clave = match &s {
            Situacion::Esperando => 1,
            Situacion::AlDia | Situacion::Preparando(_) | Situacion::Emparejando(_) => 2,
            Situacion::Grabando(_) | Situacion::Ocupada(_) => 3,
            Situacion::SinSitio { .. } | Situacion::NoAcepta(_) | Situacion::SinCarpeta(_) | Situacion::Incompatible(_) => 4,
            Situacion::Copiando { cual, total, hecho, .. } => {
                100 + (crate::panel::avance(*cual, *total, *hecho) * 24.0) as u32
            }
            Situacion::Comprobando { hecho, .. } => 200 + (hecho * 24.0) as u32,
        };
        if pregunta {
            clave = 4;
        }
        let mut suma = clave * 2 + claro as u32 + 1000 * en_ingles() as u32;
        for b in texto.bytes() {
            suma = suma.wrapping_mul(31).wrapping_add(b as u32);
        }
        if !forzar && self.icono.get().1 == suma && self.puesto.get() {
            return;
        }
        unsafe {
            let lado = GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()).max(16) as usize;
            let mut px = vec![0u32; lado * lado];
            icono(&s, pregunta, claro, &mut px, lado);
            let nuevo = crear_icono(&px, lado);
            let mut n = self.datos_icono();
            n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
            n.uCallbackMessage = M_ICONO;
            n.hIcon = nuevo;
            copiar_en(&mut n.szTip, &texto);
            if !self.puesto.get() || Shell_NotifyIconW(NIM_MODIFY, &n) == 0 {
                let bien = Shell_NotifyIconW(NIM_ADD, &n) != 0;
                self.puesto.set(bien);
                n.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                Shell_NotifyIconW(NIM_SETVERSION, &n);
            }
            let (viejo, _) = self.icono.replace((nuevo, suma));
            if !viejo.is_null() {
                DestroyIcon(viejo);
            }
        }
    }

    fn globo(&self, titulo: &str, texto: &str) {
        let mut n = self.datos_icono();
        n.uFlags = NIF_INFO;
        n.dwInfoFlags = NIIF_RESPECT_QUIET_TIME;
        copiar_en(&mut n.szInfoTitle, titulo);
        copiar_en(&mut n.szInfo, texto);
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &n) };
    }

    /// El motor ha contado algo.
    fn novedades(&self) {
        self.actualizar_icono(false);
        let (avisos, pregunta, conexiones) = {
            let mut e = cerrojo(&self.app.central.estado);
            (std::mem::take(&mut e.avisos), e.urge(), e.conexiones)
        };
        for a in avisos {
            match a {
                Aviso::Terminado { camara, n } => {
                    if self.ventana.get().is_null() && cerrojo(&self.app.ajustes).si("avisar", false) {
                        let t = match (en_ingles(), n) {
                            (false, 1) => "1 archivo copiado".into(),
                            (false, _) => format!("{} copiados", archivos(n)),
                            (true, _) => format!("{} copied", archivos(n)),
                        };
                        self.globo(&t, &format!("{} {camara}", tr("De la", "From")));
                    }
                }
                Aviso::SinSitio => self.globo(tr("No queda sitio en el disco", "The disk is full"),
                    tr("Los archivos siguen en la cámara.", "Your files are still on the camera.")),
                Aviso::Comprobada { camara, bien } if self.ventana.get().is_null() => {
                    let t = format!("{camara}: {}", tr("tarjeta comprobada", "card checked"));
                    self.globo(&t, if bien { tr("Todo está en el PC y es igual.", "Everything is on this PC and matches.") } else { tr("Ábreme para ver el resultado.", "Open me to see the result.") });
                }
                Aviso::Pregunta | Aviso::Comprobada { .. } => {}
                Aviso::Borrados(n) if self.ventana.get().is_null() => {
                    let t = match (en_ingles(), n) {
                        (false, 1) => "Falta en el PC 1 archivo que ya copié".into(),
                        (false, _) => format!("Faltan en el PC {n} archivos que ya copié"),
                        (true, 1) => "1 copied file is gone from this PC".into(),
                        (true, _) => format!("{n} copied files are gone from this PC"),
                    };
                    self.globo(&t, tr("Ábreme para decidir si los copio otra vez.", "Open me to choose whether to copy them again."));
                }
                Aviso::Incompatible(m) if self.ventana.get().is_null() => {
                    self.globo(&format!("{m}: {}", tr("no me deja leer la tarjeta", "won't let me read its card")),
                        tr("Por Wi-Fi no lo he conseguido. Prueba con el cable USB.", "I couldn't do it over Wi-Fi. Try the USB cable."));
                }
                Aviso::Borrados(_) | Aviso::Incompatible(_) => {}
            }
        }
        if pregunta && self.ventana.get().is_null() {
            self.abrir_panel(false);
        }
        let hubo = self.hubo_pregunta.replace(pregunta);
        if self.ventana.get().is_null() {
            return;
        }
        if hubo && !pregunta {
            let h = self.ventana.get();
            // Se abrió solo y nadie lo ha tocado: se cierra solo
            if unsafe { GetForegroundWindow() } != h {
                self.cerrar_panel();
                return;
            }
        }
        if self.conexiones.replace(conexiones) != conexiones {
            // Ya está: volver de las pantallas de conectar
            let mut p = self.panel.borrow_mut();
            if matches!(p.pantalla, Pantalla::Anadir | Pantalla::NoAparece) {
                p.ir(Pantalla::Principal);
            }
        }
        self.pedir_imagenes();
        self.pintar();
    }

    // ------------------------------------------------------------ panel

    fn abrir_panel(&self, con_foco: bool) {
        if !self.ventana.get().is_null() {
            unsafe { SetForegroundWindow(self.ventana.get()) };
            return;
        }
        self.panel.borrow_mut().ir(Pantalla::Principal);
        *self.letras.borrow_mut() = Some(LetrasGdi::nueva());
        self.copias.set(u32::MAX);
        self.mini_num.set(u32::MAX);
        self.conexiones.set(cerrojo(&self.app.central.estado).conexiones);
        self.app.central.mirando.store(true, Ordering::Relaxed);
        self.mirar_la_red();
        unsafe {
            // Primero en el monitor del icono, para saber su escala
            let m = self.monitor();
            let h = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w(CLASE_PANEL).as_ptr(), w("betterWTU").as_ptr(), WS_POPUP,
                m.rcWork.right - 20, m.rcWork.bottom - 20, 8, 8, self.bandeja(), null_mut(), GetModuleHandleW(null()), null());
            if h.is_null() {
                self.app.central.apuntar("No se pudo abrir el panel.");
                return;
            }
            self.ventana.set(h);
            self.escala.set(GetDpiForWindow(h).max(96) as f32 / 96.0);
            // Esquinas redondas de Windows 11; en Windows 10 no hace nada
            let redondas = 2u32;
            DwmSetWindowAttribute(h, 33, (&redondas as *const u32).cast(), 4);
            self.pedir_imagenes();
            self.pintar();
            ShowWindow(h, if con_foco { SW_SHOW } else { SW_SHOWNOACTIVATE });
            if con_foco {
                SetForegroundWindow(h);
            }
            SetTimer(h, RELOJ, 1000, None);
        }
    }

    fn cerrar_panel(&self) {
        let h = self.ventana.replace(null_mut());
        if h.is_null() {
            return;
        }
        self.app.central.mirando.store(false, Ordering::Relaxed);
        self.cerrado.set(Instant::now());
        self.abajo.set(None);
        self.fuera.set(true);
        unsafe { DestroyWindow(h) };
        // Con el panel cerrado no se guarda nada de lo que hacía falta para dibujarlo
        *self.sup.borrow_mut() = None;
        *self.letras.borrow_mut() = None;
        *self.mini.borrow_mut() = None;
        *self.grande.borrow_mut() = None;
        *self.ultimas.borrow_mut() = Vec::new();
        self.panel.borrow_mut().ir(Pantalla::Principal);
    }

    /// Monitor donde está el icono de la bandeja.
    fn monitor(&self) -> MONITORINFO {
        unsafe {
            let id = NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: self.bandeja(), uID: 1, guidItem: GUID::from_u128(0) };
            let mut r: RECT = std::mem::zeroed();
            let mut p = POINT { x: 0, y: 0 };
            if Shell_NotifyIconGetRect(&id, &mut r) == 0 {
                p = POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 };
            }
            let mut m: MONITORINFO = std::mem::zeroed();
            m.cbSize = size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY), &mut m);
            m
        }
    }

    /// Junto a la barra de tareas, esté abajo, arriba o a un lado.
    fn sitio(&self, ancho: i32, alto: i32) -> (i32, i32) {
        let m = self.monitor();
        let (t, z) = (m.rcWork, m.rcMonitor);
        let hueco = (12.0 * self.escala.get()) as i32;
        let x = if t.left > z.left { t.left + hueco } else { t.right - ancho - hueco };
        let y = if t.top > z.top { t.top + hueco } else { t.bottom - alto - hueco };
        (x.max(t.left), y.max(t.top))
    }

    fn pintar(&self) {
        let h = self.ventana.get();
        if h.is_null() {
            return;
        }
        let e = self.escala.get();
        let nuevo = {
            let estado = cerrojo(&self.app.central.estado);
            let copiando = en_marcha(&estado);
            let aj = cerrojo(&self.app.ajustes);
            let (mini, grande, ultimas) = (self.mini.borrow(), self.grande.borrow(), self.ultimas.borrow());
            let red = self.red.borrow().clone();
            let v = Vista {
                e: &estado,
                aj: &aj,
                carpeta: corta(&aj.texto("carpeta").map_or_else(carpeta_normal, PathBuf::from)),
                hoy: cerrojo(&self.app.registro).hoy(),
                foto: if copiando { mini.as_ref() } else { grande.as_ref() },
                ultimas: &ultimas,
                red: red.nombre,
                hay_red: red.hay,
                otro_programa: self.otro.borrow().clone(),
                inicio: abre_con_windows(),
            };
            let mut letras = self.letras.borrow_mut();
            let Some(le) = letras.as_mut() else { return };
            let mut p = self.panel.borrow_mut();
            let ancho = (ANCHO * e).round() as usize;
            let alto = (p.alto(e, le, &v) * e).round().max(1.0) as usize;
            let mut sup = self.sup.borrow_mut();
            let nuevo = sup.as_ref().is_none_or(|s| (s.w, s.h) != (ancho, alto));
            if nuevo {
                *sup = None; // soltar la vieja antes de pedir la nueva
                *sup = Superficie::nueva(ancho, alto);
            }
            let Some(s) = sup.as_mut() else { return };
            let c = if tema_claro("AppsUseLightTheme") { &CLARO } else { &OSCURO };
            let (textos, _) = p.dibujar(Lienzo::nuevo(s.px(), ancho, alto, e), le, c, &v);
            le.pintar(s.dc, &textos);
            nuevo.then_some((ancho as i32, alto as i32))
        };
        // Fuera del bloque: Windows puede llamarnos otra vez mientras mueve la ventana
        unsafe {
            if let Some((an, al)) = nuevo {
                let (x, y) = self.sitio(an, al);
                SetWindowPos(h, HWND_TOPMOST, x, y, an, al, SWP_NOACTIVATE);
            }
            InvalidateRect(h, null(), 0);
        }
    }

    /// Prepara en otro hilo las imágenes que falten.
    fn pedir_imagenes(&self) {
        if self.ventana.get().is_null() || self.cargando.get() {
            return;
        }
        let e = self.escala.get();
        let medida = move |(w, h): (f32, f32)| ((w * e).round() as usize, (h * e).round() as usize);
        let estado = cerrojo(&self.app.central.estado);
        if en_marcha(&estado) {
            if self.mini_num.get() == estado.mini_num {
                return;
            }
            let (num, j) = (estado.mini_num, estado.mini.clone());
            drop(estado);
            self.cargando.set(true);
            std::thread::spawn(move || {
                let (w, h) = medida(FOTO);
                let i = Imagenes { mini: Some((num, j.and_then(|j: Jpeg| preparar(&j, w, h)))), ultimas: None };
                mandar(M_IMAGEN, Box::into_raw(Box::new(i)) as isize);
            });
        } else if self.copias.get() != estado.copias {
            self.copias.set(estado.copias);
            drop(estado);
            self.cargando.set(true);
            let app = self.app.clone();
            std::thread::spawn(move || {
                let rutas = cerrojo(&app.registro).ultimas(EN_TIRA + 1);
                let sacar = |r: &PathBuf, m: (f32, f32)| {
                    let (w, h) = medida(m);
                    let ext = r.extension()?.to_string_lossy().to_ascii_uppercase();
                    preparar(&extraer(r, &ext, w)?, w, h)
                };
                // La grande es lo último que se pueda ver: algunos vídeos no traen imagen
                let mut rutas = rutas;
                let grande = (0..rutas.len()).find_map(|i| Some((i, sacar(&rutas[i], FOTO)?)));
                let grande = grande.map(|(i, img)| {
                    let r = rutas.remove(i);
                    rutas.insert(0, r);
                    img
                });
                let l = rutas.into_iter().map(|r| { let i = sacar(&r, TIRA); (r, i) }).collect();
                let i = Imagenes { mini: None, ultimas: Some((grande, l)) };
                mandar(M_IMAGEN, Box::into_raw(Box::new(i)) as isize);
            });
        }
    }

    fn imagenes(&self, i: Imagenes) {
        self.cargando.set(false);
        if self.ventana.get().is_null() {
            return;
        }
        if let Some((n, img)) = i.mini {
            self.mini_num.set(n);
            *self.mini.borrow_mut() = img;
        }
        if let Some((g, l)) = i.ultimas {
            *self.grande.borrow_mut() = g;
            *self.ultimas.borrow_mut() = l;
        }
        self.pedir_imagenes();
        self.pintar();
    }

    fn mirar_la_red(&self) {
        std::thread::spawn(|| mandar(M_RED, Box::into_raw(Box::new(mirar_red())) as isize));
    }

    fn reloj(&self) {
        let p = self.panel.borrow().pantalla.clone();
        let emparejando = cerrojo(&self.app.central.estado).emparejando.is_some();
        if matches!(p, Pantalla::Anadir | Pantalla::NoAparece) || emparejando {
            if p == Pantalla::NoAparece {
                *self.otro.borrow_mut() = otro_programa();
            }
            self.pintar();
        }
    }

    fn hacer(&self, a: Accion) {
        let r = self.panel.borrow_mut().pulsar(a);
        if let Some(a) = r {
            if self.app.hacer(&a) {
                match a {
                    Accion::Contestar(..) | Accion::OtraVez(..) => self.panel.borrow_mut().ir(Pantalla::Principal),
                    Accion::Olvidar(_) => self.panel.borrow_mut().ir(Pantalla::Camaras),
                    Accion::Buscar => self.mirar_la_red(),
                    _ => {}
                }
            } else {
                match a {
                    Accion::AbrirCarpeta => abrir(&self.app.carpeta()),
                    Accion::Abrir(r) => abrir(&r),
                    Accion::Inicio(si) => poner_arranque(si),
                    Accion::BuscarVersion => self.app.buscar_version(),
                    Accion::Actualizar => {
                        // Suelta no se cambia sola: puede estar en cualquier sitio
                        let instalada = std::env::current_exe().is_ok_and(|r| r.with_file_name("desinstalar.exe").exists());
                        if instalada {
                            self.app.actualizar();
                        } else {
                            abrir(Path::new(crate::actualizar::PAGINA));
                        }
                    }
                    Accion::Renombrar(id, n) => {
                        let bien = self.app.renombrar(&id, &n);
                        let mut p = self.panel.borrow_mut();
                        if bien {
                            p.ir(Pantalla::Camara(id));
                        } else {
                            p.error = Some(tr("Ese nombre no vale o ya lo usa otra cámara", "That name is not valid or is already taken"));
                        }
                    }
                    Accion::ElegirCarpeta => {
                        self.dialogo.set(true);
                        let r = elegir_carpeta(self.ventana.get(), &self.app.carpeta());
                        self.dialogo.set(false);
                        if let Some(r) = r {
                            if let Err(e) = self.app.cambiar_carpeta(&r) {
                                self.app.central.apuntar(&format!("No se puede usar {}: {e}", r.display()));
                                self.globo(tr("No puedo guardar ahí", "I can't save there"), &r.display().to_string());
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        // Al cambiar el nombre, empezar con el que tiene
        if let Some((Campo::Nombre(id), t)) = &mut self.panel.borrow_mut().editando {
            if t.is_empty() {
                *t = cerrojo(&self.app.ajustes).nombre_camara(id).unwrap_or_default();
            }
        }
        if self.panel.borrow().pantalla == Pantalla::NoAparece {
            *self.otro.borrow_mut() = otro_programa();
        }
        self.pintar();
    }

    fn tecla(&self, k: u16) {
        let mayus = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
        let editando = self.panel.borrow().editando.is_some();
        match k {
            VK_ESCAPE if editando => {
                let mut p = self.panel.borrow_mut();
                p.editando = None;
                p.error = None;
            }
            VK_ESCAPE => {
                self.cerrar_panel();
                return;
            }
            VK_TAB => self.panel.borrow_mut().siguiente(mayus),
            VK_RETURN | VK_SPACE => {
                let foco = {
                    let p = self.panel.borrow();
                    p.foco.and_then(|i| p.zonas.get(i)).map(|z| z.accion.clone())
                };
                let a = foco.or((editando && k == VK_RETURN).then_some(Accion::Aceptar));
                if let Some(a) = a {
                    self.hacer(a);
                }
                return;
            }
            _ => return,
        }
        self.pintar();
    }

    fn letra(&self, c: u32) {
        let mut cambia = false;
        {
            let mut p = self.panel.borrow_mut();
            if p.editando.is_none() || p.foco.is_some() {
                return;
            }
            if c == 0x16 {
                for c in pegar().chars() {
                    cambia |= p.letra(c);
                }
            } else if let Some(c) = char::from_u32(c) {
                cambia = p.letra(c);
            }
        }
        if cambia {
            self.pintar();
        }
    }

    fn raton(&self, x: i32, y: i32) -> Option<usize> {
        let e = self.escala.get();
        self.panel.borrow().en(x as f32 / e, y as f32 / e)
    }

    fn menu(&self) {
        unsafe {
            let m = CreatePopupMenu();
            let pon = |n: usize, t: &str| AppendMenuW(m, MF_STRING, n, w(t).as_ptr());
            pon(1, tr("Abrir", "Open"));
            pon(2, tr("Ver la carpeta", "Show the folder"));
            pon(3, tr("Ver el informe", "Show the log"));
            AppendMenuW(m, MF_SEPARATOR, 0, null());
            pon(4, tr("Salir", "Quit"));
            SetMenuDefaultItem(m, 1, 0);
            let mut p = POINT { x: 0, y: 0 };
            GetCursorPos(&mut p);
            // Sin esto, el menú no se cierra al hacer clic fuera
            SetForegroundWindow(self.bandeja());
            let n = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, 0, self.bandeja(), null());
            DestroyMenu(m);
            match n {
                1 => self.abrir_panel(true),
                2 => abrir(&self.app.carpeta()),
                3 => abrir(&self.app.central.ruta_informe()),
                4 => {
                    DestroyWindow(self.bandeja());
                }
                _ => {}
            }
        }
    }
}

fn en_marcha(e: &Estado) -> bool {
    matches!(e.situacion(), Situacion::Copiando { .. } | Situacion::Grabando(_) | Situacion::SinSitio { .. })
}

/// Los dos últimos trozos de la ruta, que son los que dicen algo.
fn corta(r: &Path) -> String {
    let v: Vec<_> = r.components().collect();
    let n = v.len().saturating_sub(2);
    if n <= 1 { r.display().to_string() } else { v[n..].iter().collect::<PathBuf>().display().to_string() }
}

unsafe extern "system" fn al_panel(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(u) = ui() else { return DefWindowProcW(h, m, wp, lp) };
    if u.ventana.get() != h && m != WM_NCCREATE {
        return DefWindowProcW(h, m, wp, lp);
    }
    let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16 & 0xFFFF) as i16 as i32);
    match m {
        WM_PAINT => {
            let mut p: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut p);
            if let Some(s) = &*u.sup.borrow() {
                BitBlt(dc, 0, 0, s.w as i32, s.h as i32, s.dc, 0, 0, SRCCOPY);
            }
            EndPaint(h, &p);
            0
        }
        WM_ERASEBKGND => 1,
        WM_ACTIVATE => {
            if wp & 0xFFFF == WA_INACTIVE as usize && !u.dialogo.get() {
                u.cerrar_panel();
            }
            0
        }
        WM_MOUSEMOVE => {
            if u.fuera.replace(false) {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                TrackMouseEvent(&mut t);
            }
            let z = u.raton(x, y);
            let mut p = u.panel.borrow_mut();
            if p.encima != z || (p.foco.is_some() && z.is_some()) {
                p.encima = z;
                p.foco = None;
                drop(p);
                u.pintar();
            }
            0
        }
        WM_MOUSELEAVE_ => {
            u.fuera.set(true);
            u.panel.borrow_mut().encima = None;
            u.pintar();
            0
        }
        WM_SETCURSOR if lp & 0xFFFF == HTCLIENT as isize => {
            let mano = u.panel.borrow().encima.is_some();
            SetCursor(LoadCursorW(null_mut(), if mano { IDC_HAND } else { IDC_ARROW }));
            1
        }
        WM_LBUTTONDOWN => {
            u.abajo.set(u.raton(x, y));
            0
        }
        WM_LBUTTONUP => {
            let z = u.raton(x, y);
            if u.abajo.replace(None) == z {
                let a = z.and_then(|z| u.panel.borrow().zonas.get(z).map(|z| z.accion.clone()));
                if let Some(a) = a {
                    u.hacer(a);
                }
            }
            0
        }
        WM_KEYDOWN => {
            u.tecla(wp as u16);
            0
        }
        WM_CHAR => {
            u.letra(wp as u32);
            0
        }
        WM_TIMER => {
            u.reloj();
            0
        }
        WM_DPICHANGED => {
            u.escala.set((wp & 0xFFFF) as f32 / 96.0);
            u.copias.set(u32::MAX);
            u.mini_num.set(u32::MAX);
            u.pedir_imagenes();
            u.pintar();
            0
        }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}
const WM_MOUSELEAVE_: u32 = 0x02A3;

unsafe extern "system" fn a_la_bandeja(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(u) = ui() else { return DefWindowProcW(h, m, wp, lp) };
    match m {
        M_NUEVO => {
            AVISADA.store(false, Ordering::Release);
            u.novedades();
        }
        M_ABRIR => u.abrir_panel(true),
        M_IMAGEN if lp != 0 => u.imagenes(*Box::from_raw(lp as *mut Imagenes)),
        M_RED if lp != 0 => {
            *u.red.borrow_mut() = *Box::from_raw(lp as *mut Red);
            u.pintar();
        }
        M_ICONO => match (lp & 0xFFFF) as u32 {
            NIN_SELECT | NIN_KEYSELECT_ => {
                if !u.ventana.get().is_null() {
                    u.cerrar_panel();
                } else if u.cerrado.get().elapsed() > Duration::from_millis(300) {
                    u.abrir_panel(true);
                }
            }
            WM_CONTEXTMENU => u.menu(),
            _ => {}
        },
        // Han cambiado el tema o la letra
        WM_SETTINGCHANGE | WM_DPICHANGED => {
            u.actualizar_icono(true);
            u.pintar();
        }
        // Han enchufado o quitado algo
        0x0219 => {
            u.app.mirar_cables();
            return 1;
        }
        WM_QUERYENDSESSION => return 1,
        WM_ENDSESSION => {
            if wp != 0 {
                u.app.cerrar(Duration::from_secs(4));
            }
        }
        WM_DESTROY => {
            u.cerrar_panel();
            Shell_NotifyIconW(NIM_DELETE, &u.datos_icono());
            PostQuitMessage(0);
        }
        _ if m == u.m_barra => {
            // El explorador se ha reiniciado: hay que volver a poner el icono
            u.puesto.set(false);
            u.actualizar_icono(true);
        }
        _ => return DefWindowProcW(h, m, wp, lp),
    }
    0
}
const NIN_KEYSELECT_: u32 = NIN_SELECT | 1;

fn mensaje(t: &str) {
    unsafe { MessageBoxW(null_mut(), w(t).as_ptr(), w("betterWTU").as_ptr(), MB_OK | MB_ICONWARNING) };
}

pub fn correr() -> i32 {
    // Opciones solo para pruebas
    let (mut datos, mut fijas, mut carpeta, mut novedades, mut args) = (None, Vec::new(), None, None, std::env::args().skip(1));
    while let Some(a) = args.next() {
        match (&*a, args.next()) {
            ("--datos", Some(v)) => datos = Some(PathBuf::from(v)),
            ("--carpeta", Some(v)) => carpeta = Some(PathBuf::from(v)),
            ("--novedades", Some(v)) => novedades = v.parse::<u16>().ok(),
            ("--ip", Some(v)) => fijas.extend(v.parse::<IpAddr>()),
            _ => {}
        }
    }
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Si ya está abierta, que enseñe su panel
        let otra = FindWindowW(w(CLASE).as_ptr(), null());
        if !otra.is_null() {
            AllowSetForegroundWindow(ASFW_ANY);
            PostMessageW(otra, M_ABRIR, 0, 0);
            return 0;
        }
    }
    let junto = std::env::current_exe().ok().and_then(|r| r.parent().map(PathBuf::from)).unwrap_or_default();
    let datos = datos.unwrap_or_else(|| dirs::data_local_dir().unwrap_or_else(|| junto.clone()).join("betterWTU"));
    let despertar = || {
        // Un solo aviso en la cola, por muchas novedades que haya
        if BANDEJA.load(Ordering::Acquire) != 0 && !AVISADA.swap(true, Ordering::AcqRel) {
            mandar(M_NUEVO, 0);
        }
    };
    let app = match App::abrir(&datos, &junto, fijas, Box::new(despertar)) {
        Ok(a) => a,
        Err(e) => {
            mensaje(&format!("No puedo empezar / I can't start:\n{e}\n\n{}", datos.display()));
            return 2;
        }
    };
    if let Some(p) = novedades {
        *cerrojo(&app.origen) = crate::actualizar::Origen::local(p);
    }
    {
        let mut aj = cerrojo(&app.ajustes);
        if let Some(c) = carpeta {
            aj.poner("carpeta", serde_json::json!(c.to_string_lossy()));
        }
        let espanol = unsafe { GetUserDefaultUILanguage() } & 0x3FF == 0x0A;
        let ingles = aj.texto("idioma").map_or(!espanol, |i| i == "en");
        if aj.texto("idioma").is_none() {
            aj.poner("idioma", serde_json::json!(if ingles { "en" } else { "es" }));
        }
        poner_idioma(ingles);
    }
    let central = app.central.clone();
    std::panic::set_hook(Box::new(move |i| central.apuntar(&format!("FALLO INTERNO: {i}"))));
    unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let inst = GetModuleHandleW(null());
        for (nombre, f, sombra) in [(CLASE, a_la_bandeja as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT, 0), (CLASE_PANEL, al_panel, CS_DROPSHADOW)] {
            let n = w(nombre);
            let c = WNDCLASSW {
                style: sombra, lpfnWndProc: Some(f), cbClsExtra: 0, cbWndExtra: 0, hInstance: inst,
                hIcon: LoadIconW(inst, 1 as PCWSTR), hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: null_mut(), lpszMenuName: null(), lpszClassName: n.as_ptr(),
            };
            RegisterClassW(&c);
        }
        let primera = cerrojo(&app.ajustes).camaras().is_empty();
        let u = Box::leak(Box::new(Ui {
            app: app.clone(),
            ventana: Cell::new(null_mut()),
            panel: Default::default(),
            sup: Default::default(),
            letras: Default::default(),
            escala: Cell::new(1.0),
            icono: Cell::new((null_mut(), 0)),
            puesto: Cell::new(false),
            m_barra: RegisterWindowMessageW(w("TaskbarCreated").as_ptr()),
            cerrado: Cell::new(Instant::now()),
            dialogo: Cell::new(false),
            abajo: Cell::new(None),
            fuera: Cell::new(true),
            hubo_pregunta: Cell::new(false),
            conexiones: Cell::new(0),
            mini: Default::default(),
            mini_num: Cell::new(0),
            grande: Default::default(),
            ultimas: Default::default(),
            copias: Cell::new(0),
            cargando: Cell::new(false),
            red: Default::default(),
            otro: Default::default(),
        }));
        let h = CreateWindowExW(WS_EX_TOOLWINDOW, w(CLASE).as_ptr(), w("betterWTU").as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), inst, null());
        if h.is_null() {
            return 3;
        }
        BANDEJA.store(h as isize, Ordering::Release);
        UI.with(|x| x.set(u));
        u.actualizar_icono(true);
        app.arrancar();
        if primera {
            // La primera vez no hay nada que esperar: enseñar cómo se conecta una cámara
            u.abrir_panel(true);
        }
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    app.cerrar(Duration::from_secs(12));
    0
}

#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn preguntas_a_windows() {
        println!("redes: {:?}, hay: {}", redes_conectadas(), mirar_red().hay);
        println!("otro programa: {:?}", otro_programa());
        let antes = abre_con_windows();
        poner_arranque(true);
        assert!(abre_con_windows());
        poner_arranque(antes);
        assert_eq!(abre_con_windows(), antes);
        assert_eq!(corta(Path::new("C:\\Users\\yo\\Pictures\\Nikon")), "Pictures\\Nikon");
        assert_eq!(corta(Path::new("E:\\Nikon")), "E:\\Nikon");
        let mut l = LetrasGdi::nueva();
        assert!(l.ancho("Todo al día", 20.0, Peso::Fuerte) > 60.0);
    }
}
