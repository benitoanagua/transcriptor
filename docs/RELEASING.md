# Publicación

## Estado

Todavía no existe un flujo de release para la nueva aplicación Rust. No crear etiquetas ni publicar binarios hasta completar las puertas de aceptación.

## Puertas obligatorias

1. CI verde para el commit exacto que se publicará: Clippy, `cargo check` y `cargo test` en Windows.
2. Validación manual de CPAL y WASAPI en Windows real, incluida desconexión de cada pista.
3. Correlación temporal de pistas documentada y probada.
4. Persistencia cifrada, protección de claves y recuperación verificadas.
5. Integración UI completa; ninguna acción de grabación debe quedar habilitada si las garantías anteriores no están presentes.
6. Inventario de licencias y avisos generado desde el conjunto exacto de dependencias resueltas.
7. Medición reproducible de tamaño, arranque, RAM y CPU.
8. Paquete inspeccionado, checksum generado y smoke test ejecutado.

## Paquete objetivo

El objetivo es un ejecutable Windows x64 con dependencias y avisos de terceros identificados. La forma final de distribución (ZIP o instalador) se decidirá cuando exista un proceso de build reproducible.

Whisper.cpp y los modelos deben tener versiones, procedencia y licencias documentadas; no se deben incluir silenciosamente en el paquete.

## Publicación

Cuando todas las puertas estén implementadas, añadir un workflow de release que compile desde una etiqueta versionada, ejecute las pruebas, genere el paquete, calcule SHA-256 y publique los artefactos. Hasta entonces, las ramas y PR son artefactos de desarrollo, no releases.
