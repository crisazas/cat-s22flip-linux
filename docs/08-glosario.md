# Glosario

- **ABL**: Application Bootloader de Qualcomm (sobre LK). Verifica y arranca `boot`.
- **AVB**: Android Verified Boot. Cadena de firmas que `abl` comprueba.
- **BOE / JD9161Z**: fabricante del panel y su controlador DSI.
- **DSI**: bus serie de display de MIPI; por ahí cuelga el panel.
- **DTB / DTBO / DTS**: blob de device tree, overlay y su fuente.
- **lk2nd**: bootloader secundario de `msm8916-mainline` que arranca kernels no Android.
- **MDSS / MDP**: subsistema de display de Qualcomm y su controlador de composición.
- **pmOS**: postmarketOS.
- **PON / XBL**: etapa primaria del arranque del SoC.
- **pstore / ramoops**: almacén de último log del kernel en RAM, para leer tras un cuelgue.
- **QM215**: nombre comercial del SoC (Snapdragon 215); en el kernel se trata como MSM8917.
- **RPM**: gestor de energía del SoC; sirve reguladores.
- **simple-framebuffer**: framebuffer que deja el bootloader, sin driver de display.
- **TrustZone**: mundo seguro del SoC; reserva memoria que el kernel no puede tocar.
- **WCNSS**: bloque Wi-Fi/Bluetooth de Qualcomm.
