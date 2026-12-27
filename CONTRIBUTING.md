# Contributing

English and Spanish are both welcome. The code and its comments are in Spanish.

## Camera reports

The most useful help is trying a camera that is not in the table. [Open a camera report](../../issues/new/choose), whether it worked or not. A camera is marked as tested only with a real report.

Never publish `ajustes.json` or `copiados.jsonl`: they contain your camera's serial number. `informe.txt` doesn't, but it does show your Windows user name if the folder path includes it.

## Rules the app follows

- Never delete, write or format anything on the card.
- Never overwrite a file on the PC.
- Never ask the camera for files while it is recording, if it can tell us.
- Decide by what the camera says it can do, not by its name, whenever possible.

## Where things are

| File | What it does |
|---|---|
| `src/ptp.rs`, `src/mdns.rs` | Finds the camera and talks to it over Wi-Fi |
| `src/usb.rs` | The same over USB, through Windows |
| `src/motor.rs` | Looks after each camera and copies |
| `src/almacen.rs`, `src/registro.rs` | Saving, resuming, settings and the list of copied files |
| `src/estado.rs`, `src/app.rs` | What is going on, and how everything starts |
| `src/miniaturas.rs` | Reads the preview inside each file |
| `src/pintor.rs`, `src/panel.rs`, `src/textos.rs` | Drawing, screens and texts |
| `src/ventana.rs` | Everything specific to Windows |
| `src/bin/motor.rs` | Console program, for tests |
| `instalador/` | The installer, made with NSIS |

## Build

On Linux, with Rust, `mingw-w64` and `nsis`:

```sh
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu --bin betterWTU
makensis -INPUTCHARSET UTF8 -NOCD -DVERSION=0.4.0 \
  -DEXE=target/x86_64-pc-windows-gnu/release/betterWTU.exe \
  -DSALIDA=betterWTU-setup.exe instalador/betterWTU.nsi
```

## Test

```sh
cargo test --release --lib
cargo build --release --bin motor
python3 pruebas/probar.py          # simulated cameras, about 8 minutes, needs numpy
```

The simulated cameras imitate what we saw on real ones. Passing the tests does not prove that a real camera works.
