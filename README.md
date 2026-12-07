# Transcriptor

Aplicación de escritorio local-first para grabar llamadas y transcribir audio en Windows, con privacidad por diseño y procesamiento local.

## Nueva etapa: Rust + egui

El repositorio está en proceso de reinicio de implementación para migrar a una aplicación nativa escrita en Rust, usando **egui + eframe**. No se utilizará WebView, Electron ni frontend web embebido.

La implementación anterior en .NET/Avalonia se ha retirado de esta rama de migración. Se conservan las especificaciones funcionales, casos de uso, flujos, requisitos de seguridad y documentación para guiar la nueva implementación.

**Estado actual:** Fase 1 iniciada. Ya existe un workspace Rust con una ventana nativa eframe/egui y un primer shell visual navegable. La validación de compilación queda delegada al CI de Windows.

## Documentos principales

- [Especificación de migración Rust + egui](docs/MIGRACION-RUST-EGUI.md)
- [Requisitos](docs/especificacion/01-requisitos.md)
- [Casos de uso](docs/especificacion/02-casos-de-uso.md)
- [Flujos y estados](docs/especificacion/03-flujos-y-estados.md)
- [UX/UI de referencia](docs/especificacion/04-ux-ui-spectrum.md)
- [Componentes de referencia](docs/especificacion/spectrum2-componentes.md)
- [Trazabilidad](docs/especificacion/trazabilidad.md)
- [Seguridad](docs/SECURITY.md)
- [Validación de hardware](docs/HARDWARE-VALIDATION.md)
- [Arquitectura anterior — referencia histórica](docs/ARCHITECTURE.md)
- [Historial de cambios](CHANGELOG.md)

## Principios del producto

- Captura independiente de micrófono y audio del sistema.
- Transcripción local mediante whisper.cpp.
- Sin subida de audio a servicios en la nube.
- Cifrado autenticado de sesiones y protección de claves con DPAPI en Windows.
- Compatibilidad y recuperación de sesiones existentes.
- Consentimiento antes de grabar y controles explícitos de retención.

## Primer prototipo

El prototipo ejecutable está en `crates/transcriptor-app` y la interfaz en `crates/transcriptor-ui`. Para ejecutarlo con Rust estable:

```powershell
cargo run -p transcriptor-app
```

El primer shell incluye navegación entre Estudio, Biblioteca, Transcripciones, Ajustes y Registro. Las vistas que todavía no tienen motor muestran estados vacíos explícitos; no se simula captura ni transcripción real.

## Stack objetivo

- Rust estable
- egui + eframe
- APIs nativas de Windows para WASAPI, DPAPI y ACL NTFS
- whisper.cpp local

Las decisiones y fases están detalladas en [docs/MIGRACION-RUST-EGUI.md](docs/MIGRACION-RUST-EGUI.md).

## Licencia

Apache-2.0. Consulta [LICENSE](LICENSE).
