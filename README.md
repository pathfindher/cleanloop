# CleanLoop — Grabador WASAPI Loopback → FLAC (Pre-FxSound)

Aplicación minimalista y ultra ligera en Rust para capturar el audio del sistema en Windows directamente en **FLAC sin pérdida** a la frecuencia nativa de tu dispositivo.

## Características
- **Señal limpia (Pre-FX):** Prioriza automáticamente el dispositivo virtual de **FxSound** para capturar antes del procesamiento, y permite cambiar de salida (por ejemplo, a tu **Fast Track C400**) desde el selector.
- **FLAC en calidad original:** Captura en la frecuencia de muestreo y canales nativos de Windows sin resampling. Las señales 32-bit float de WASAPI se cuantizan sin pérdida a **24-bit PCM** (máximo soportado por el estándar FLAC).
- **Guardado automático:** Guarda en `Música\Grabaciones` y renombra cada archivo al detener la grabación con fecha, hora y duración exacta (ej. `2026-12-01_15-35-12__01m24s.flac`).
- **Ventana flotante minimalista:** Sin bordes, siempre visible (`PIN`), arrastrable desde la barra superior y con medidor estéreo L/R en tiempo real.

## Compilación en Windows
```powershell
cargo build --release
```
El ejecutable final queda en `target\release\cleanloop.exe` (sin consola en segundo plano).
