//! Cámaras por USB, con el acceso que ya trae Windows (WPD). No hace falta instalar ningún
//! controlador, y el Explorador puede seguir viendo la cámara.
//!
//! Windows deja mandar cualquier orden PTP en tres pasos: empezar, leer los datos y terminar.
//! <https://learn.microsoft.com/windows/win32/wpd_sdk/supporting-mtp-extensions>

use crate::ptp::{Cables, Enlace, Error, Res, GET_OBJECT};
use std::cell::{Cell, RefCell};
use std::time::Duration;
use windows::core::{GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Devices::PortableDevices::*;
use windows::Win32::Foundation::{ERROR_BUSY, PROPERTYKEY};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};

/// Nikon en USB
const FABRICANTE: &str = "vid_04b0";
const TROZO: usize = 4 * 1024 * 1024;
const MAX_ORDEN: u64 = 128 * 1024 * 1024;
/// "Vuelve a probar": la cámara o Windows están ocupados
const OCUPADO: u16 = 0x2019;

/// COM preparado en este hilo mientras exista.
struct Com;
impl Com {
    fn nuevo() -> Self {
        // Seguro: si ya estaba preparado, solo cuenta una vez más
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        Com
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

/// Texto que reserva Windows y soltamos nosotros.
unsafe fn tomar(t: PWSTR) -> String {
    if t.is_null() {
        return String::new();
    }
    let s = String::from_utf16_lossy(t.as_wide());
    CoTaskMemFree(Some(t.0 as *const _));
    s
}

fn w(t: &str) -> Vec<u16> {
    t.encode_utf16().chain([0]).collect()
}

fn mal(que: &str, e: windows::core::Error) -> Error {
    Error::Conexion(format!("{que} (USB 0x{:08X})", e.code().0))
}

pub struct Usb;

impl Cables for Usb {
    fn buscar(&self) -> Vec<String> {
        let _com = Com::nuevo();
        // Seguro: la primera llamada pide cuántos hay y la segunda rellena justo esos
        unsafe {
            let Ok(m) = CoCreateInstance::<_, IPortableDeviceManager>(&PortableDeviceManager, None, CLSCTX_INPROC_SERVER) else {
                return Vec::new();
            };
            let _ = m.RefreshDeviceList();
            let mut n = 0u32;
            if m.GetDevices(std::ptr::null_mut(), &mut n).is_err() || n == 0 || n > 64 {
                return Vec::new();
            }
            let mut l = vec![PWSTR::null(); n as usize];
            if m.GetDevices(l.as_mut_ptr(), &mut n).is_err() {
                return Vec::new();
            }
            l.into_iter().map(|t| tomar(t)).filter(|t| t.to_ascii_lowercase().contains(FABRICANTE)).collect()
        }
    }

    fn abrir(&self, cual: &str) -> Res<Box<dyn Enlace>> {
        let com = Com::nuevo();
        unsafe {
            let datos = valores()?;
            let nombre = w("betterWTU");
            let r = datos.SetStringValue(&WPD_CLIENT_NAME, PCWSTR(nombre.as_ptr()))
                .and_then(|_| datos.SetUnsignedIntegerValue(&WPD_CLIENT_MAJOR_VERSION, 0))
                .and_then(|_| datos.SetUnsignedIntegerValue(&WPD_CLIENT_MINOR_VERSION, 3))
                .and_then(|_| datos.SetUnsignedIntegerValue(&WPD_CLIENT_REVISION, 0))
                // Identidad que se le presta al controlador: "suplantar", lo que pide su documentación
                .and_then(|_| datos.SetUnsignedIntegerValue(&WPD_CLIENT_SECURITY_QUALITY_OF_SERVICE, 2 << 16));
            r.map_err(|e| mal("no se pudo preparar el cable", e))?;
            let d: IPortableDevice = CoCreateInstance(&PortableDevice, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| mal("Windows no tiene acceso a cámaras por USB", e))?;
            let id = w(cual);
            d.Open(PCWSTR(id.as_ptr()), &datos).map_err(|e| mal("Windows no deja abrir la cámara", e))?;
            Ok(Box::new(ConexionUsb::con(d, crear, Some(com))))
        }
    }
}

unsafe fn valores() -> Res<IPortableDeviceValues> {
    CoCreateInstance(&PortableDeviceValues, None, CLSCTX_INPROC_SERVER).map_err(|e| mal("falta una pieza de Windows", e))
}
unsafe fn lista() -> Res<IPortableDevicePropVariantCollection> {
    CoCreateInstance(&PortableDevicePropVariantCollection, None, CLSCTX_INPROC_SERVER)
        .map_err(|e| mal("falta una pieza de Windows", e))
}

/// Los dos objetos de Windows que hacen falta para cada orden. Las pruebas ponen los suyos.
type Crear = fn() -> Res<(IPortableDeviceValues, IPortableDevicePropVariantCollection)>;
fn crear() -> Res<(IPortableDeviceValues, IPortableDevicePropVariantCollection)> {
    unsafe { Ok((valores()?, lista()?)) }
}

struct ConexionUsb {
    d: Option<IPortableDevice>,
    crear: Crear,
    viva: Cell<bool>,
    /// Windows pide un hueco del tamaño de lo que va a llegar, aunque luego no lo use
    hueco: RefCell<Vec<u8>>,
    _com: Option<Com>,
}

/// Lo que ha ido mal en un paso.
enum Fallo {
    /// La cámara ha contestado con este código
    Codigo(u16),
    Roto(Error),
}

impl ConexionUsb {
    fn con(d: IPortableDevice, crear: Crear, com: Option<Com>) -> Self {
        Self { d: Some(d), crear, viva: Cell::new(true), hueco: Default::default(), _com: com }
    }

    fn fallo(&self, h: HRESULT) -> Fallo {
        let n = h.0 as u32;
        // Algunas respuestas de la cámara llegan disfrazadas de error de Windows
        if n >> 16 == 0x8004 && matches!(n & 0xFFFF, 0x2002..=0x2FFF | 0xA000..=0xAFFF) {
            return Fallo::Codigo(n as u16);
        }
        if h == HRESULT::from_win32(ERROR_BUSY.0) {
            return Fallo::Codigo(OCUPADO);
        }
        self.viva.set(false);
        Fallo::Roto(Error::Conexion(format!("se ha perdido la conexión por cable (USB 0x{n:08X})")))
    }

    /// Un paso: manda la orden a Windows y mira los dos sitios donde puede haber un error.
    unsafe fn paso(&self, que: &PROPERTYKEY, p: &IPortableDeviceValues) -> Result<IPortableDeviceValues, Fallo> {
        let d = self.d.as_ref().filter(|_| self.viva.get())
            .ok_or_else(|| Fallo::Roto(Error::Conexion("la cámara ya no está conectada por cable".into())))?;
        let categoria: GUID = que.fmtid;
        p.SetGuidValue(&WPD_PROPERTY_COMMON_COMMAND_CATEGORY, &categoria).map_err(|e| self.fallo(e.code()))?;
        p.SetUnsignedIntegerValue(&WPD_PROPERTY_COMMON_COMMAND_ID, que.pid).map_err(|e| self.fallo(e.code()))?;
        let r = d.SendCommand(0, p).map_err(|e| self.fallo(e.code()))?;
        match r.GetErrorValue(&WPD_PROPERTY_COMMON_HRESULT) {
            Ok(h) if h.is_err() => Err(self.fallo(h)),
            _ => Ok(r),
        }
    }

    unsafe fn empezar(&self, que: &PROPERTYKEY, codigo: u16, params: &[u32]) -> Result<IPortableDeviceValues, Fallo> {
        let (p, l) = (self.crear)().map_err(Fallo::Roto)?;
        for v in params {
            l.Add(&PROPVARIANT::from(*v)).map_err(|e| self.fallo(e.code()))?;
        }
        p.SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_OPERATION_CODE, codigo as u32)
            .and_then(|_| p.SetIPortableDevicePropVariantCollectionValue(&WPD_PROPERTY_MTP_EXT_OPERATION_PARAMS, &l))
            .map_err(|e| self.fallo(e.code()))?;
        self.paso(que, &p)
    }

    unsafe fn trozo(&self, turno: PCWSTR, n: usize, recibir: &mut dyn FnMut(&[u8]) -> Res<()>) -> Result<usize, Fallo> {
        let (p, _) = (self.crear)().map_err(Fallo::Roto)?;
        let mut h = self.hueco.borrow_mut();
        if h.len() < n {
            h.resize(n, 0);
        }
        p.SetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT, turno)
            .and_then(|_| p.SetBufferValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, &h[..n]))
            .and_then(|_| p.SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_READ, n as u32))
            .map_err(|e| self.fallo(e.code()))?;
        let r = self.paso(&WPD_COMMAND_MTP_EXT_READ_DATA, &p)?;
        let (mut b, mut hay) = (std::ptr::null_mut::<u8>(), 0u32);
        r.GetBufferValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, &mut b, &mut hay).map_err(|e| self.fallo(e.code()))?;
        // Cuántos de esos bytes son buenos. Si no lo dice, todos.
        let buenos = r.GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_READ).unwrap_or(hay).min(hay) as usize;
        let s = if b.is_null() || buenos == 0 { Ok(()) } else { recibir(std::slice::from_raw_parts(b, buenos)) };
        CoTaskMemFree(Some(b as *const _));
        s.map_err(Fallo::Roto)?;
        Ok(buenos)
    }

    /// Una orden que trae datos. Pase lo que pase en medio, hay que terminarla: si no, Windows
    /// y la cámara dejan de entenderse.
    unsafe fn leer_todo(&self, codigo: u16, params: &[u32], max: u64, recibir: &mut dyn FnMut(&[u8]) -> Res<()>) -> Result<u16, Fallo> {
        let r = self.empezar(&WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_READ, codigo, params)?;
        let turno = r.GetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT).map_err(|e| self.fallo(e.code()))?;
        let total = r.GetUnsignedLargeIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE)
            .or_else(|_| r.GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE).map(u64::from))
            .unwrap_or(0);
        let sin_saber = total == u32::MAX as u64;
        let (mut hecho, mut problema) = (0u64, None);
        if total > max && !sin_saber {
            problema = Some(Fallo::Roto(Error::Conexion("la cámara mandó demasiados datos".into())));
        }
        while problema.is_none() && (sin_saber || hecho < total) {
            let n = if sin_saber { TROZO } else { (total - hecho).min(TROZO as u64) as usize };
            match self.trozo(PCWSTR(turno.0), n, recibir) {
                Ok(m) => {
                    hecho += m as u64;
                    if m < n && (sin_saber || m == 0) {
                        break;
                    }
                }
                Err(f) => problema = Some(f),
            }
        }
        let fin = self.terminar(turno);
        if let Some(p) = problema {
            // Si se cortó a medias, no fiarse de lo que venga después
            if hecho < total || total > max {
                self.viva.set(false);
            }
            return Err(p);
        }
        fin
    }

    /// Una orden que lleva datos a la cámara.
    unsafe fn escribir(&self, codigo: u16, params: &[u32], datos: &[u8]) -> Result<u16, Fallo> {
        let (p, l) = (self.crear)().map_err(Fallo::Roto)?;
        for v in params {
            l.Add(&PROPVARIANT::from(*v)).map_err(|e| self.fallo(e.code()))?;
        }
        p.SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_OPERATION_CODE, codigo as u32)
            .and_then(|_| p.SetIPortableDevicePropVariantCollectionValue(&WPD_PROPERTY_MTP_EXT_OPERATION_PARAMS, &l))
            .and_then(|_| p.SetUnsignedLargeIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE, datos.len() as u64))
            .map_err(|e| self.fallo(e.code()))?;
        let r = self.paso(&WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_WRITE, &p)?;
        let turno = r.GetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT).map_err(|e| self.fallo(e.code()))?;
        let mandado = (self.crear)().map_err(Fallo::Roto).and_then(|(p, _)| {
            p.SetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT, PCWSTR(turno.0))
                .and_then(|_| p.SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_WRITE, datos.len() as u32))
                .and_then(|_| p.SetBufferValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, datos))
                .map_err(|e| self.fallo(e.code()))?;
            self.paso(&WPD_COMMAND_MTP_EXT_WRITE_DATA, &p)
        });
        let fin = self.terminar(turno);
        mandado?;
        fin
    }

    /// Cierra la orden en marcha y dice qué contestó la cámara.
    unsafe fn terminar(&self, turno: PWSTR) -> Result<u16, Fallo> {
        let fin = (self.crear)().map_err(Fallo::Roto).and_then(|(p, _)| {
            p.SetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT, PCWSTR(turno.0)).map_err(|e| self.fallo(e.code()))?;
            self.paso(&WPD_COMMAND_MTP_EXT_END_DATA_TRANSFER, &p)
        });
        CoTaskMemFree(Some(turno.0 as *const _));
        self.respuesta(&fin?)
    }

    unsafe fn respuesta(&self, r: &IPortableDeviceValues) -> Result<u16, Fallo> {
        r.GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_RESPONSE_CODE).map(|c| c as u16).map_err(|e| self.fallo(e.code()))
    }
}

