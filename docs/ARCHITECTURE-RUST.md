# Arquitectura Rust + egui

## Estado

Arquitectura objetivo de la migración. La coordinación dual está integrada en main. Los adaptadores CPAL/WASAPI conservan timestamps QPC en unidades de 100 ns y el coordinador ofrece una línea temporal compartida; todavía no existe persistencia cifrada integrada ni validación temporal en hardware.

## Workspace

```text
crates/
  transcriptor-app/   # composición y arranque eframe
  transcriptor-ui/    # vistas y tema egui
  transcriptor-core/  # estados de sesión y coordinación
  transcriptor-audio/ # inventario, CPAL y WASAPI
```

## Responsabilidades

### transcriptor-app

Punto de entrada y composition root. Construye la aplicación e inicializa la UI. No debe contener reglas de dominio ni callbacks de audio.

### transcriptor-ui

Presentación egui/eframe. Renderiza estados y envía intenciones al núcleo. No debe bloquear el hilo de renderizado ni acceder directamente a dispositivos, archivos de sesión o procesos de transcripción.

### transcriptor-core

Dominio independiente de la UI. Define las pistas `Microphone` y `SystemAudio`, los estados `Ready`, `Recording`, `Paused`, `Complete` e `Incomplete`, el reloj monotónico de sesión y el coordinador de captura.

### transcriptor-audio

Inventario de dispositivos y adaptadores:
- CPAL para captura de micrófono.
- WASAPI loopback para captura de audio del endpoint de salida predeterminado en Windows.
- Canales acotados para entregar bloques PCM sin bloquear callbacks/hilos de captura.
- Métricas de backpressure y errores de ejecución.

Los objetos COM/WASAPI deben permanecer en el hilo dedicado que los crea y destruye.

## Coordinación dual

El coordinador integrado mediante el PR #73 sigue estas reglas:
1. Crea colas independientes para micrófono y audio del sistema.
2. Inicia CPAL; si WASAPI no inicia, libera CPAL y no devuelve una sesión activa.
3. Mantiene separados los receptores para no inferir identidad de pista por orden de llegada.
4. Comprueba errores runtime de ambos adaptadores.
5. Si una pista falla, marca la sesión como incompleta y detiene ambas capturas.
6. Detiene los adaptadores antes de marcar una sesión sana como completa.

El coordinador todavía no escribe los bloques a almacenamiento ni implementa pausa/reanudación de los dispositivos. En Windows, CPAL y WASAPI loopback entregan timestamps en el mismo dominio QPC/100 ns. SharedQpcTimeline establece el origen común cuando observa el primer bloque de ambas pistas y permite mapear los timestamps a tiempo transcurrido. TrackClockMapper queda disponible para fuentes que sí requieran calibración de relojes independientes. La sincronización real y el drift deben validarse con hardware.

## Flujo objetivo

```text
egui
  -> comandos de aplicación
    -> transcriptor-core
      -> CaptureCoordinator
        -> CPAL microphone -> bounded queue -> microphone consumer
        -> WASAPI loopback -> bounded queue -> system-audio consumer
          -> encrypted track writers (pendiente)
            -> session library (pendiente)
              -> local Whisper.cpp (pendiente)
```

## Límites de seguridad

- No habilitar la acción de grabación hasta integrar consumidores, persistencia cifrada, sincronización validada y cierre recuperable.
- No almacenar audio de sesiones en claro.
- No bloquear callbacks ni el hilo de UI.
- Un fallo de una pista invalida la sesión completa.
- Las sesiones incompletas no deben transcribirse como completas.
- No afirmar validación de hardware basándose únicamente en CI.

## Validación

La CI ejecuta Clippy, `cargo check` y `cargo test` en Windows. La validación manual de CPAL/WASAPI, la sincronización, persistencia, recuperación y rendimiento permanece pendiente. Ver [HARDWARE-VALIDATION.md](HARDWARE-VALIDATION.md).
