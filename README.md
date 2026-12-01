# Linux en el Cat S22 Flip (S22FLIP / `cat-s22-flip`)

Portar Linux mainline a un teléfono plegable rugerizado con Qualcomm QM215 (familia
MSM8917), y dejar el camino documentado para que otra persona —o este mismo repo
dentro de un año— pueda repetirlo sin arqueología.

- Estado: **documentación y plan. El teléfono no se ha tocado.**
- Documento de arranque: [`docs/00-INDICE.md`](docs/00-INDICE.md)
- Plan por fases: [`PLAN.md`](PLAN.md)
- Bitácora: [`docs/09-bitacora.md`](docs/09-bitacora.md)

## Reglas del proyecto

1. **Reproducible o no cuenta.** Todo dato va con su fuente (comando, ruta, URL y
   fecha) y todo artefacto se regenera con un script versionado.
2. **Nada se flashea sin copia.** Antes de escribir una partición hay un dump
   verificado en `dumps/` (fuera de git, ver `.gitignore`).
3. **Un cambio, un commit.** Los commits explican el *porqué* y citan la fase del
   plan.
4. **El teléfono es de uso diario:** cada fase termina con el S22 arrancando
   Android, o con la vuelta documentada si no arranca.

## Aviso

Flashear puede dejar el teléfono inservible. El bootloader de fábrica de este
modelo está bloqueado; desbloquearlo borra datos y puede romper SafetyNet/banco.

## Licencia

Documentación bajo CC BY-SA 4.0. Los scripts, cuando existan, bajo GPL-2.0-only
(igual que el kernel al que sirven).
