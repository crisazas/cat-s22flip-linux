# Convenciones

## Nombres

- Dispositivo: `cat-s22-flip` en ficheros y rutas, `cat,s22flip` en `compatible`.
- DT: `qm215-cat-s22flip.dts` (coherente con el FIXME de `lk2nd`).
- Scripts: verbo corto en inglés (`dump-partitions.sh`, `flash-boot.sh`).

## Commits

- Asunto en imperativo, ≤ 72 caracteres, prefijo de área (`docs:`, `plan:`,
  `scripts:`, `dt:`).
- Cuerpo con el porqué y la fase del plan (`Fase 1`).
- Un tema por commit; sin mezclar documentación y código.

## Fuentes

- Cada dato técnico lleva `[fuente: …]` con comando, ruta o URL y fecha `AAAA-MM-DD`.
- Sin fuente → **por medir**, y no se usa para decidir.

## Qué no se versiona

`out/`, `dumps/`, `*.img`, `*.img.gz`, toolchains y cualquier binario de más de
1 MB que se pueda regenerar.

## Idioma

Documentación en español; identificadores, rutas y salida de comandos tal cual.
