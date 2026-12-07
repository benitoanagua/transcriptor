# Validación de hardware Windows

Esta lista es una puerta de aceptación pendiente. La CI de Windows comprueba compilación y pruebas automatizadas; no demuestra que los controladores CPAL/WASAPI funcionen correctamente en equipos reales.

## Preparación

- Windows 11 x64.
- Micrófono físico y endpoint de salida de audio.
- Una sesión de ensayo sin datos personales.
- Consentimiento de todas las personas involucradas.
- Registrar modelo de dispositivos, controlador, frecuencia de muestreo y versión del sistema.

## Captura dual

Cuando el coordinador esté integrado en la aplicación:

1. Confirmar que se detecta el micrófono esperado y el endpoint de salida predeterminado.
2. Iniciar ambas capturas y verificar que ninguna se presenta como activa si la otra no pudo iniciar.
3. Capturar voz y audio del sistema simultáneamente durante varios minutos.
4. Verificar continuidad, frecuencia, canales, formato PCM y ausencia de bloqueos del hilo de UI.
5. Provocar backpressure y comprobar que los descartes quedan contabilizados, ambas pistas se detienen y la sesión termina como incompleta.
6. Desconectar el micrófono durante la captura; verificar que se detienen ambas pistas y la sesión queda incompleta.
7. Repetir desconectando el endpoint de salida.
8. Cambiar el dispositivo predeterminado durante una sesión y observar el comportamiento documentado.
9. Detener normalmente y comprobar que los hilos, streams y objetos COM se liberan.
10. Repetir ciclos rápidos de inicio/parada y verificar que no quedan workers ni dispositivos abiertos.

## Sincronización

- En Windows, confirmar que CPAL entrega timestamps de captura QPC y que WASAPI loopback entrega `buffer_info.timestamp` en unidades de 100 ns.
- Verificar que ambas pistas conservan el mismo dominio QPC; no restar timestamps de relojes con épocas distintas.
- Comprobar que los timestamps no son nulos, retroceden ni presentan saltos inexplicables; registrar paquetes sin timestamp.
- Comparar los timestamps CPAL y WASAPI con una fuente de referencia común.
- Medir offset inicial, deriva y discontinuidades durante sesiones largas.
- Repetir con distintas frecuencias de muestreo y dispositivos.
- Documentar tolerancias y estrategia de corrección antes de habilitar grabación.

## Persistencia y recuperación

Estas pruebas solo se ejecutarán cuando exista almacenamiento cifrado:
- Verificar autenticidad de cada pista y rechazo de truncamiento/manipulación.
- Interrumpir una escritura y confirmar que la sesión queda incompleta.
- Confirmar que no se publica una sesión parcial como completa.
- Verificar ACL, protección de claves, temporales y recuperación tras reinicio.

## Evidencia

Registrar fecha, versión/commit, dispositivo, controlador, pasos, resultado y logs sin incluir audio ni transcripciones sensibles. No marcar una prueba como superada si solo se ejecutó en CI.
