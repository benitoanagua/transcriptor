# Avisos de terceros — implementación heredada

> **Archivo histórico.** Este documento contiene avisos de dependencias de la implementación anterior en .NET/Avalonia. No es el inventario de dependencias de la aplicación Rust y no debe adjuntarse como inventario de una release nueva.

La migración Rust utiliza dependencias declaradas en los manifiestos `Cargo.toml` del workspace. Antes de publicar una release se debe generar y revisar un inventario de licencias y avisos para el conjunto exacto de dependencias resueltas, incluidas las transitivas.

No se debe asumir que los avisos de NAudio, Avalonia, .NET, Material Symbols o las fuentes de la UI heredada describen el binario Rust actual.

## Condición para release

- Generar inventario reproducible a partir de Cargo.lock.
- Revisar licencias directas y transitivas.
- Incluir los avisos exigidos por cada licencia.
- Registrar las versiones exactas de binarios externos y modelos Whisper.cpp distribuidos o recomendados.
- No publicar el paquete hasta completar esta revisión.

Los textos históricos se conservan en el historial Git; este archivo queda deliberadamente reducido para evitar presentar avisos obsoletos como vigentes.
