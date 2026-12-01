# Particiones y arranque

## Cadena de arranque de fábrica

1. PON del SoC → `xbl` (firmware primario de Qualcomm) → `abl` (bootloader de
   aplicaciones, sobre LK).
2. `abl` verifica `boot` con AVB (vbmeta) y aplica el `dtbo` elegido.
3. `boot.img` (kernel + ramdisk de Android) arranca Android 11.

El cmdline de fábrica fija `androidboot.dtbo_idx=27` y `androidboot.dtb_idx=12` y
selecciona el panel por nombre (`mdss_mdp.panel=…jd9161z…`). [fuente: cmdline en la
wiki pmOS, 2026-12-01]

## Tabla de particiones (según la wiki pmOS, sin verificar en este equipo)

| Partición | Dispositivo | Uso en el port |
|---|---|---|
| `modem` | `mmcblk0p1` | firmware del módem |
| `rpm` / `rpmbak` | `p17` / `p18` | firmware del RPM |
| `modemst1` / `modemst2` | `p24` / `p25` | calibración de radio |
| `persist` | `p26` | MAC, calibraciones, sensores |
| `misc` | `p27` | comandos de arranque (p. ej. a recovery) |
| `oem` | `p30` | datos del fabricante |
| `mota` | `p31` | actualizaciones |
| `mdtp` | `p33` | partición de arranque alterna de Motorola/Qualcomm |
| `mcfg` | `p35` | configuración de módem |
| `msadp` | `p37` | — |
| `metadata` | `p40` | cifrado |
| `recovery` | `p52` | recovery |

[fuente: tabla de particiones de la wiki pmOS, 2026-12-01]. El resto de la tabla
(`boot`, `dtbo`, `vbmeta`, `system`, `vendor`, `userdata`, `super`) está **por
confirmar** con `ls -l /dev/block/by-name` en el teléfono.

## Qué se puede escribir y con qué

- Con bootloader **bloqueado**: `fastboot` normal solo permite `boot` en algunos
  modelos; aquí se asume que hace falta desbloquear. **Por verificar.**
- Con bootloader **desbloqueado**: `fastboot flash` sobre `boot`, `dtbo` y
  `userdata`; `recovery` si se instala uno.
- `lk2nd` se instala en `boot` (o se arranca con `fastboot boot lk2nd.img` si el
  bootloader lo permite) y desde su menú arranca el kernel de Linux. [fuente:
  `lk2nd` `Documentation/devices.md`, 2026-12-01]

## Regla de oro

Antes de tocar `boot`, `dtbo` o `vbmeta`: dump completo y verificado de esas tres y
de `persist`. Sin dump no hay fase 2.