impl Enlace for ConexionUsb {
    fn orden(&mut self, codigo: u16, params: &[u32]) -> Res<(u16, Vec<u8>)> {
        let mut datos = Vec::new();
        let r = unsafe {
            self.leer_todo(codigo, params, MAX_ORDEN, &mut |d| {
                datos.extend_from_slice(d);
                Ok(())
            })
        };
        match r {
            Ok(r) => Ok((r, datos)),
            Err(Fallo::Codigo(r)) => Ok((r, Vec::new())),
            Err(Fallo::Roto(e)) => Err(e),
        }
    }

    fn sin_datos(&mut self, codigo: u16, params: &[u32]) -> Res<u16> {
        let r = unsafe {
            self.empezar(&WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITHOUT_DATA_PHASE, codigo, params).and_then(|r| self.respuesta(&r))
        };
        match r {
            Ok(r) | Err(Fallo::Codigo(r)) => Ok(r),
            Err(Fallo::Roto(e)) => Err(e),
        }
    }

    fn poner_prop(&mut self, prop: u32, valor: &[u8]) -> Res<u16> {
        match unsafe { self.escribir(crate::ptp::SET_PROP, &[prop], valor) } {
            Ok(r) | Err(Fallo::Codigo(r)) => Ok(r),
            Err(Fallo::Roto(e)) => Err(e),
        }
    }

