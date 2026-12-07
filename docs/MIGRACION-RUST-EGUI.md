# Migración de Transcriptor a Rust + egui

**Estado:** migración activa; captura dual coordinada y línea temporal QPC compartida integradas en `main` (PR #73 y #74). El almacenamiento cifrado v2 está en desarrollo en el PR #75.  
**Objetivo de plataforma:** Windows 11 x64.  
**Interfaz objetivo:** egui con eframe.  
**Principio rector:** aplicación de escritorio nativa, local-first y sin WebView.

## Estado de implementación (7 de diciembre de 2026)

- Integrado en `main`: captura CPAL + WASAPI coordinada, colas acotadas, parada conjunta ante fallos y estado de sesión incompleta.
- Integrado en `main`: timestamps CPAL/WASAPI en dominio QPC compartido y mapeo temporal entre pistas. PR #74 pasó Clippy, compilación y tests antes de fusionarse.
- En PR #75: crate `transcriptor-storage` con AES-256-GCM por chunks PCM de hasta 64 KiB, formato de muestra/frecuencia/canales en cabecera autenticada, timestamp QPC por chunk, identidad de sesión/pista autenticada en AAD, marcador final autenticado, protección DPAPI CurrentUser, sobre de clave versionado, writer atómico por pista, recuperación de prefijos autenticados y marcador de sesión incompleta para ambas pistas.
- Pendiente: validar el PR #75 en CI del HEAD actual, ACL NTFS, rechazo robusto de reparse points, sincronización durable del directorio, integración con biblioteca/UI y pruebas con hardware real.
- La grabación sigue deshabilitada hasta completar las garantías de seguridad y la validación de hardware.

Detalle del contenedor: [ENCRYPTED-CONTAINER-V2.md](ENCRYPTED-CONTAINER-V2.md).

## 1. Objetivo

Reiniciar la implementación de Transcriptor en Rust y conservar los requisitos funcionales, flujos, decisiones de seguridad y criterios de aceptación documentados en docs/especificacion/.

La migración no debe degradar la privacidad, integridad ni recuperación de sesiones existentes. La prioridad es obtener una aplicación nativa ligera, medirla y mantener una arquitectura modular.

## 2. Stack objetivo

| Área | Tecnología / decisión |
|---|---|
| Lenguaje | Rust estable |
| GUI | egui |
| Aplicación de escritorio | eframe |
| Renderizado | eframe con backend Glow/OpenGL (`glow`) para la primera iteración |
| Audio Windows | CPAL para micrófono; crate `wasapi` como adaptador de loopback WASAPI |
| Transcripción | whisper.cpp como proceso local inicialmente |
| Criptografía | AES-256-GCM mediante crate auditado |
| Protección de claves | Windows DPAPI (CurrentUser) |
| Permisos de archivos | ACL NTFS mediante APIs de Windows |
| Configuración | TOML o JSON versionado |
| Logging | tracing |
| Pruebas | cargo test; pruebas de integración en Windows real |
| Distribución | ejecutable Windows x64 y paquete autocontenido cuando sea viable |

No asumir que cpal resuelve por sí solo la captura loopback de WASAPI. La captura de micrófono y sistema debe verificarse con dispositivos reales y sincronización medida.

## 3. Principios arquitectónicos

- Separar interfaz, casos de uso, dominio y adaptadores de plataforma.
- La UI no debe ejecutar trabajo pesado ni bloquear el hilo de renderizado.
- Comunicar procesos mediante comandos, eventos y canales acotados.
- Mantener captura, cifrado y escritura en pistas independientes.
- En Windows, mantener inicialización COM, interfaces WASAPI y su destrucción dentro de un hilo de captura dedicado; no transferir interfaces COM al hilo de UI.
- Configurar loopback sobre un endpoint de salida en modo compartido (`AUDCLNT_STREAMFLAGS_LOOPBACK`); no tratarlo como un dispositivo de entrada físico ni inferir su disponibilidad a partir del inventario de micrófonos.
- No guardar audio temporal en claro salvo los pasos estrictamente necesarios para interoperar con Whisper; proteger directorios y limpiar temporales en todos los caminos de salida.
- No iniciar transcripción de sesiones incompletas.
- Toda operación destructiva requiere confirmación explícita.
- Usar leases o exclusión equivalente para coordinar reproducción, transcripción, migración y eliminación.
- No introducir telemetría ni servicios remotos de audio.

## 4. Estructura de crates prevista

    Cargo.toml
    crates/
      transcriptor-app/       # composición y ciclo de vida
      transcriptor-ui/        # egui: shell, vistas, componentes y tema
      transcriptor-core/      # dominio y casos de uso
      transcriptor-audio/     # contratos de captura y reproducción
      transcriptor-windows/   # WASAPI, loopback, DPAPI y ACL NTFS
      transcriptor-crypto/    # formato .trn, AES-GCM e integridad
      transcriptor-whisper/   # ejecución y cancelación de whisper.cpp
      transcriptor-library/  # sesiones, búsqueda, retención y leases
    tests/
    docs/

La estructura es una propuesta inicial. No crear crates vacíos por anticipado: introducirlos cuando exista una primera responsabilidad comprobable.

## 5. Compatibilidad y datos

El formato de sesión existente es un contrato de compatibilidad, no un detalle de implementación.

Antes de modificar o reemplazar el formato:

1. Documentar completamente las variantes v1 y v2 del contenedor .trn.
2. Crear fixtures de referencia a partir de archivos de prueba no sensibles.
3. Implementar lector Rust compatible y pruebas de ida y vuelta.
4. Verificar autenticación, detección de truncamiento, manipulación y errores de clave.
5. Mantener los archivos originales ante cualquier fallo de migración.
6. No eliminar ni reescribir grabaciones reales durante el desarrollo.

La nueva aplicación debe reconocer las carpetas y nombres de sesión actuales, las dos pistas (yo y cliente) y los derivados SRT/TXT cifrados.

## 6. Requisitos de seguridad que no se negocian

- AES-256-GCM con nonce único por operación/bloque según el formato especificado.
- Claves aleatorias por contenedor protegidas por DPAPI CurrentUser en Windows.
- Verificación de autenticidad antes de publicar resultados descifrados.
- ACL NTFS restrictivas en carpetas de sesión y temporales.
- Rechazar rutas que atraviesen enlaces o puntos de reanálisis cuando corresponda.
- Limpiar temporales incluso ante cancelación, excepción o cierre inesperado recuperable.
- No aceptar sesiones incompletas como fuente válida para transcripción.
- No ejecutar comandos mediante shell; invocar whisper.cpp con argumentos separados.
- Limitar y validar rutas, tamaños y nombres provenientes del sistema de archivos.
- Documentar claramente los límites del borrado ordinario: no equivale a borrado forense.

## 7. UX objetivo

La nueva UI debe ser compacta y centrada en el trabajo:

- Navegación persistente: Estudio, Biblioteca, Transcripciones, Ajustes y Registro.
- Estudio: estado de captura, micrófono, audio del sistema, niveles, temporizador y transporte.
- Biblioteca: lista filtrable de sesiones y panel de detalle.
- Transcripciones: visor sincronizado con marcas de tiempo, búsqueda y exportación.
- Ajustes: dispositivos, rutas, Whisper, seguridad y retención.
- Registro: eventos operativos legibles, sin filtrar secretos ni contenido privado.

Usar tema oscuro coherente, jerarquía tipográfica clara, espaciado compacto, estados accesibles y escalado correcto. La especificación Spectrum anterior se conserva como referencia histórica de requisitos visuales; no obliga a reproducir componentes Avalonia.

## 8. Rendimiento: línea base y objetivos

No declarar la migración “más ligera” sin mediciones comparables.

Registrar para la versión anterior y cada prototipo:

- RAM en reposo después del arranque estable.
- RAM durante captura dual y reproducción.
- CPU en reposo y durante captura.
- Tiempo desde lanzamiento hasta UI interactiva.
- Tamaño comprimido del paquete y tamaño instalado.
- Latencia y estabilidad de actualización de medidores.

Comparar en el mismo equipo, resolución, dispositivos, configuración y duración de prueba. Publicar método y resultados.

## 9. Plan de trabajo y puertas de aceptación

### Fase 0 — Contratos
- Consolidar requisitos, flujos, formato .trn y modelo de amenazas.
- Crear fixtures y casos de prueba de compatibilidad.
- Establecer línea base de rendimiento de la versión anterior.

**Aceptación:** contratos documentados y pruebas de referencia reproducibles.

### Fase 1 — Shell nativo
- [x] Crear workspace Cargo mínimo.
- [x] Arrancar ventana eframe/egui.
- [x] Implementar navegación, tema, layout adaptable y estados vacíos.
- [x] Añadir CI con Clippy, cargo check y cargo test.
- [x] Confirmar CI verde en GitHub Actions para la rama de migración.
- [ ] Medir tamaño del binario y RAM inicial en un equipo Windows.
- [ ] Validar ejecución y fluidez en Windows real.

**Estado:** gates automatizados verdes; validación y mediciones en hardware pendientes. No declarar la fase cerrada hasta completar esas comprobaciones.

### Fase 2 — Dominio de sesión, biblioteca y transcripciones
- [x] Crear `transcriptor-core` como crate de dominio independiente.
- [x] Implementar estados `Ready/Recording/Paused/Complete/Incomplete`.
- [x] Implementar start/pause/resume/stop y fallo de cualquiera de las dos pistas.
- [x] Medir duración activa con una línea temporal monotónica compartida; el tiempo pausado no cuenta.
- [x] Añadir pruebas deterministas de transiciones, pausas, fallos y regresión del reloj.
- [x] Añadir coordinador de captura dual para iniciar CPAL y WASAPI como una unidad y detener ambas pistas ante un fallo (PR #73; pendiente de CI y merge).
- [x] Implementar en el núcleo un mapeador calibrado de reloj por pista, con offset, estimación de drift y validación de anclas monotónicas.
- [ ] Conectar timestamps reales CPAL/WASAPI al mapeador y validar la correlación entre pistas en hardware.
- [ ] Lectura segura de sesiones, búsqueda, detalle, visor SRT/TXT y exportación.
- [ ] Leases y cancelación.

**Estado:** el núcleo de dominio está implementado y probado de forma unitaria. El coordinador de captura dual está integrado en `main`. CPAL/WASAPI ya emiten timestamps QPC en unidades de 100 ns compatibles en Windows; el mapeador calibrado existe en el núcleo. Falta transportar estos timestamps a la capa de sesión y validar sincronización/drift en hardware; la grabación sigue deshabilitada.

**Aceptación:** fixtures y pruebas de integración; no se altera ningún archivo fuente.

### Fase 3 — Criptografía y compatibilidad
- [x] Primitiva AES-256-GCM por chunks con autenticación de cabecera y registros (PR #75, en desarrollo).
- [x] Protección DPAPI CurrentUser y sobre de clave versionado (PR #75, pendiente de validación final).
- [ ] ACL NTFS y rechazo de reparse points.
- [ ] Integrar recuperación y migración controlada de sesiones antiguas.

**Aceptación:** pruebas de manipulación, recuperación y compatibilidad en Windows.

### Fase 4 — Audio
- [x] Crear crate `transcriptor-audio` y enumerar dispositivos de entrada/salida mediante CPAL.
- [x] Implementar API de captura de micrófono con stream CPAL, conversión a muestras `f32` y canal acotado no bloqueante.
- [x] Implementar primera versión del adaptador loopback con `wasapi` en un hilo dedicado, endpoint de salida y modo compartido.
- [x] Drenar paquetes a un canal acotado sin bloquear el hilo de captura; conservar timestamp WASAPI y convertir PCM float32/int16/int32 a f32.
- [x] Confirmar compilación Clippy/check/test en CI Windows para esta implementación; el run `47768843277` terminó verde en Windows.
- [x] Contabilizar paquetes descartados por backpressure y envíos a canales desconectados; exponer snapshots de métricas en ambos adaptadores.
- [x] Exponer errores de ejecución de CPAL y WASAPI para que el coordinador pueda reaccionar.
- [x] Añadir coordinador que inicia ambas pistas, mantiene colas separadas y detiene ambas cuando falla una (PR #73).
- [ ] Validar captura real, continuidad, formato y parada en hardware Windows.
- [ ] Integrar el ciclo de vida de dominio con start/stop y drenaje de audio fuera del hilo de renderizado.
- [x] Implementar el primitivo de calibración/transformación de reloj por pista en el núcleo.
- [x] Obtener timestamps de captura CPAL en QPC/100 ns y conservar los timestamps WASAPI en las mismas unidades en Windows.
- [ ] Integrar los timestamps en la línea temporal de sesión y validar correlación entre pistas y drift en hardware.
- [ ] Implementar escritura cifrada independiente, niveles y reproducción.
- [ ] Validar en hardware Windows real, incluidas desconexiones, errores y cierre.

**Estado:** inventario, captura de micrófono CPAL, loopback WASAPI, métricas de backpressure, exposición de errores y coordinador dual están implementados en la rama de trabajo. El coordinador dual ya está integrado en `main`. CPAL y WASAPI conservan timestamps QPC en unidades de 100 ns compatibles en Windows; SharedQpcTimeline conecta esos timestamps con una línea temporal común en el coordinador. CI valida compilación y pruebas automatizadas, no funcionamiento con hardware físico. Siguen pendientes la validación de offset/drift en hardware, pausa/reanudación coordinada, consumidores de audio, persistencia cifrada e integración UI. La captura todavía no habilita el botón de grabación.

### Fase 5 — Whisper y release
- Ejecución local, progreso y cancelación.
- Recuperación de trabajos interrumpidos.
- CI Windows, empaquetado, inventario de dependencias y documentación de release.

**Aceptación:** suite completa verde y validación funcional documentada.

## 10. Fuera de alcance inicial

- WebAssembly o versión web.
- Sincronización en nube.
- Cuenta de usuario o telemetría.
- Edición avanzada de audio.
- Mezcla multipista avanzada.
- Reescritura del motor whisper.cpp.

## 11. Referencias

- egui: https://github.com/emilk/egui
- eframe: https://docs.rs/eframe/
- Rust: https://www.rust-lang.org/
- whisper.cpp: https://github.com/ggml-org/whisper.cpp
- Windows WASAPI: https://learn.microsoft.com/windows/win32/coreaudio/wasapi
- Windows DPAPI: https://learn.microsoft.com/windows/win32/api/dpapi/

## 12. Documentos funcionales conservados

- docs/especificacion/01-requisitos.md
- docs/especificacion/02-casos-de-uso.md
- docs/especificacion/03-flujos-y-estados.md
- docs/especificacion/04-ux-ui-spectrum.md
- docs/especificacion/spectrum2-componentes.md
- docs/especificacion/trazabilidad.md
- docs/SECURITY.md
- docs/HARDWARE-VALIDATION.md

Cuando exista una contradicción, los requisitos funcionales y de seguridad deben revisarse explícitamente; no descartar silenciosamente un requisito durante la migración.
