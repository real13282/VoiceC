# VoiceC

Cambiador de voz en tiempo real de baja latencia para Windows construido con **Tauri v2 + Rust + Signalsmith Stretch (C++17 FFI)** y frontend ligero en **Vanilla TypeScript + Vite**.

## Cómo ejecutar

- **Modo desarrollo** (abre la ventana nativa con recarga en vivo):
  ```powershell
  .\run-dev.cmd
  ```
- **Compilar ejecutable / instalador standalone (`release`)**:
  ```powershell
  .\build-release.cmd
  ```
  El ejecutable optimizado se genera en `src-tauri\target\release\voicec.exe`.

> Los scripts `.cmd` inicializan automáticamente las herramientas de C++ (`vcvars64.bat` de VS 2019 BuildTools) y agregan `%USERPROFILE%\.cargo\bin` al `PATH`.

## Conectar con Discord, OBS o juegos (VB-CABLE)

1. Instala el driver virtual gratuito **VB-CABLE** desde [vb-audio.com/Cable](https://vb-audio.com/Cable/).
2. En **VoiceC**:
   - **Micrófono físico**: tu micrófono real.
   - **Salida principal**: `CABLE Input (VB-Audio Virtual Cable)`.
   - **Audífonos (monitoreo)**: opcionalmente elige tus audífonos y activa `Monitor ON` para escucharte en vivo.
   - Pulsa **Iniciar Motor**.
3. En **Discord / OBS / tu juego**, selecciona `CABLE Output (VB-Audio Virtual Cable)` como dispositivo de entrada (micrófono).

## Cadena DSP en tiempo real

Todo el procesamiento corre en un hilo dedicado de audio usando `cpal` (WASAPI) + `ringbuf` (SPSC lock-free) + parámetros `AtomicF32` (sin `Mutex` ni asignaciones en heap durante el procesamiento):

```
Micrófono → Ganancia → Gate & Compresor → Pitch + Formantes (Signalsmith Stretch)
          → Filtros / EQ Biquad → Ring Modulator → Bitcrusher & WaveShaper
          → Delay & Reverb → Dry/Wet → Ganancia Salida → Limitador (-0.5 dBFS)
```

- **1 · Dinámica**: Noise Gate con histéresis de 3 dB (elimina teclado/ventiladores) y compresor feed-forward.
- **2 · Pitch + Formantes**: Signalsmith Stretch (MIT, C++17) con dos modos (*Baja latencia* y *Alta calidad*). Si está apagado o ambos están en `0.0 st`, se salta automáticamente con **0 ms** de latencia extra.
- **3 · Filtros & EQ**: Paso alto (HPF), paso bajo (LPF) y EQ de 3 bandas RBJ.
- **4 · Modulación & Distorsión**: Ring Modulator (robot/alien), Bitcrusher (bits/downsample) y WaveShaper asimétrico.
- **5 · Espacio & Master**: Delay interpolado con lowpass en feedback, reverb estilo Freeverb-lite, mezcla Dry/Wet y ganancias de entrada/salida.

## Presets incluidos

*Limpio (Estudio)* · *Monstruo / Grave* · *Voz Femenina* · *Robot / Dalek* · *Radio / Walkie* · *Megáfono / Demonio* · *Cueva / Estadio* · *Casco Espacial* · *Ardilla*.

> Doble clic en cualquier slider lo regresa a su valor por defecto.
