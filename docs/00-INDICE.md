# Índice

Documentación del port. Orden de lectura para quien llegue nuevo:

| # | Documento | Qué responde |
|---|---|---|
| 01 | [dispositivo.md](01-dispositivo.md) | Qué hardware es, qué se sabe de fábrica, qué falta medir |
| 02 | [particiones-y-arranque.md](02-particiones-y-arranque.md) | Cómo arranca, dónde vive cada cosa, qué se puede romper |
| 03 | [estado-upstream.md](03-estado-upstream.md) | Qué hay ya hecho en Linux, lk2nd, pmOS y qué falta |
| 04 | [entorno.md](04-entorno.md) | Cadena de herramientas y cómo se reconstruye |
| 05 | [riesgos.md](05-riesgos.md) | Qué puede salir mal y cómo se vuelve |
| 06 | [convenciones.md](06-convenciones.md) | Nombres, commits, fuentes, qué no se versiona |
| 07 | [decisiones.md](07-decisiones.md) | Registro de decisiones con fecha y motivo |
| 08 | [glosario.md](08-glosario.md) | Siglas del port, sin adivinar |
| 09 | [bitacora.md](09-bitacora.md) | Qué se hizo cada sesión |
| 10 | [10-fase0-lectura.md](10-fase0-lectura.md) | Fase 0: qué se reutiliza y qué hay que escribir |
| 11 | [11-fase1-medido.md](11-fase1-medido.md) | Fase 1: lo medido en el teléfono sin root |

Fuera de `docs/`: [`../PLAN.md`](../PLAN.md) (fases y criterios de salida) y
[`../AGENTS.md`](../AGENTS.md) (cómo trabaja un agente en este repo).

## Convención de fuentes

Cada afirmación técnica lleva `[fuente: …]` con comando, ruta o URL y fecha. Lo que
no tiene fuente se marca **por medir** y no se usa para decidir.
