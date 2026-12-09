# Contenedor cifrado de audio v2

## Estado

El crate `transcriptor-storage` implementa el formato de contenedor autenticado, protección de claves DPAPI CurrentUser en Windows, sobres versionados, publicación atómica por pista, coordinación de dos pistas y recuperación de prefijos cifrados autenticados. En Windows, `PrivateSessionDirectory::create` crea la carpeta de sesión directamente con una DACL protegida que concede control total al propietario y a LocalSystem, con herencia para archivos y subdirectorios; además exige un volumen NTFS y rechaza componentes padre que ya sean puntos de reanálisis durante la comprobación previa. Esta mejora no elimina carreras entre la comprobación y la creación: todavía faltan operaciones relativas a handles para impedir sustituciones concurrentes de ancestros y reparse points. La grabación sigue deshabilitada hasta completar esas garantías, la durabilidad del directorio ante cortes de energía, la integración con `CaptureCoordinator`/biblioteca/UI y la validación en hardware Windows real.

## Formato binario

Todos los enteros de los registros se serializan little-endian, salvo el contador incluido en el nonce, que se serializa big-endian.

### Cabecera fija (41 bytes)

| Offset | Tamaño | Campo |
|---:|---:|---|
| 0 | 8 | Magic ASCII `TRNCRYP2` |
| 8 | 1 | Versión: 2 |
| 9 | 8 | Prefijo aleatorio de nonce por archivo |
| 17 | 16 | UUID de sesión |
| 33 | 1 | Pista: 1 = micrófono (`yo`), 2 = audio del sistema (`cliente`) |
| 34 | 4 | Frecuencia de muestreo (Hz), little-endian |
| 38 | 2 | Número de canales, little-endian |
| 40 | 1 | Formato PCM: 1 = F32, 2 = I16, 3 = U16 |

### Registros

Cada registro comienza con una cabecera de 17 bytes:

| Tamaño | Campo |
|---:|---|
| 1 | Tipo: 1 = bloque de audio, 2 = final autenticado |
| 4 | Secuencia consecutiva, little-endian |
| 8 | Timestamp de captura QPC en unidades de 100 ns, little-endian (0 en el registro final) |
| 4 | Longitud de texto claro, little-endian |

El payload es AES-256-GCM: ciphertext seguido de un tag de 16 bytes. Cada registro de audio representa un chunk PCM completo de como máximo 64 KiB y conserva su timestamp QPC. Los chunks deben estar alineados al tamaño de frame (`canales × bytes_por_muestra`) y sus timestamps no pueden retroceder. El registro final cifra un payload vacío y usa timestamp cero para autenticar el cierre del archivo.

### Nonce y AAD

El nonce de 96 bits concatena el prefijo aleatorio de 64 bits de la cabecera y la secuencia de 32 bits big-endian. La secuencia no se reinicia ni se reutiliza dentro de un archivo. Cada archivo requiere una clave AES-256 aleatoria e independiente.

El AAD de cada registro concatena la cabecera completa del archivo y la cabecera completa del registro. Esto autentica versión, prefijo, UUID de sesión, identidad de pista, frecuencia, canales, formato PCM, timestamp, tipo, orden y longitud, además del contenido cifrado.

## Reglas de lectura

- Rechazar magic o versión desconocidos.
- Exigir secuencias consecutivas desde cero.
- Rechazar longitudes superiores a 64 KiB.
- Verificar GCM antes de entregar cada bloque al consumidor.
- Exigir un registro final autenticado; EOF antes del marcador significa archivo truncado/incompleto.
- Rechazar bytes posteriores al marcador final.
- No tratar un prefijo autenticado como una sesión completa.

## Claves y protección de plataforma

