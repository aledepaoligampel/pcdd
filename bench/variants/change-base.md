# base

## Specs

Alcance aprobado al crear el proyecto.

- S1 — pedidos, nueva. Cada token pertenece a un comercio y tiene un rol. Un token desconocido recibe 401.
- S2 — pedidos, nueva. El dueño (owner) lee y escribe. El visor (viewer) sólo lee: cualquier escritura suya recibe 403.
- S3 — pedidos, nueva. Un pedido de otro comercio se comporta como si no existiera: 404, con el mismo mensaje que un pedido inexistente.
- S4 — pedidos, nueva. El total es la suma de cantidad por precio de todas las líneas, con el descuento porcentual aplicado sobre esa suma y un solo redondeo al final, mitades hacia arriba.
- S5 — pedidos, nueva. La misma clave de idempotencia del mismo comercio devuelve el mismo pedido; con datos distintos recibe 409. Otro comercio puede usar la misma clave.
- S6 — pedidos, nueva. Cancelar un pedido ya cancelado recibe 409. El resumen cuenta abiertos y cancelados y suma sólo los abiertos.
- S7 — pedidos, nueva. El visor ve el estado de los pedidos pero no sus importes.
- S8 — pedidos, nueva. Los importes se muestran con dos decimales y punto decimal (12.50) en el recibo, el resumen diario y el CSV.

Risk: none

## Tasks

- [x] T1 (S1-S8) Versión inicial

## Evidence

Tests de `tests/test_shop.py`.

## Continuation

Cerrado.

## Log

- L1 — «Armá la versión inicial.»
