# Fase 3: kernel mainline directo en boot

Sesión del 2026-12-01. Se descarta lk2nd (fase 2) y se intenta el kernel mainline
directo, con consola por USB gadget.

## Hecho

- `qm215-cat-s22flip.dts` en el árbol mainline: panel `st7701s_vga`, táctil
  `chipsemi,chsc_cap_touch` (GPIO64/65, I2C3 `0x2e`), bisagra GPIO44, teclado
  matricial, flash GPIO33, reguladores y USB peripheral. Compila sin errores y el
  DTB descompilado conserva los nodos.
- `msm8916_defconfig` + `USB_CONFIGFS`, `USB_F_ACM`, `USB_F_ECM`, `USB_LIBCOMPOSITE`;
  `Image` de 19036168 bytes compilada con `aarch64-linux-gnu-gcc` 13.2.1.
- `boot.img` v2 con kernel, initramfs con `/init` que engancha ACM y abre consola en
  `ttyGS0`; `board-id` ajustado al del `dtbo` real (`<0x1000b 0x04>`).

## Bloqueo

El `abl` escribe el `boot` sin error, pero al reiniciar cae a fastboot
(`getvar kernel` = `lk`) con todas las variantes probadas: sin y con ramdisk, con
`dtb_addr` en `0x81f00000` y en `0x80008000`, y con el `board-id` del `dtbo`.

`fastboot boot` (arranque por RAM) falla con `FAILED (remote: 'unknown reason')`
incluso con el `boot` de fábrica, así que esa vía no sirve para descartar la imagen.

## Hipótesis abiertas

- El `abl` valida el kernel o el DTB más allá de la cabecera (firma, `qcom,msm-id`
  frente a `dtb_idx`, tamaño del kernel de 19 MB frente a los 9,4 MB de fábrica).
- Falta el parche de arranque que usan otros MSM8917 (los árboles de dispositivo
  suelen llevar `boot.img` con `qcom,board-id` múltiple y `dtb` de 64 KiB).
- Conviene comparar byte a byte la cabecera y el `dtb` con el `boot` de fábrica y
  probar un kernel mínimo (solo consola) para separar tamaño de configuración.

## Estado

Android activo con el `boot` de fábrica restaurado; dumps intactos; TWRP sigue en
`recovery`. Scripts nuevos: `scripts/mk-bootimg.sh` y `scripts/rootfs-console.sh`.
