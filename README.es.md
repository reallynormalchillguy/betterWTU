<p align="center"><img src="docs/img/icon.png" width="96" alt=""></p>
<h1 align="center">betterWTU</h1>
<p align="center"><b>Enciende tu Nikon y tus fotos y vídeos se copian solos a tu PC con Windows, ordenados en carpetas.</b><br>Automático, por Wi-Fi o por cable USB. Hecho en Rust.</p>
<p align="center"><a href="../../releases/latest"><b>Descargar para Windows</b></a> · <a href="README.md">English</a> · <b>Español</b></p>

Hice esta app porque necesitaba Wireless Transmitter Utility (WTU), el programa de Nikon, pero que funcionara bien con mis cámaras. Es un icono junto al reloj que espera a la cámara y copia lo nuevo.

**Ni te enteras de que está abierta.** Este es el Administrador de tareas de Windows con betterWTU esperando en segundo plano: 0 % de CPU, 2,8 MB de memoria, y nada de disco ni de red.

<p align="center"><img src="docs/img/idle.png" alt="Administrador de tareas: betterWTU, 0 % de CPU, 2,8 MB de memoria, 0 MB/s de disco, 0 Mbps de red, 0 % de GPU"></p>

> **Usada y probada con una Nikon ZR y una Nikon Z5. Con otras cámaras aún no se ha probado.** Puede que funcionen, pero nadie lo ha comprobado. Si pruebas otra, [cuéntame cómo fue](../../issues/new/choose), tanto si va bien como si no.

## Cómo funciona

### Por Wi-Fi

