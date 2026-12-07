# Changelog

Los cambios relevantes de la migración Rust + egui se documentan aquí. El historial detallado de la implementación anterior se conserva en el historial Git.

## [Unreleased]

### Añadido
- Workspace Rust con crates de aplicación, UI, dominio y audio.
- Shell nativo egui/eframe con navegación, tema oscuro y estados iniciales.
- Modelo de ciclo de vida de sesión con estados Ready, Recording, Paused, Complete e Incomplete.
- Adaptador inicial de captura de micrófono mediante CPAL y loopback de audio del sistema mediante WASAPI.
- Coordinador de captura dual en desarrollo: inicio atómico, colas separadas y cierre de ambas pistas ante errores.

### Seguridad y limitaciones
- El botón de grabación continúa deshabilitado.
- La persistencia cifrada, la sincronización temporal de ambas fuentes y la validación física de dispositivos siguen pendientes.
- CI verde no equivale a validación de captura en hardware real.
