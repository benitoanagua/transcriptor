# Transcriptor

Aplicación de escritorio **local-first para Windows**, migrada a Rust con una interfaz nativa egui/eframe. El objetivo es capturar micrófono y audio del sistema en pistas separadas, proteger las sesiones localmente y transcribirlas con Whisper.cpp sin enviar audio a servicios remotos.

> **Estado de desarrollo:** migración activa. El shell egui, el dominio de sesiones y los adaptadores iniciales CPAL/WASAPI están en el repositorio. La coordinación de ambas capturas se está incorporando en el [PR #73](https://github.com/benitoanagua/transcriptor/pull/73). La persistencia cifrada, la sincronización temporal validada y la integración de la grabación en la UI todavía no están terminadas. El botón de grabación permanece deshabilitado.

## Workspace

- `transcriptor-app`: composición y arranque de la aplicación.
- `transcriptor-ui`: interfaz nativa egui/eframe.
- `transcriptor-core`: ciclo de vida y reglas de sesión.
- `transcriptor-audio`: inventario y adaptadores de captura CPAL/WASAPI.

No se mantienen implementaciones paralelas de Avalonia/.NET dentro del workspace Rust.

## Ejecutar

Con Rust estable y toolchain de Windows:

```powershell
cargo run -p transcriptor-app
```

## Validar

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace
cargo test --workspace
```

La CI ejecuta Clippy, check y tests en Windows. Esto comprueba compilación y pruebas automatizadas; no sustituye la validación con micrófono y endpoint WASAPI físicos.

## Documentación

- [Plan de migración y fases](docs/MIGRACION-RUST-EGUI.md)
- [Arquitectura Rust actual](docs/ARCHITECTURE-RUST.md)
- [Requisitos](docs/especificacion/01-requisitos.md)
- [Casos de uso](docs/especificacion/02-casos-de-uso.md)
- [Flujos y estados](docs/especificacion/03-flujos-y-estados.md)
- [UX/UI de referencia](docs/especificacion/04-ux-ui-spectrum.md)
- [Trazabilidad](docs/especificacion/trazabilidad.md)
- [Seguridad y estado real de implementación](docs/SECURITY.md)
- [Validación de hardware pendiente](docs/HARDWARE-VALIDATION.md)
- [Contribuir](CONTRIBUTING.md)
- [Historial de cambios](CHANGELOG.md)

La documentación de la implementación anterior se conserva únicamente como referencia histórica; no describe el runtime ni los comandos de desarrollo actuales.

## Principios

- Captura independiente de micrófono y audio del sistema.
- Procesamiento y transcripción locales.
- No habilitar la grabación si la coordinación de pistas falla.
- No presentar sesiones parciales como completas.
- No persistir audio sin el diseño de almacenamiento cifrado aprobado.
- No afirmar compatibilidad ni rendimiento sin pruebas reproducibles.

## Licencia

Apache-2.0. Consulta [LICENSE](LICENSE).