El contenedor no guarda la clave de datos en claro. En Windows, `DataKey::protect_dpapi_current_user` y `DataKey::unprotect_dpapi_current_user` usan DPAPI con alcance CurrentUser y `CRYPTPROTECT_UI_FORBIDDEN`; no se activa `CRYPTPROTECT_LOCAL_MACHINE`. El sobre versionado `TRNKEY02` almacena longitud y blob protegido, nunca la clave en claro. `DualTrackWriter::create_protected` persiste los sobres en `yo.key` y `cliente.key` antes de permitir escribir audio; ambos archivos se crean mediante temporales y publicación sin sobrescritura. La protección DPAPI está implementada, pero aún requiere validar en CI Windows y probar escenarios de perfil/permisos reales.

La clave de cada archivo debe generarse con CSPRNG, mantenerse separada por pista y borrarse de memoria al terminar su ciclo de vida. No registrar claves, plaintext ni transcripciones.

## Recuperación

El lector estricto actual rechaza archivos sin marcador final. La recuperación futura deberá escanear registros completos y autenticados, conservar únicamente el prefijo verificable como sesión incompleta y nunca convertir automáticamente ese prefijo en una sesión completa. El descifrado incremental expone `decrypt_chunks`, que entrega a cada consumidor el timestamp original y el PCM autenticado; `decrypt_to` es una comodidad para concatenar PCM cuando no se necesita retener timestamps. El destino temporal no debe publicarse ni utilizarse si la función devuelve error. `AtomicTrackWriter` escribe en un temporal del mismo directorio, sincroniza el archivo y publica el nombre final sin reemplazar un destino existente. Si se abandona antes de `finish`, el temporal se elimina al cerrar el objeto. Un tag inválido en un registro intermedio es corrupción, no un final normal.

## Estado de integración

- [x] Primitiva AES-256-GCM por bloques de 64 KiB.
- [x] Nonce por archivo + secuencia monotónica por registro.
- [x] AAD que cubre cabecera, UUID de sesión, identidad de pista, formato PCM y metadatos timestamp/registro.
- [x] Marcador final autenticado para detectar truncamiento.
- [x] Pruebas de round-trip, timestamps QPC, formatos PCM, clave incorrecta, alteración de audio/metadatos, truncamiento y datos posteriores al final.
- [x] DPAPI CurrentUser sin alcance LocalMachine ni UI interactiva.
- [x] Persistencia atómica de los sobres protegidos `yo.key` y `cliente.key` al crear una sesión Windows.
- [x] Sobre de clave versionado `TRNKEY02`, con validación estricta de longitud.
- [ ] Política de entropía opcional ligada al identificador de sesión/pista.
- [x] Primitiva writer reutilizable con identidad autenticada de sesión/pista; integración de los dos writers con el coordinador pendiente.
- [x] Writer de pista con temporal en el mismo directorio, `sync_all` y publicación sin sobrescribir un destino existente.
- [x] Coordinador de dos pistas: crea `.recording-incomplete` antes de escribir y solo lo elimina después de finalizar ambos contenedores no vacíos.
- [ ] Sincronización durable del directorio y recuperación transaccional tras caída entre el cierre de las pistas y la eliminación del marcador.
- [x] Primitiva de recuperación de prefijos completos autenticados como sesiones incompletas.
- [x] Persistencia de timestamp QPC por chunk y descriptor PCM autenticado por pista.
- [x] Marcador `.recording-incomplete` coordinado con la finalización de ambas pistas.
- [ ] Integración de recuperación con biblioteca y reanudación de sesión.
- [x] Creación de carpetas de sesión nuevas con DACL NTFS protegida (propietario + LocalSystem), heredable por temporales, tracks y sobres de clave; rechaza volúmenes no NTFS.
- [ ] Verificación de ACL para carpetas existentes y operaciones relativas a handles para eliminar carreras y rechazar reparse points de forma robusta.
- [ ] Integración con CaptureCoordinator y cierre coordinado de dos pistas.
- [ ] Validación de fallos, disco lleno y cortes de energía en Windows real.