Solo hay que emparejar la cámara la primera vez. La Z5 tiene sus particularidades: en la mía, además, hay que activar el Wi-Fi de la cámara cada vez que se enciende ([más abajo](#z5-por-wi-fi)). Con el cable no hace falta.

<table>
<tr>
<th width="33%">1. Emparéjala, una sola vez</th>
<th width="33%">2. Enciende la cámara</th>
<th width="33%">3. Ya está</th>
</tr>
<tr>
<td valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/img/pair-es-dark.png"><img alt="betterWTU pregunta si en la cámara sale el número 1652" src="docs/img/pair-es-light.png"></picture></td>
<td valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/img/copy-es-dark.png"><img alt="Copiando 3 de 12, quedan 22 segundos" src="docs/img/copy-es-light.png"></picture></td>
<td valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/img/done-es-dark.png"><img alt="Todo al día, 24 fotos y 3 vídeos hoy" src="docs/img/done-es-light.png"></picture></td>
</tr>
<tr>
<td valign="top">Mira que el número sea el mismo que sale en la cámara. Solo se hace una vez.</td>
<td valign="top">Se conecta sola y copia lo nuevo. No tienes que abrir nada.</td>
<td valign="top">Sigue disparando: las fotos nuevas llegan solas.</td>
</tr>
</table>

### Con el cable: enchúfala y también lo hace todo sola

**Enchufa la cámara y enciéndela.** Con betterWTU abierta, eso es todo:

1. Detecta la cámara sola.
2. Importa las fotos y vídeos nuevos.
3. Deja cada uno en su carpeta.

No hay que emparejar nada, ni pulsar «Importar», ni elegir carpeta cada vez. La primera vez que conectas una cámara, te pregunta si quieres todo lo que hay en la tarjeta o solo lo que hagas desde ese momento.

Tus archivos quedan así, ordenados por día o por cámara:

```
Imágenes\Nikon\
└─ 2026-12-27\
   ├─ ZR\
   │  ├─ Fotos\   DSC_0353.NEF
   │  └─ Vídeo\   DSC_0361.MP4
   └─ Z5\
      └─ Fotos\   DSC_1549.NEF
```

### Qué copia sola

| | |
|---|---|
| **Fotos** | ✅ Automático, a la carpeta `Fotos` |
| **Vídeos normales** | ✅ Automático, a la carpeta `Vídeo` |
| **Vídeos RAW** (R3D, N-RAW, ProRes RAW) | ✅ El proxy, que pesa poco, automático.<br>✋ El original, solo cuando tú lo pides, porque puede ocupar decenas de GB |

**Solo los originales RAW se importan a mano.** Si también los quieres automáticos, abre esa cámara en betterWTU y pon **Vídeos RAW** en **Los dos**.

La excepción es la Z5 por Wi-Fi: ahí [la cámara decide qué envía](#z5-por-wi-fi).

<table>
<tr>
<td valign="top" width="50%"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/img/raw-es-dark.png"><img alt="Lista titulada Vídeos RAW: clips R3D, cada uno con su botón Importar" src="docs/img/raw-es-light.png"></picture></td>
<td valign="top" width="50%"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/img/camera-es-dark.png"><img alt="Página de una cámara, con la opción Vídeos RAW: Solo proxy o Los dos" src="docs/img/camera-es-light.png"></picture></td>
</tr>
<tr>
<td valign="top"><b>A mano:</b> en esta lista solo salen los vídeos RAW. Elige los que quieras.</td>
<td valign="top"><b>Automático:</b> con <b>Los dos</b>, los originales de esa cámara se copian siempre.</td>
</tr>
</table>

## Qué tiene de bueno

- **Trabaja sola, por Wi-Fi o por cable.** Puede abrirse con Windows y se conecta cada vez que vuelve la cámara.
- **Los vídeos también.** Si la cámara deja leer su tarjeta, como la ZR, los vídeos se copian sin marcarlos uno a uno.
- **Varias cámaras a la vez.** He copiado de la ZR y la Z5 al mismo tiempo.
- **Las fotos van primero.** Si haces una foto mientras se copia un vídeo largo, la foto se cuela.
- **Si se corta, sigue por donde iba.** Se va el Wi-Fi, se apaga la cámara o cierras el PC: continúa desde el mismo punto.
- **Te deja grabar.** Puedes grabar vídeo con la cámara conectada. En la ZR, la copia espera a que termines.
- **Vídeo RAW sin llenarte el disco.** Los proxies te llegan enseguida, y tú decides qué hacer con los originales.
- **Sin repetidos.** Si la misma foto está en las dos tarjetas, la copia una vez. Y recuerda lo que ya copió.
- **Cuida tus archivos.** betterWTU nunca borra ni escribe nada en la tarjeta, ni pisa archivos de tu PC.
- **Puede comprobar la tarjeta entera antes de formatear.** *Comprobar tarjeta* vuelve a leerla y la compara byte a byte con las copias de tu PC. Te dice qué es distinto y qué está solo en la tarjeta.
- **Pequeña.** Un solo archivo de menos de 2 MB, sin un navegador dentro.

## ¿Funciona con mi cámara?

| Cámara | Wi-Fi | Cable USB |
|---|---|---|
| **Nikon ZR**, firmware 2.00 | ✅ Probada. Copia todo lo nuevo de las dos tarjetas | ✅ Probada con fotos y proxies. También deja grabar |
| **Nikon Z5**, firmware 1.50 | ✅ Probada, pero la cámara decide qué envía ([más abajo](#z5-por-wi-fi)) | ✅ Probada. Copia la tarjeta entera. También deja grabar |
| Z6, Z7 y Z50 (primera generación) | Sin probar. Deberían ir como la Z5 | Sin probar |
| Otras Nikon Z | Sin probar. Deberían ir como la ZR | Sin probar |
| Réflex Nikon | No | Sin probar |

"Deberían" es una suposición, porque las cámaras parecidas hablan de forma parecida. No es una promesa.

### Z5 por Wi-Fi

Por Wi-Fi, la Z5 no deja que el PC lea su tarjeta. Las fotos las envía ella, y betterWTU las recibe.

- **Fotos nuevas:** pon **Connect to PC > Options > Auto send** en On.
- **Fotos antiguas y vídeos:** márcalos en la cámara, al reproducirlos.
- **La tarjeta entera:** usa el cable.
- **Deja "Delete after send" apagado.** Si está activado, la *cámara* borra de la tarjeta cada foto que ya ha enviado, y la única copia que queda es la de tu PC.
- **Si no vuelve a conectarse después de cerrar betterWTU,** apaga y enciende el Wi-Fi de la cámara. A mi Z5 no le ha hecho falta de momento, pero a una cámara parecida, la Z6, sí.
- **En mi Z5, el Wi-Fi está apagado cada vez que se enciende la cámara.** No he encontrado cómo cambiarlo.

## Instalar

Necesitas Windows 10 u 11 de 64 bits. [Descarga una de las dos](../../releases/latest); la app es la misma:

- **`betterWTU-setup.exe`** la instala solo para ti, sin permisos de administrador, y la añade al menú Inicio. Se actualiza desde la propia app: **Ajustes > Buscar actualización**.
- **`betterWTU-standalone.exe`** funciona sin instalar. Va bien para probarla. Para actualizarla, descarga la nueva.

**Windows puede avisarte.** La app es nueva y no está firmada. Si sale "Windows protegió su PC", es porque Windows aún no la conoce. Si tu antivirus dice que es un *virus*, no lo apagues: [mándame el nombre exacto que le da](../../issues/new/choose).

Después, para conectar la cámara:

- **Por Wi-Fi:** en la cámara, abre *Connect to computer* (*Connect to PC* en la Z5), crea un perfil para la misma red que tu PC, y betterWTU la encontrará. Cierra antes WTU y NX Tether: la cámara solo habla con un programa a la vez.
- **Por cable:** enchúfala y enciéndela. No hay que configurar nada.

## Conviene saber

- **Es muy nueva.** Antes de formatear una tarjeta, compruébala y abre algunas de tus copias.
- **Tras cada copia comprueba el tamaño,** y en fotos y vídeos normales también el principio del archivo. Para mirar cada byte, usa *Comprobar tarjeta* en la página de la cámara (desde la versión 0.5.0). Tarda más o menos lo mismo que copiar. Con la Z5, por cable.
- **Si una copia se corta, sigue desde un punto seguro:** lo último que ya se había asegurado de tener en tu disco.
- **La velocidad por Wi-Fi parece depender sobre todo de la cámara,** no de tu router.
- **Solo habla con tu cámara, dentro de tu red.** Sin cuentas, sin nube y sin telemetría. Solo sale a internet si pulsas **Buscar actualización**, para preguntar a GitHub por la última versión. Si actualizas, compara la descarga con el tamaño y el SHA-256 publicados en GitHub, y si no coinciden no la instala.
- Los ajustes y la lista de lo ya copiado están en `%LOCALAPPDATA%\betterWTU`. `ajustes.json` y `copiados.jsonl` llevan el número de serie de tu cámara, así que no los publiques. El informe, `informe.txt`, no lo lleva.

## Ayudar

- **¿Has probado otra cámara?** [Abre un informe](../../issues/new/choose). Es lo que más ayuda.
- **¿Quieres compilarla o cambiar el código?** Mira [CONTRIBUTING.md](CONTRIBUTING.md).
- **¿Te interesa cómo hablan las cámaras?** Mira [docs/PROTOCOL.md](docs/PROTOCOL.md) (en inglés).

## Una rareza

betterWTU también copia fotos y vídeos por USB de una Panasonic Lumix DMC-FX3 y de un Nokia 6500 classic. Está ahí porque los uso yo. Si no los tienes, ignóralo: no cambia nada para ti, y las demás unidades USB ni las mira.

Si tienes alguno, al enchufarlo elige **PC** en la Lumix o **Data storage** en el Nokia.

## Créditos

Estos proyectos documentaron cómo hablan las cámaras Nikon e hicieron posible este: [OpenTether](https://github.com/nugamus/open-tether), [OpenZCine](https://github.com/erik-sutton95/OpenZCine), [OpenCine](https://github.com/erik-sutton95/OpenCine) y [libgphoto2](https://github.com/gphoto/libgphoto2).

Copyright (C) 2026 reallynormalchillguy. [GPL-3.0 o posterior](LICENSE): si repartes una versión modificada, reparte también su código, con la misma licencia. Las versiones 0.4.0 y 0.5.0 salieron con licencia MIT. Los componentes que lleva dentro tienen [sus propias licencias](THIRD_PARTY_LICENSES.txt).

*No oficial. No está hecha, respaldada ni mantenida por Nikon. Nikon y los nombres de las cámaras son marcas de su propietario.*
