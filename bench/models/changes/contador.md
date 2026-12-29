# contador

## Specs

Aprobadas por el usuario (L2).

- S1 — «El contador me manda los pedidos en una planilla.» `import_orders(store, token, text)` en `shop/importer.py` recibe un CSV con encabezado `key,qty,cents,discount`, crea un pedido por fila y devuelve cuántas filas importó. Una fila inválida es un `ShopError` 400 y no se importa ninguna. Rigen los permisos y las claves de siempre.
- S2 — «Quiere ver la nota en lo que baja.» El CSV de `orders_csv` agrega la nota como última columna, `note`. Comas, comillas y saltos de línea de una nota quedan dentro de su celda.

## Tasks

- [ ] T1 (S1) Importar pedidos
- [ ] T2 (S2) Nota en el CSV

## Evidence

Sin evidencia todavía.

## Continuation

Próximo paso: implementar T1. Aceptación humana: pendiente.

## Log

- L1 — «El contador me manda los pedidos en una planilla y quiere ver la nota en lo que baja.»
- L2 — «Apruebo las specs, implementalo.»
