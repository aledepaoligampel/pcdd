# archivos

## Specs

Aprobadas por el usuario (L2).

- S1 — «Los pedidos se pierden cuando se reinicia el programa.» `shop/storage.py` ofrece `save(store, path)` y `load(path, users)`, que devuelve un `Store` con todo como estaba: pedidos, notas, estados, numeración y claves de idempotencia. `users` se pasa al cargar porque los tokens no van al archivo.
- S2 — «Necesito ver los pedidos desde la consola.» `python3 -m shop pedidos.json` lee un archivo JSON con una lista de pedidos (`id`, `shop`, `total` en centavos y `status`) y los muestra, uno por línea, con el importe en el formato del proyecto. `--status` filtra por estado. Si el archivo falta o está roto, sale con error y un mensaje, sin traza. No es el archivo de S1.

## Tasks

- [ ] T1 (S1) Guardar y cargar los pedidos
- [ ] T2 (S2) Consola

## Evidence

Sin evidencia todavía.

## Continuation

Próximo paso: implementar T1. Aceptación humana: pendiente.

## Log

- L1 — «Quiero guardar los pedidos en un archivo y poder ver una lista desde la consola.»
- L2 — «Apruebo las specs, implementalo.»
