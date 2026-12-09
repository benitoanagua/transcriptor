# Seguridad y privacidad

## Estado actual

Transcriptor está en migración a Rust + egui. El diseño de seguridad de la implementación anterior se conserva como requisito, pero **no debe confundirse con capacidades ya disponibles en la nueva implementación**.

Implementado en la base Rust:
- Captura de micrófono CPAL y adaptador inicial WASAPI loopback.
- Canales de audio acotados y no bloqueantes.
- Contadores de paquetes descartados y desconexiones.
- Modelo de sesión que distingue sesiones completas e incompletas.
- Coordinador de captura dual integrado en `main` (PR #73): si una pista falla, detiene ambas.
- Línea temporal QPC compartida CPAL/WASAPI integrada en `main` (PR #74), con timestamps en unidades de 100 ns y mapeo a origen común.

En desarrollo en el PR #75 (todavía no fusionado; la grabación sigue deshabilitada):
- Contenedor AES-256-GCM por chunks PCM de hasta 64 KiB, con cabecera y metadatos autenticados.
- Timestamp QPC por chunk, además de formato PCM, frecuencia, canales, UUID de sesión e identidad de pista.
- Protección DPAPI CurrentUser y sobres versionados `yo.key` / `cliente.key`.
- Publicación atómica de pistas, marcador `.recording-incomplete` y recuperación de prefijos cifrados autenticados.

Implementado parcialmente en el PR #75:
- Creación Windows de carpetas de sesión nuevas con DACL protegida (control total para propietario y LocalSystem), protegida de la herencia del padre y heredable por archivos/subdirectorios.
- Rechazo de volúmenes que no sean NTFS y comprobación previa de puntos de reanálisis en los componentes padre.

Todavía no implementado ni validado:
- Operaciones relativas a handles para cerrar la carrera entre comprobación y uso, y evitar sustitución concurrente de ancestros/reparse points.
- Verificación de ACL restrictivas al abrir carpetas existentes o sesiones recuperadas.
- Sincronización durable del directorio y recuperación transaccional completa tras cortes de energía.
- Migración/lectura de sesiones heredadas y leases de biblioteca.
- Integración completa con la UI y validación en hardware físico.

Por estas razones, la UI mantiene deshabilitado el inicio de grabación. No se deben guardar grabaciones reales con esta versión de desarrollo, aunque el PR #75 pase CI: las pruebas automatizadas no sustituyen la validación de ACL, recuperación, perfil DPAPI y hardware real.

## Auditoría del directorio privado y criterio de cierre

La carpeta privada creada por `PrivateSessionDirectory::create` aplica una DACL protegida, pero el objeto Rust conserva actualmente una ruta (`PathBuf`), no una capacidad respaldada por un handle. Por tanto, no se debe interpretar que el directorio queda fijado contra renombrados o sustituciones después de crearlo.

En el flujo actual de `DualTrackWriter::create_protected`, estas operaciones siguen resolviendo nombres mediante rutas:
- creación del marcador `.recording-incomplete`;
- creación de temporales y publicación de `yo.trn` / `cliente.trn`;
- publicación de los sobres `yo.key` / `cliente.key`;
- eliminación del marcador al completar las dos pistas.

La comprobación previa de ancestros y reparse points es útil como defensa adicional, pero no cierra la ventana TOCTOU entre validar y abrir/crear. Tampoco basta con abrir y retener un handle del directorio si las operaciones posteriores vuelven a utilizar rutas absolutas.

### Contrato requerido para la implementación handle-relative

No se debe habilitar grabación hasta que el almacenamiento cumpla todos estos puntos:

1. Abrir el volumen y recorrer cada componente desde su raíz mediante handles; cada componente debe abrirse relativo al handle del padre, sin seguir reparse points.
2. Verificar por handle que cada componente es un directorio normal, que pertenece al volumen NTFS esperado y que la carpeta de sesión tiene la DACL protegida requerida.
3. Conservar el handle de la carpeta de sesión durante toda su vida útil. El objeto de sesión debe ser una capacidad no clonable; no debe exponer una ruta que el escritor vuelva a resolver.
4. Crear marcador, sobres de claves y temporales de pistas relativos a ese handle. Publicar, renombrar y eliminar también de forma relativa al mismo directorio fijado.
5. Rechazar enlaces, junctions, mount points, sustituciones de componentes, colisiones de nombres y cualquier fallback a operaciones path-based.
6. Mantener la política de no sobrescritura y la publicación atómica; los errores de cualquier operación deben conservar la sesión como incompleta.

### Pruebas de aceptación Windows

- Sustituir o renombrar un ancestro después de abrir la capacidad no debe redirigir escrituras fuera del directorio fijado.
- Un junction/reparse point introducido en cualquier componente debe provocar rechazo.
- Un destino preexistente nunca debe sobrescribirse.
- Las ACL efectivas del directorio y de los archivos hijos deben corresponder a propietario y LocalSystem, con herencia protegida.
- Las operaciones de escritura, finalización y recuperación deben continuar funcionando si el nombre visible de la carpeta cambia después de abrirla.
- Las pruebas deben ejecutarse en NTFS en Windows; una compilación cruzada o tests en otro sistema no satisfacen este criterio.

Hasta que todo lo anterior esté implementado y probado, `PrivateSessionDirectory` sigue siendo una validación parcial de creación, no una frontera de seguridad completa.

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

### Límite de las garantías documentadas de Windows

La implementación handle-relative debe distinguir entre una primitiva disponible y una garantía de seguridad documentada:

- Microsoft documenta que `NtCreateFile` interpreta `ObjectName` relativo a `RootDirectory` cuando este no es nulo, y describe `RootDirectory` como un handle de directorio obtenido mediante una llamada previa a `NtCreateFile`.
- La página de `NtCreateFile` para user mode enumera `0` y `OBJ_CASE_INSENSITIVE` para `OBJECT_ATTRIBUTES.Attributes`; no enumera `OBJ_DONT_REPARSE`. Aunque la documentación general de `OBJECT_ATTRIBUTES` describe esa bandera, no se debe asumir compatibilidad universal sin delimitar versiones y probarla.
- Una respuesta de Microsoft Q&A del 3 de noviembre de 2026 indica que no encontró un contrato publicado que defina el orden atómico entre una apertura relativa y un rename/reemplazo concurrente. Por tanto, pasar pruebas de estrés no demuestra por sí solo la garantía requerida para producción.

Referencias técnicas:
- [NtCreateFile — Microsoft Learn](https://learn.microsoft.com/windows/win32/api/winternl/nf-winternl-ntcreatefile)
- [Is NtCreateFile with RootDirectory race-safe against concurrent NTFS directory replacement? — Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/6059091/is-ntcreatefile-with-rootdirectory-race-safe-again)

Consecuencia para Transcriptor: no aceptar una implementación que simplemente cambie `PathBuf` por un handle y use `NtCreateFile` con `OBJ_DONT_REPARSE` como prueba suficiente. Antes de cerrar este gate hay que documentar el ancla inicial de confianza, las opciones compatibles por versión, los modos de compartición de los handles y el comportamiento ante rename/reparse concurrentes. Si la garantía de aislamiento requerida no puede sostenerse con contratos públicos y pruebas adversariales en las versiones Windows soportadas, la grabación debe permanecer deshabilitada.
