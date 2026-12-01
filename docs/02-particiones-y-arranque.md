# Particiones y arranque

## Cadena de arranque de fábrica

1. PON del SoC → `sbl1` → `xbl` → `abl` (bootloader de aplicaciones, sobre LK).
2. `abl` verifica `boot` con AVB (`vbmeta`, `vbmeta_system`) y aplica el `dtbo`
   elegido.
3. `boot.img` (kernel + ramdisk de Android) arranca Android 11.

El cmdline de fábrica fija `androidboot.dtbo_idx=27` y `androidboot.dtb_idx=12` y
selecciona el panel por nombre (`mdss_mdp.panel=…jd9161z…`). [fuente: cmdline en
las wikis de Nura y pmOS, 2026-12-01]

La cadena está en modo `verifiedbootstate=orange` en el aparato del que se sacó la
información, es decir, **con el bootloader ya desbloqueado**. [fuente: mismo
cmdline, 2026-12-01]

## Tabla de particiones

Obtenida con `ls -l /dev/block/by-name` en un S22 desbloqueado. [fuente: wiki de
Nura, 2026-12-01]. No verificada aún en este equipo.

| Partición | Dispositivo | Uso en el port |
|---|---|---|
| `modem` | `mmcblk0p1` | firmware del módem |
| `DDR` | `p2` | — |
| `fsg` | `p3` | — |
| `sec` | `p4` | — |
| `cmnlib` / `cmnlibbak` | `p5` / `p6` | — |
| `cmnlib64` / `cmnlib64bak` | `p7` / `p8` | — |
| `keymaster` / `keymasterbak` | `p9` / `p10` | — |
| `devinfo` | `p11` | estado del desbloqueo |
| `limits` | `p12` | — |
| `fsc` | `p13` | — |
| `ssd` | `p14` | — |
| `sbl1` / `sbl1bak` | `p15` / `p16` | **no tocar** |
| `rpm` / `rpmbak` | `p17` / `p18` | firmware del RPM |
| `tz` / `tzbak` | `p19` / `p20` | **no tocar** (TrustZone) |
| `devcfg` / `devcfgbak` | `p21` / `p22` | — |
| `dsp` | `p23` | — |
| `modemst1` / `modemst2` | `p24` / `p25` | calibración de radio |
| `persist` | `p26` | MAC, calibraciones, sensores |
| `misc` | `p27` | comandos de arranque |
| `keystore` | `p28` | — |
| `config` | `p29` | — |
| `oem` | `p30` | datos del fabricante |
| `mota` | `p31` | actualizaciones |
| `dip` | `p32` | — |
| `mdtp` | `p33` | arranque alterno |
| `syscfg` | `p34` | — |
| `mcfg` | `p35` | configuración de módem |
| `apdp` | `p36` | — |
| `msadp` | `p37` | — |
| `dpo` | `p38` | — |
| `splash` | `p39` | logo |
| `metadata` | `p40` | cifrado |
| `cache` | `p41` | — |
| `logdump` | `p42` | logs de cuelgue |
| `aboot` / `abootbak` | `p43` / `p44` | bootloader |
| `dtbo` / `dtbobak` | `p45` / `p46` | **objetivo del port** |
| `vbmeta` / `vbmetabak` | `p47` / `p48` | AVB |
| `vbmeta_system` / `…bak` | `p49` / `p50` | AVB |
| `boot` | `p51` | **objetivo del port** (lk2nd y kernel) |
| `recovery` | `p52` | recovery; hace falta para `fastbootd` |
| `carrier` | `p53` | — |
| `factory` | `p54` | — |
| `super` | `p55` | dinámicas `system`, `vendor`, `product` |
| `userdata` | `p56` | datos |

`boot` y `recovery` miden 64 MiB (67108864 bytes) y `super` 9126805504 bytes.
[fuente: `BoardConfig.mk` del árbol TWRP `twrpdtgen/android_device_cat_S22FLIP`,
2026-12-01]

## Qué se puede escribir y con qué

- Con el bootloader **desbloqueado** (el del estudio de Nura lo estaba):
  `fastboot flash` sobre `boot`, `dtbo`, `vbmeta` y `recovery`.
- Las particiones `system`, `vendor` y `product` son **lógicas** dentro de `super`;
  se escriben desde `fastbootd`, no desde `fastboot` a secas. [fuente: hilo de
  `treble_experimentations` #2295, 2026-12-01]
- En ese hilo se borra `product` (`fastboot delete-logical-partition product`)
  para hacer sitio a una GSI. **No se debe borrar `recovery`**: sin ella no se
  entra en `fastbootd`. [fuente: mismo hilo, 2026-12-01]
- `lk2nd` se instala en `boot` (o se arranca con `fastboot boot lk2nd.img` si el
  bootloader lo permite) y desde su menú arranca el kernel de Linux. [fuente:
  `lk2nd` `Documentation/devices.md`, 2026-12-01]

## Vuelta a stock

Hay imágenes OTA de fábrica (v0.029.04 y v0.030.03) y un procedimiento de
restauración en XDA; la 0.030.03 es incremental sobre la 0.029.04. [fuente: hilo
"Cat S22 Flip - revert to Stock", XDA, 2026-12-01]

## Regla de oro

Antes de tocar `boot`, `dtbo`, `vbmeta` o `recovery`: dump completo y verificado de
esas cuatro y de `persist`. Sin dump no hay fase 2.
