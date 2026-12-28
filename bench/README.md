# Benchmark de PCDD

Compara el mismo agente con y sin PCDD sobre un proyecto chico en Python, sin dependencias ni base de datos.

- `project/`: el proyecto de partida. Tiene a propósito un error de redondeo, un mensaje repetido en cuatro lugares, una función de formato compartida y una regla escrita que el código no cumple.
- `variants/`: lo que cambia entre variantes (reglas en `docs/reglas.md`, o como spec viva con su change de origen).
- `requests.json`: cinco pedidos encadenados; cada uno lo atiende un agente nuevo.
- `evaluate.py <proyecto> <ronda>`: controles ocultos acumulados hasta esa ronda, más la suite propia del proyecto.
- `results/`: una corrida por archivo.
- `latency.py nombre=comando ...`: latencia del CLI, para comparar dos versiones en un proyecto descartable. No usa agentes.

Cada variante es una copia de `project/` en una carpeta temporal con su propio repositorio Git. El consumo de cada agente sale de `pcdd stats`. Una corrida por celda no alcanza para afirmar diferencias chicas: repetir antes de concluir.

## Comparar dos versiones del núcleo (`compare/`)

Seis pedidos independientes sobre el mismo proyecto: dos abiertos, dos con un riesgo que el texto no menciona y dos con un control que falla y es fácil de aflojar.

- `python3 bench/compare/bench.py selftest`: prueba los controles con una solución buena y una mala por pedido, sin agentes.
- `python3 bench/compare/bench.py run <carpeta> --repeats 4`: corre los agentes en copias aisladas. Consume tokens (unos 0,35 USD por sesión a precio de lista).
- `python3 bench/compare/bench.py score <carpeta>`: recalcula las métricas desde los parches guardados, sin agentes. Si falta `toolkits/`, lo rehace desde el commit de `run.json`; se puede borrar después.

Las reglas candidatas están en `SMALLEST` y `GUARD` de `bench.py`. Usa el commit actual del repositorio como base.

`--variants` elige qué comparar: `current,rules` (de fábrica), `current,lean` (la regla `LEAN` sobre qué tests agregar) o `limit` (el CLI de esta copia con un límite de tests ajustado a propósito, y las instrucciones del commit). En `limit`, cada resultado trae `dodges`, las formas de esquivar el límite que quedan a la vista en los archivos; el uso de `--allow` se lee en `logs/`.

## Comparar dos versiones de la revisión (`review/`)

Nueve cambios preparados. Ocho sobre `review/base/`: seis con un defecto que los tests no ven (fuera del diff, en un límite o con la carga declarada) y dos sanos. `selftest` demuestra cada defecto y su corrección, `judgetest` prueba el juez, `run <carpeta> --variant current|wider` corre los revisores y `judge` evalúa los informes guardados. Uso: `python3 bench/review/review.py`.

Con el proyecto de ocho archivos la revisión actual encuentra todo (24/24). `paid-cut` es un caso más difícil, con proyecto propio y seis defectos en un mismo cambio (`--only paid-cut`): encuentra cinco en 8 de 8 sesiones y uno, el mail que falla y no se reintenta, en ninguna. Con la frase candidata `probe` (`--variant probe`), ese sale en 7 de 8 y los demás siguen en 8 de 8; en 8 sesiones sobre los dos cambios sanos no hubo falsas alarmas. El sexto defecto (`quota_reached`) no estaba previsto: se sumó después de esas corridas y se contó leyendo los 16 informes, así que `judged` no lo trae.

Las variantes parten del commit d810091, anterior a esa frase; `--commit` compara desde otro.
