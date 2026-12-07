# Contribuir

El proyecto está migrando a Rust + egui. Las contribuciones nuevas deben dirigirse al workspace Cargo; no reintroducir proyectos .NET/Avalonia ni tooling de la implementación retirada.

## Requisitos

- Rust estable.
- Toolchain de Windows para validar CPAL y WASAPI.
- Git.

## Flujo local

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace
cargo test --workspace
cargo run -p transcriptor-app
```

La CI de GitHub Actions ejecuta Clippy, check y tests en Windows. Los cambios en captura requieren además validación manual en Windows con dispositivos reales; un CI verde no demuestra funcionamiento de hardware.

## Estructura

- `crates/transcriptor-app`: punto de entrada y composición.
- `crates/transcriptor-ui`: interfaz egui.
- `crates/transcriptor-core`: dominio y coordinación de sesiones.
- `crates/transcriptor-audio`: captura y dispositivos.

Mantén las dependencias dirigidas hacia el dominio: la UI no debe contener lógica de captura, persistencia ni transcripción. Evita crates vacíos o abstracciones sin un consumidor real.

## Reglas de seguridad

- No añadas grabaciones, transcripciones, archivos `.trn`, WAV de sesiones ni datos personales al repositorio.
- No escribas audio temporal en claro como parte de la captura.
- No habilites controles de grabación hasta que ambas pistas puedan iniciarse, detenerse y fallar como una sola sesión.
- Ante un fallo de una pista, la sesión completa debe quedar marcada como incompleta y la otra captura debe detenerse.
- No afirmes que la captura funciona en hardware real sin evidencia manual documentada.
- No añadas secretos, claves, tokens ni rutas locales específicas.
- Mantén los canales de audio acotados y los callbacks de audio no bloqueantes.

## Pull requests

Describe el alcance, las decisiones de seguridad, las pruebas ejecutadas y lo que permanece pendiente. No mezcles limpieza masiva con cambios funcionales sin justificar cada eliminación.