    fn entero(&mut self, handle: u32, recibir: &mut dyn FnMut(&[u8]) -> Res<()>) -> Res<()> {
        match unsafe { self.leer_todo(GET_OBJECT, &[handle], u64::MAX, recibir) } {
            Ok(crate::ptp::OK) => Ok(()),
            Ok(r) | Err(Fallo::Codigo(r)) => Err(Error::Respuesta(GET_OBJECT, r)),
            Err(Fallo::Roto(e)) => Err(e),
        }
    }

    /// Por cable no escuchamos avisos: se mira la lista cada pocos segundos.
    fn aviso(&self, espera: Duration) -> Option<u16> {
        std::thread::sleep(espera);
        None
    }

    fn viva(&self) -> bool {
        self.viva.get()
    }
}

impl Drop for ConexionUsb {
    fn drop(&mut self) {
        if let Some(d) = self.d.take() {
            unsafe { let _ = d.Close(); }
        }
        // `d` se suelta aquí, antes que COM
    }
}

/// Un controlador de mentira que exige los pasos que describe la documentación. No demuestra
/// cómo se porta una cámara de verdad.
#[cfg(test)]
mod pruebas {
    use super::*;
    use std::collections::HashMap;
    use std::rc::Rc;
    use windows::core::{implement, IUnknown, Ref, Result, BOOL};
    use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, E_NOTIMPL, ERROR_NOT_FOUND};
    use windows::Win32::System::Com::CoTaskMemAlloc;
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

    #[derive(Clone)]
    enum V { U4(u32), U8(u64), S(String), G(GUID), B(Vec<u8>), L(IPortableDevicePropVariantCollection), E(HRESULT) }

    #[implement(IPortableDeviceValues)]
    #[derive(Default)]
    struct Valores(RefCell<HashMap<(u128, u32), V>>);
    impl Valores {
        unsafe fn pon(&self, k: *const PROPERTYKEY, v: V) -> Result<()> {
            self.0.borrow_mut().insert(((*k).fmtid.to_u128(), (*k).pid), v);
            Ok(())
        }
        unsafe fn da(&self, k: *const PROPERTYKEY) -> Result<V> {
            self.0.borrow().get(&((*k).fmtid.to_u128(), (*k).pid)).cloned().ok_or(HRESULT::from_win32(ERROR_NOT_FOUND.0).into())
        }
    }
    unsafe fn copia(d: &[u8]) -> *mut u8 {
        let p = CoTaskMemAlloc(d.len().max(1)) as *mut u8;
        std::ptr::copy_nonoverlapping(d.as_ptr(), p, d.len());
        p
    }
    type K = *const PROPERTYKEY;
    macro_rules! no { ($($n:ident($($a:ty),*) -> $r:ty;)*) => { $(fn $n(&self, $(_: $a),*) -> Result<$r> { Err(E_NOTIMPL.into()) })* } }
    impl IPortableDeviceValues_Impl for Valores_Impl {
        fn SetStringValue(&self, k: K, v: &PCWSTR) -> Result<()> { unsafe { self.pon(k, V::S(v.to_string().unwrap())) } }
        fn GetStringValue(&self, k: K) -> Result<PWSTR> {
            unsafe {
                let V::S(s) = self.da(k)? else { return Err(E_INVALIDARG.into()) };
                let b: Vec<u8> = s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
                Ok(PWSTR(copia(&b) as *mut u16))
            }
        }
        fn SetUnsignedIntegerValue(&self, k: K, v: u32) -> Result<()> { unsafe { self.pon(k, V::U4(v)) } }
        fn GetUnsignedIntegerValue(&self, k: K) -> Result<u32> { match unsafe { self.da(k)? } { V::U4(v) => Ok(v), _ => Err(E_INVALIDARG.into()) } }
        fn SetUnsignedLargeIntegerValue(&self, k: K, v: u64) -> Result<()> { unsafe { self.pon(k, V::U8(v)) } }
        fn GetUnsignedLargeIntegerValue(&self, k: K) -> Result<u64> { match unsafe { self.da(k)? } { V::U8(v) => Ok(v), _ => Err(E_INVALIDARG.into()) } }
        fn SetErrorValue(&self, k: K, v: HRESULT) -> Result<()> { unsafe { self.pon(k, V::E(v)) } }
        fn GetErrorValue(&self, k: K) -> Result<HRESULT> { match unsafe { self.da(k)? } { V::E(v) => Ok(v), _ => Err(E_INVALIDARG.into()) } }
        fn SetGuidValue(&self, k: K, v: *const GUID) -> Result<()> { unsafe { self.pon(k, V::G(*v)) } }
        fn GetGuidValue(&self, k: K) -> Result<GUID> { match unsafe { self.da(k)? } { V::G(v) => Ok(v), _ => Err(E_INVALIDARG.into()) } }
        fn SetBufferValue(&self, k: K, p: *const u8, n: u32) -> Result<()> { unsafe { self.pon(k, V::B(std::slice::from_raw_parts(p, n as usize).to_vec())) } }
        fn GetBufferValue(&self, k: K, p: *mut *mut u8, n: *mut u32) -> Result<()> {
            unsafe {
                let V::B(b) = self.da(k)? else { return Err(E_INVALIDARG.into()) };
                *p = copia(&b);
                *n = b.len() as u32;
            }
            Ok(())
        }
        fn SetIPortableDevicePropVariantCollectionValue(&self, k: K, v: Ref<IPortableDevicePropVariantCollection>) -> Result<()> { unsafe { self.pon(k, V::L(v.ok()?.clone())) } }
        fn GetIPortableDevicePropVariantCollectionValue(&self, k: K) -> Result<IPortableDevicePropVariantCollection> { match unsafe { self.da(k)? } { V::L(v) => Ok(v), _ => Err(E_INVALIDARG.into()) } }
        no! {
            GetCount(*const u32) -> (); GetAt(u32, *mut PROPERTYKEY, *mut PROPVARIANT) -> (); SetValue(K, *const PROPVARIANT) -> (); GetValue(K) -> PROPVARIANT;
            SetSignedIntegerValue(K, i32) -> (); GetSignedIntegerValue(K) -> i32; SetSignedLargeIntegerValue(K, i64) -> (); GetSignedLargeIntegerValue(K) -> i64;
            SetFloatValue(K, f32) -> (); GetFloatValue(K) -> f32; SetKeyValue(K, K) -> (); GetKeyValue(K, *mut PROPERTYKEY) -> ();
            SetBoolValue(K, BOOL) -> (); GetBoolValue(K) -> BOOL; SetIUnknownValue(K, Ref<IUnknown>) -> (); GetIUnknownValue(K) -> IUnknown;
            SetIPortableDeviceValuesValue(K, Ref<IPortableDeviceValues>) -> (); GetIPortableDeviceValuesValue(K) -> IPortableDeviceValues;
            SetIPortableDeviceKeyCollectionValue(K, Ref<IPortableDeviceKeyCollection>) -> (); GetIPortableDeviceKeyCollectionValue(K) -> IPortableDeviceKeyCollection;
            SetIPortableDeviceValuesCollectionValue(K, Ref<IPortableDeviceValuesCollection>) -> (); GetIPortableDeviceValuesCollectionValue(K) -> IPortableDeviceValuesCollection;
            RemoveValue(K) -> (); CopyValuesFromPropertyStore(Ref<IPropertyStore>) -> (); CopyValuesToPropertyStore(Ref<IPropertyStore>) -> (); Clear() -> ();
        }
    }

    #[implement(IPortableDevicePropVariantCollection)]
    #[derive(Default)]
    struct Lista(RefCell<Vec<u32>>);
    impl IPortableDevicePropVariantCollection_Impl for Lista_Impl {
        fn Add(&self, v: *const PROPVARIANT) -> Result<()> {
            // Tiene que ser VT_UI4 (19)
            unsafe {
                if (*v).vt().0 != 19 { return Err(E_INVALIDARG.into()); }
                self.0.borrow_mut().push(u32::try_from(&*v)?);
            }
            Ok(())
        }
        fn GetCount(&self, n: *const u32) -> Result<()> { unsafe { *(n as *mut u32) = self.0.borrow().len() as u32 }; Ok(()) }
        fn GetAt(&self, i: u32, v: *const PROPVARIANT) -> Result<()> { unsafe { (v as *mut PROPVARIANT).write(PROPVARIANT::from(self.0.borrow()[i as usize])) }; Ok(()) }
        no! { GetType() -> u16; ChangeType(u16) -> (); Clear() -> (); RemoveAt(u32) -> (); }
    }

    #[derive(Default)]
    struct Mundo {
        /// Orden en marcha: datos, cuánto se ha leído y respuesta
        marcha: Option<(Vec<u8>, usize, u16)>,
        archivo: Vec<u8>,
        /// Qué contesta a la siguiente
        niega: Option<u16>,
        disfrazado: bool,
        sin_tamano: bool,
        desenchufar_en: Option<usize>,
        acabadas: u32,
        /// Lo que ha escrito el PC: propiedad y valor
        escrito: Vec<(u32, Vec<u8>)>,
        por_escribir: Option<(u32, u64)>,
        ordenes: Vec<(u32, Vec<u32>)>,
    }
    #[implement(IPortableDevice)]
    struct Aparato(Rc<RefCell<Mundo>>);
    impl IPortableDevice_Impl for Aparato_Impl {
        fn SendCommand(&self, _: u32, p: Ref<IPortableDeviceValues>) -> Result<IPortableDeviceValues> {
            let (p, mut m) = (p.ok()?, self.0.borrow_mut());
            let sale: IPortableDeviceValues = Valores::default().into();
            unsafe {
                assert_eq!(p.GetGuidValue(&WPD_PROPERTY_COMMON_COMMAND_CATEGORY)?, WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS);
                let que = p.GetUnsignedIntegerValue(&WPD_PROPERTY_COMMON_COMMAND_ID)?;
                sale.SetErrorValue(&WPD_PROPERTY_COMMON_HRESULT, HRESULT(0))?;
                if que == WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_READ.pid {
                    assert!(m.marcha.is_none(), "la orden anterior no se terminó");
                    let op = p.GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_OPERATION_CODE)?;
                    let l = p.GetIPortableDevicePropVariantCollectionValue(&WPD_PROPERTY_MTP_EXT_OPERATION_PARAMS)?;
                    let n = 0u32;
                    l.GetCount(&n)?;
                    let ps: Vec<u32> = (0..n).map(|i| { let v = PROPVARIANT::default(); l.GetAt(i, &v).unwrap(); u32::try_from(&v).unwrap() }).collect();
                    m.ordenes.push((op, ps.clone()));
                    if let Some(c) = m.niega.take() {
                        if m.disfrazado {
                            sale.SetErrorValue(&WPD_PROPERTY_COMMON_HRESULT, HRESULT((0x8004_0000 | c as u32) as i32))?;
                            return Ok(sale);
                        }
                        m.marcha = Some((Vec::new(), 0, c));
                    } else {
                        let d = if op == 0x101B { let (a, b) = (ps[1] as usize, ps[2] as usize); m.archivo[a..(a + b).min(m.archivo.len())].to_vec() } else { m.archivo.clone() };
                        m.marcha = Some((d, 0, 0x2001));
                    }
                    let t = if m.sin_tamano { u32::MAX as u64 } else { m.marcha.as_ref().unwrap().0.len() as u64 };
                    sale.SetUnsignedLargeIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE, t)?;
                    let c = w("turno 1");
                    sale.SetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT, PCWSTR(c.as_ptr()))?;
                    return Ok(sale);
                }
                if que == WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITHOUT_DATA_PHASE.pid {
                    assert!(m.marcha.is_none());
                    m.ordenes.push((p.GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_OPERATION_CODE)?, vec![]));
                    let r = m.niega.take().unwrap_or(0x2001);
                    sale.SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_RESPONSE_CODE, r as u32)?;
                    return Ok(sale);
                }
                if que == WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_WRITE.pid {
                    assert!(m.marcha.is_none());
                    assert_eq!(p.GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_OPERATION_CODE)?, 0x1016);
                    let l = p.GetIPortableDevicePropVariantCollectionValue(&WPD_PROPERTY_MTP_EXT_OPERATION_PARAMS)?;
                    let v = PROPVARIANT::default();
                    l.GetAt(0, &v)?;
                    m.por_escribir = Some((u32::try_from(&v)?, p.GetUnsignedLargeIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE)?));
                    m.marcha = Some((Vec::new(), 0, m.niega.take().unwrap_or(0x2001)));
                    let c = w("turno 1");
                    sale.SetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT, PCWSTR(c.as_ptr()))?;
                    return Ok(sale);
                }
                let t = p.GetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT)?;
                assert_eq!(tomar(t), "turno 1");
                if que == WPD_COMMAND_MTP_EXT_READ_DATA.pid {
                    let n = p.GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_READ)? as usize;
                    let (mut b, mut hay) = (std::ptr::null_mut(), 0);
                    p.GetBufferValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, &mut b, &mut hay)?;
                    CoTaskMemFree(Some(b as *const _));
                    assert_eq!(hay as usize, n);
                    let en = m.desenchufar_en;
                    let (d, i, _) = m.marcha.as_mut().unwrap();
                    if en.is_some_and(|e| *i >= e) {
                        return Err(HRESULT(0x8007_001Fu32 as i32).into());
                    }
                    let j = (*i + n).min(d.len());
                    // Como hace Windows: devuelve el hueco entero y dice cuántos bytes valen
                    let mut b = d[*i..j].to_vec();
                    b.resize(n, 0xEE);
                    sale.SetBufferValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, &b)?;
                    sale.SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_READ, (j - *i) as u32)?;
                    *i = j;
                } else if que == WPD_COMMAND_MTP_EXT_WRITE_DATA.pid {
                    let (prop, total) = m.por_escribir.take().unwrap();
                    let (mut b, mut hay) = (std::ptr::null_mut(), 0);
                    p.GetBufferValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, &mut b, &mut hay)?;
                    assert!(hay as u64 == total && p.GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_WRITE)? == hay);
                    m.escrito.push((prop, std::slice::from_raw_parts(b, hay as usize).to_vec()));
                    CoTaskMemFree(Some(b as *const _));
                    sale.SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_WRITTEN, hay)?;
                } else {
                    assert_eq!(que, WPD_COMMAND_MTP_EXT_END_DATA_TRANSFER.pid);
                    let (_, _, r) = m.marcha.take().unwrap();
                    m.acabadas += 1;
                    sale.SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_RESPONSE_CODE, r as u32)?;
                }
            }
            Ok(sale)
        }
        fn Close(&self) -> Result<()> { Ok(()) }
        no! {
            Open(&PCWSTR, Ref<IPortableDeviceValues>) -> (); Content() -> IPortableDeviceContent; Capabilities() -> IPortableDeviceCapabilities; Cancel() -> ();
            Advise(u32, Ref<IPortableDeviceEventCallback>, Ref<IPortableDeviceValues>) -> PWSTR; Unadvise(&PCWSTR) -> (); GetPnPDeviceID() -> PWSTR;
        }
    }
    fn nueva(n: usize) -> (ConexionUsb, Rc<RefCell<Mundo>>) {
        let m = Rc::new(RefCell::new(Mundo { archivo: (0..n).map(|i| (i * 7 % 251) as u8).collect(), ..Default::default() }));
        (ConexionUsb::con(Aparato(m.clone()).into(), || Ok((Valores::default().into(), Lista::default().into())), Some(Com::nuevo())), m)
    }

    #[test]
    fn ordenes_por_cable() {
        let _com = Com::nuevo();
        let (mut c, m) = nueva(9 * 1024 * 1024 + 5);
        // Un trozo, un archivo entero, y sin saber el tamaño
        assert_eq!(c.leer(5, 100, 1000, 9_000_000).unwrap(), m.borrow().archivo[100..1100]);
        assert_eq!(m.borrow().ordenes[0], (0x101B, vec![5, 100, 1000]));
        for sin_tamano in [false, true] {
            m.borrow_mut().sin_tamano = sin_tamano;
            let mut d = Vec::new();
            c.entero(5, &mut |x| { d.extend_from_slice(x); Ok(()) }).unwrap();
            assert!(d == m.borrow().archivo);
        }
        m.borrow_mut().sin_tamano = false;
        // La cámara dice que no, de las dos formas en que puede llegar. Sigue viva.
        for disfrazado in [false, true] {
            m.borrow_mut().niega = Some(0x200F);
            m.borrow_mut().disfrazado = disfrazado;
            assert_eq!(c.orden(0x1008, &[1]).unwrap(), (0x200F, vec![]));
            assert!(c.viva());
        }
        assert_eq!(m.borrow().acabadas, 4);
        // Escribir una propiedad y mandar una orden sin datos
        assert_eq!(c.poner_prop(0xD1F0, &[1]).unwrap(), 0x2001);
        m.borrow_mut().niega = Some(0x200F);
        assert_eq!(c.poner_prop(0xD1F0, &[1]).unwrap(), 0x200F);
        assert_eq!((&m.borrow().escrito[..], m.borrow().acabadas), (&[(0xD1F0, vec![1]), (0xD1F0, vec![1])][..], 6));
        m.borrow_mut().niega = Some(0x200F);
        assert_eq!((c.sin_datos(0x9435, &[1]).unwrap(), c.sin_datos(0x9435, &[1]).unwrap()), (0x200F, 0x2001));
        // Falla el disco a medias: la orden se termina igual
        assert!(matches!(c.entero(5, &mut |_| Err(Error::Disco("lleno".into()))), Err(Error::Disco(_))));
        assert_eq!(m.borrow().acabadas, 7);
        // Se desenchufa a mitad
        let (mut c, m) = nueva(9 * 1024 * 1024);
        m.borrow_mut().desenchufar_en = Some(4 * 1024 * 1024);
        assert!(matches!(c.orden(0x1009, &[1]), Err(Error::Conexion(_))) && !c.viva());
        assert!(matches!(c.orden(0x1001, &[]), Err(Error::Conexion(_))));
        let _ = E_FAIL;
    }

    #[test]
    fn buscar_no_se_cae() {
        println!("cámaras Nikon por USB: {}", Usb.buscar().len());
        assert!(Usb.abrir(r"\\?\usb#vid_04b0&pid_0000#no_existe").is_err());
    }
}
