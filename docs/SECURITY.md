# Seguridad y privacidad

## Estado actual

Transcriptor está en migración a Rust + egui. El diseño de seguridad de la implementación anterior se conserva como requisito, pero **no debe confundirse con capacidades ya disponibles en la nueva implementación**.

Implementado en la base Rust:
- Captura de micrófono CPAL y adaptador inicial WASAPI loopback.
- Canales de audio acotados y no bloqueantes.
- Contadores de paquetes descartados y desconexiones.
- Modelo de sesión que distingue sesiones completas e incompletas.
- Coordinador de captura dual en el PR #73: si una pista falla, detiene ambas.

Todavía no implementado ni validado en la nueva base:
- Persistencia de audio cifrada.
- Protección de claves con DPAPI.
- ACL NTFS para carpetas de sesión y temporales.
- Recuperación/migración de sesiones heredadas.
- Sincronización temporal medida entre CPAL y WASAPI.
- Integración completa con la UI y validación en hardware físico.

Por estas razones, la UI mantiene deshabilitado el inicio de grabación. No se deben guardar grabaciones reales con esta versión de desarrollo.

## Requisitos no negociables

- No escribir nuevas grabaciones en WAV u otros formatos sin cifrar.
- El cifrado debe autenticar tanto el contenido como sus metadatos y detectar truncamiento.
- Las claves de datos deben ser aleatorias y protegidas mediante DPAPI CurrentUser en Windows.
- Los temporales en claro solo se permitirán cuando sean imprescindibles para interoperabilidad; deben vivir en una carpeta protegida y limpiarse en todos los caminos recuperables.
- Un fallo de captura o escritura en cualquiera de las pistas debe detener ambas y dejar la sesión incompleta.
- Las sesiones incompletas no deben procesarse como grabaciones válidas.
- Las operaciones sobre sesiones deben rechazar rutas inseguras, enlaces y puntos de reanálisis cuando corresponda.
- No ejecutar comandos mediante shell para invocar Whisper.cpp.
- No enviar audio, transcripciones ni metadatos sensibles a servicios remotos.

## Límites

El cifrado local no protege frente a malware ejecutado con la identidad del usuario, administradores locales, SYSTEM, acceso físico comprometido, copias externas desprotegidas ni exposición de datos en memoria mientras la sesión está desbloqueada.

El borrado normal de archivos no equivale a borrado seguro o forense. Una interrupción del sistema puede dejar temporales en claro; el diseño debe reducir ese riesgo y documentar el límite.

## Uso responsable

Antes de grabar, informa a las personas involucradas y confirma que tienes autorización. Define plazos de conservación, protege las copias de seguridad y elimina sesiones cuando ya no sean necesarias. Las obligaciones legales dependen de la jurisdicción y del contexto de uso.

Para reportar vulnerabilidades, utiliza GitHub Private Vulnerability Reporting en la pestaña Security del repositorio.
