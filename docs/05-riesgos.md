# Riesgos y vuelta atrás

## Riesgos

| Riesgo | Impacto | Mitigación |
|---|---|---|
| Brick por `boot`/`abl` mal escrito | Teléfono muerto | Dump previo, escribir solo `boot`/`dtbo`, tener `boot.img` de fábrica a mano |
| Desbloqueo borra datos | Pérdida total | Copia previa; asumir que el teléfono queda limpio |
| `persist` corrupto | Sin MAC ni calibración | Dump de `persist` antes de cualquier `fastboot -w` |
| Panel sin driver | Sin imagen | `simple-framebuffer` como primer objetivo, driver DSI después |
| TrustZone / reparto de memoria | Arranque que se cuelga sin salida | Leer el intento del SM-T380 antes de la fase 3 |
| Sin UART accesible | Depurar a ciegas | Marcador de píxeles en framebuffer y `pstore`/`ramoops` |
| Modem no arranca | Sin llamadas ni datos | Aceptar de entrada que el módem puede quedar roto |
| Sin mantenedor upstream | El port se pudre | Commits pequeños, enviables a la lista de Linux |
| Tocar particiones lógicas de `super` | Sin arranque ni `fastbootd` | No borrar `recovery`; escribir `super` solo desde `fastbootd` |

## Vuelta a Android

1. `fastboot flash boot boot-factory.img` y `fastboot flash dtbo dtbo-factory.img`.
2. `fastboot reboot`.
3. Si no arranca: recovery de fábrica, y si tampoco, `fastboot -w` (borra datos).

La vuelta se ensaya **antes** de la primera escritura real, no después.

## Criterio de abandono

Si la fase 4 (pantalla) no da imagen tras dos sesiones, se congela el port con lo
conseguido documentado y el teléfono vuelve a Android.
