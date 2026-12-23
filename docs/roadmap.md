# Roadmap

Estado global de los changes. Las tareas de cada change se mantienen en su documento local, que no se versiona.

| Change | Alcance | Estado |
|---|---|---|
| review-hard-case | Una frase para `pcdd-review`: provocar la falla que se sospecha al leer, en vez de anotarla como no verificada | Implementado, sin publicar; un defecto que ninguna de 8 revisiones informaba sale en 7 de 8, sin falsas alarmas en 8 sesiones sobre 2 cambios sanos y con 24 % más tokens de salida; medido con el mismo caso que motivó la frase; aceptación por uso pendiente |
| review-reach | Tres puntos candidatos para `pcdd-review`: usos fuera del diff, límites y carga esperada | Medido y frenado en la primera etapa: la revisión actual encontró 24 de 24 defectos plantados en un proyecto chico, sin margen para mostrar una mejora; la skill no cambia |
| smallest-solution | Dos reglas candidatas para el núcleo: elegir la solución más chica y no aflojar un control para que pase | Medido y descartado: 48 sesiones, 11 % menos líneas en pedidos abiertos (se pedía 15 %) y ningún control aflojado con o sin la regla; el núcleo no cambia |
| quiet-gate | `pcdd gate` imprime el resultado y, si falla, el final de la salida; el resto queda en un archivo. En una terminal y en CI se ve todo | Implementado, sin publicar; ahorro de tokens no demostrado, evita recortar la salida y perder el código de error; aceptación por uso pendiente |
| cli-latency | Cada comando de sólo lectura pregunta a Git cada cosa una vez y carga sólo los módulos que usa; el JSON sale compacto | Implementado en 0.8.2; entre 14 % y 41 % menos de latencia medida; aceptación por uso pendiente |
| context-trim | El agente lee la salida en texto del CLI en vez de JSON y lo mínimo de la revisión sube al núcleo | Implementado en 0.8.1; medido antes y después: menos llamadas con `--json`, sin ahorro de tokens demostrado ni pérdida; aceptación por uso pendiente |
| review-evidence | `pcdd review` guarda qué contenido vio una revisión y dice si lo que se va a commitear es eso; `pcdd status` avisa de un change completo de riesgo medio o alto sin revisión aprobada | Implementado en 0.8.1; con ensayos y revisión independiente; aceptación por uso pendiente |
| pending-reviews | Una revisión que no se pudo hacer queda registrada: tarea bloqueada o, sin documento de change, una línea en `pcdd/reviews.md` que `pcdd status` lista. Un cambio chico actualiza la spec viva sin documento de change | Implementado en 0.8.0; medido en el benchmark propio y con revisión independiente; aceptación por uso pendiente |
| cli-hints | `pcdd specs` avisa de un origen que no existe y `pcdd status` dice por qué omitió un documento | Implementado en 0.8.0; aceptación por uso pendiente |
| usage-stats | `pcdd stats` lee el consumo de tokens que Claude Code y Codex ya registran, sin pasos del agente | Implementado en 0.8.0; contadores conciliados con registros reales y revisión independiente; aceptación por uso pendiente |
| instruction-guards | Tres líneas en las skills: revisión pendiente, consumidores de lo compartido y prevención de un defecto repetido | Implementado en 0.8.0; la línea de consumidores se vio aplicada en un piloto, el resto sin medir |
| living-specs | Specs vivas opcionales por módulo (`pcdd/specs/`), `pcdd specs` para validar su estructura y skill `pcdd-specs` para armarlas desde los changes anteriores y el código | Implementado en 0.8.0; dos pilotos y un benchmark propio: lectura entre 10 % y 20 % menor, sin mejora de calidad medida; aceptación por uso pendiente |
| gate-receipts | `pcdd gate` no repite un gate ya aprobado sobre el mismo contenido, `pcdd risk` fija un nivel mínimo según las rutas e instrucciones más cortas | Implementado en 0.7.0; comparado con 0.6.1 en tres cambios reales de erp: tiempo similar, algo más de tokens y menos defectos |
| three-risk-levels | Riesgo bajo, medio y alto: revisión acotada para lo que puede dar un resultado equivocado | Implementado en 0.6.1; comparado con 0.5.0 y 0.6.0 en un cambio real, con evaluación a ciegas |
| proportional-tests | Tests proporcionales, alto riesgo según el efecto de la falla, pruebas del verificador descartables y reutilización de verificaciones | Implementado; gate y revisión independiente; aceptación pendiente |
| status-overview | `pcdd status` sin nombre lista los changes activos, con barra de progreso y ejemplo de status line | Completado y aceptado; gate y dos revisiones PASS; probado por el usuario en un proyecto real |
| remove-time-tracking | Quitar el registro de tiempo del flujo, reemplazar `pcdd time` por `pcdd status` y versión 0.5.0 | Completado y aceptado; PyPI 0.5.0 y `@pcdd-dev/cli` 0.5.0 publicados con el tag `v0.5.0`; instalaciones 0.4.0 migran a 0.5.0; aceptado por el usuario |
| public-release | Auditoría, repositorio público, PyPI, sitio con instalador en pcdd.dev y lanzador npm | Completado y aceptado; PyPI 0.4.0 y `@pcdd-dev/cli` 0.4.0 publicados con trusted publishing; pcdd.dev 100/100 en PageSpeed; install.sh verificado en macOS y Linux; 79 tests |
| packaging | `pyproject.toml`, licencia MIT, código en `src/pcdd_toolkit/` e instalación con uv/pipx desde Git | Completado; 57 tests, dos revisiones PASS e instalación desde GitHub verificada con uv y pipx; aceptación delegada autorizada |
| progreso-visible | Tareas nativas sincronizadas cuando estén disponibles y progreso visible en el chat | Completado y aceptado; 53 tests; panel nativo verificado en Claude Code; operaciones largas y bloqueos sin observar |
| v0-1 | Kit local, adaptadores, instalación segura y progreso con tiempo | Completado; 53 tests y pilotos en clientes reales; cierre delegado autorizado por el usuario |
| cli-experience | Interfaz es/en, logo, progreso y JSON explícito | Completado; presentación es/en, PTY y JSON verificados; cierre delegado autorizado |
| instruction-language | Instrucciones internas en inglés y descubrimiento genérico de contexto | Completado; idioma y continuidad entre sesiones verificados; cierre delegado autorizado |
| commit-skills | Skills de commits, atribución e inventario ampliado compatible | Completado; revisión sin escrituras y commit con staging ajeno preservado; cierre delegado autorizado |
| self-hosting | PCDD instalado en su propio repositorio, gate y actualización explícita | Completado y aceptado; 44 tests aprobados; continuación y descubrimiento verificados en sesiones nuevas de Codex y Claude |
| antigravity | Adaptador seleccionable, rutas compartidas y compatibilidad v0.4 | Completado y aceptado; 53 tests y dos revisiones PASS; piloto en Antigravity CLI satisfactorio |
| public-readme | README público en inglés, documentación y nueva publicación privada sin historial anterior | Completado y aceptado; README en inglés, 53 tests y dos revisiones PASS; repositorio privado recreado con un único commit raíz |

El repositorio es público. El paquete se publica en PyPI como `pcdd` y el lanzador en npm como `@pcdd-dev/cli`, con la misma versión.
