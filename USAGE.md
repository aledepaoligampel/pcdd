# Uso local de PCDD

Es un solo programa, sin dependencias de runtime ni servicios. Publicado en PyPI como [`pcdd`](https://pypi.org/project/pcdd/). Licencia MIT.

## Instalar el comando

En macOS o Linux, una línea descarga el programa y lo verifica:

```sh
curl -fsSL https://pcdd.dev/install.sh | sh
```

En Windows, con PowerShell (lo deja en `%LOCALAPPDATA%\Programs\pcdd` y agrega esa carpeta a tu `PATH`):

```powershell
irm https://pcdd.dev/install.ps1 | iex
```

Si no encuentra `pcdd`, abrí una terminal nueva. Para actualizar, repetí la misma línea. Si lo habías instalado con uv, actualiza esa copia; con pipx, usá `pipx upgrade pcdd`.

Con [Rust](https://rustup.rs/), `cargo install --git https://github.com/aledepaoligampel/pcdd` compila la versión de `main`.

Después, desde el proyecto: `pcdd init --dry-run`, `pcdd init` y `pcdd doctor`.

## Ejecutar sin instalar

Desde un checkout, con Rust, para usar `pcdd` durante la sesión de terminal:

```sh
cargo build --release
export PATH="/path/to/pcdd/target/release:$PATH"
pcdd --version
```

Esto no modifica tu configuración global. `--project /ruta/destino` va antes del subcomando; por defecto se usa el directorio actual.

## Instalación

`init` instala Codex y Claude por defecto. `init --adapters codex`, `init --adapters claude` o `init --adapters antigravity` elige uno; se pueden combinar con comas, por ejemplo `init --adapters codex,claude,antigravity`. La v0.8 no cambia adaptadores de una instalación existente: una selección distinta se rechaza, incluso si comparte rutas. Elegí Antigravity al instalar en un proyecto nuevo; no borres el manifiesto de un proyecto existente para forzar la selección.

Se crea `.pcdd/core.md`, configuración y manifiesto, skills `pcdd-work`, `pcdd-review`, `pcdd-commit`, `pcdd-commit-review` y `pcdd-specs` en `.agents/skills` y/o `.claude/skills`, y una referencia delimitada en `AGENTS.md`. Claude recibe también una referencia en `CLAUDE.md`. El texto fuera de los bloques se conserva, incluso con cambios locales posteriores.

El agente se encarga de encontrar el contexto del proyecto y definir las validaciones durante el desarrollo autorizado. No necesitás indicarle un archivo de handoff ni editar la configuración a mano. Si aún no hay aplicación, las validaciones se incorporan con el primer scaffold y sus tests. Si ya existe, el agente revisa los scripts reales y preserva tu configuración.

También podés personalizar `.pcdd/config.json` manualmente. Ejemplo para un proyecto cuyo gate es `make ready`:

```json
{"schema":1,"gate":["make ready"],"database_gate":[]}
```

El agente ejecuta esos comandos según las autorizaciones de su entorno; el CLI no ejecuta shell procedente de configuración. Las convenciones propias van en `AGENTS.md`, no en archivos administrados.

Codex y Antigravity usan el mismo `AGENTS.md` y los mismos cinco skills en `.agents/skills/`; se registran por separado en el manifiesto, sin duplicar archivos. Antigravity no requiere crear `GEMINI.md` ni modificar sus reglas globales. Gemini CLI no es un adaptador de esta versión. Abrí una sesión nueva del cliente elegido en el proyecto para comprobar descubrimiento y uso de skills. La validación del instalador no sustituye ese piloto.

## Change y avance

```sh
pcdd new primera-feature
pcdd status primera-feature
```

El agente redacta las specs y actualiza `pcdd/changes/primera-feature.md`. Tasks usa líneas `- [ ] T1 (S1) descripción`; `>` en curso, `!` bloqueada, `x` completada. El CLI valida IDs y estados y devuelve JSON con el conteo para que el agente lo comunique. No infiere aprobación humana del porcentaje. PCDD no mide tiempo de trabajo. El comando `pcdd time` se eliminó; los archivos `.pcdd/time/*.json` de versiones anteriores ya no se leen y podés borrarlos.

Al empezar o retomar un change y cuando cambia el estado de una tarea, el agente muestra un bloque breve en el chat. Ejemplo ilustrativo:

> **PCDD · 1/3 tareas completadas**
>
> - Completada · T1 · Definir los criterios de aceptación.
> - En curso · T2 · Implementar el cambio.
> - Pendiente · T3 · Ejecutar las verificaciones.
>
> Siguiente paso: verificar el comportamiento implementado.

Los IDs, estados y conteos salen del documento del change mediante el CLI. En listas largas se muestran solo las tareas relevantes, con el conteo total. Durante operaciones largas, el agente explica qué sigue ejecutándose y qué resultado falta; ante un bloqueo, indica qué puede resolverlo. Las tareas completas no sustituyen tu prueba y confirmación del resultado.

Además del bloque en el chat, el agente usa las herramientas de tareas nativas que exponga la sesión para reflejar las tareas del change al empezar o retomar y en cada transición. El documento se actualiza primero; el panel conserva los IDs de PCDD en las etiquetas y no mantiene otro plan. Si el cliente no admite un estado, por ejemplo bloqueada, la etiqueta o descripción lo expresa. Si faltan las herramientas, el agente avisa al inicio que mostrará progreso en texto; si fallan, comunica la limitación y continúa con el documento y el bloque del chat.

En Claude Code se pueden habilitar las herramientas nativas solo para una sesión, sin modificar la configuración global:

```sh
CLAUDE_CODE_ENABLE_TODO_TOOLS=1 claude
```

La [documentación oficial de Claude Code](https://code.claude.com/docs/en/tools-reference.md#task-tool-availability) describe la disponibilidad por modelo y esta opción. La prueba local con Claude Code 2.1.323 verificó llamadas reales a `TaskCreate`, `TaskUpdate` y `TaskList`, con transición pendiente → en curso → completada. Fue una ejecución no interactiva: la visualización del panel requiere comprobarla en el cliente. La disponibilidad en Codex también depende de las herramientas expuestas en esa sesión; instalar PCDD no las habilita.

### Changes activos y status line

`pcdd status` sin nombre lista los changes con tareas pendientes, en curso o bloqueadas, con su conteo y las tareas activas (`◐`) y bloqueadas (`✕`). Los documentos cuyo `## Tasks` no se puede leer aparecen como omitidos y no interrumpen el listado. Con `--json` devuelve `{"changes": [{"change", "completed", "total", "active", "blocked"}], "skipped": [...], "problems": [{"change", "problem"}]}`; `problems` dice qué corregir en cada documento omitido, `reviews` lista las revisiones pendientes de trabajo sin documento de change, y `unreviewed` los changes completos de riesgo medio o alto sin una revisión anotada en PASS.

Una revisión de riesgo medio o alto que no se pudo hacer queda registrada, no sólo mencionada. Con documento de change, la tarea queda bloqueada (`!`). Sin documento, el agente agrega una línea a `pcdd/reviews.md`, por ejemplo `- [!] medium, item 2: rol cajero`; `pcdd status` la muestra hasta que la revisión se cierra y la línea pasa a `[x]`.

### Recibo de revisión: `pcdd review`

```sh
pcdd review                                   # ¿lo que hay sin commitear es lo que se revisó?
pcdd review --pass "un revisor; dos defectos corregidos" --change roles
```

`--pass` guarda qué contenido vio la revisión: cada archivo que difiere del último commit, nuevos y borrados incluidos, sin contar `pcdd/changes/` ni `pcdd/reviews.md`. También escribe la línea cerrada en `pcdd/reviews.md`, que es lo que queda para leer después. Sin opciones, `pcdd review` responde `passed` si el contenido es exactamente el revisado, `stale` con los archivos que cambiaron después, `none` si este trabajo no se revisó, o `clean` si no hay nada sin commitear. El recibo vive en la carpeta de Git, como el del gate: no se versiona ni se comparte, y deja de aplicar al commitear. No comprueba quién revisó; registra lo que el agente declara.

`pcdd risk` suma `review` y `review_due`: con zonas de riesgo declaradas, dice si el nivel pide una revisión que todavía no cubre este contenido. Sin zonas, `review_due` es `null`, porque el nivel lo fija el agente.

Una revisión también puede anotarse a mano en el documento del change, en una línea propia: `Review: PASS, quién revisó y qué se corrigió`. `pcdd status` avisa de cada change que figura completo, declara `Risk: medium` o `Risk: high` y no tiene `Review` (o «Revisión») seguido de `PASS` en mayúsculas; `Review: pending`, `Review: CHANGES` o un gate en PASS en la misma línea no cuentan. Es un aviso, no un bloqueo, y no juzga los documentos que escriben el riesgo de otra forma; los changes anteriores a la 0.8.1 que sí se revisaron dejan de aparecer al agregarles la línea.

Ese JSON permite mostrar el avance de forma permanente en la [status line de Claude Code](https://code.claude.com/docs/en/statusline). PCDD no modifica la configuración del cliente; si la querés, guardá este script como `~/.claude/pcdd-statusline.sh` (requiere `jq`), hacelo ejecutable y apuntá `statusLine.command` de tu `settings.json` a él:

```sh
#!/bin/sh
dir=$(jq -r '.workspace.current_dir')
pcdd --json --project "$dir" status 2>/dev/null | jq -r '
  .changes[0] // empty
  | ((.completed * 10 / .total + 0.5) | floor) as $n
  | "PCDD \(.change) " + ([range($n)] | map("▰") | join("")) + ([range(10 - $n)] | map("▱") | join(""))
    + " \(.completed)/\(.total)" + (if (.active | length) > 0 then " · " + (.active | join(", ")) else "" end)'
```

Muestra el primer change activo, por ejemplo `PCDD demo-change ▰▰▰▱▱▱▱▱▱▱ 1/4 · T2`, y nada en proyectos sin PCDD.

## Controles sin repetir: `pcdd gate`

```sh
pcdd gate             # corre los comandos de "gate", o reutiliza el resultado
pcdd gate --force     # los corre igual
pcdd gate --database  # corre "database_gate"; nunca se reutiliza
```

Corre en orden los comandos de `.pcdd/config.json` y corta en el primero que falla, con exit 1. Si ya pasaron sobre el mismo contenido, responde que ya pasó y no corre nada. Commitear ese mismo contenido no obliga a repetirlo. Con `--json` devuelve `result` (`passed`, `reused` o `failed`).

En una terminal, sin `--json`, la salida de los comandos se ve mientras corren. Cuando la lee un agente o va a otro comando, `pcdd gate` avisa por stderr dónde queda la salida mientras corre (salvo con `--json`), por si se cuelga y hay que cortarlo, e imprime sólo el resultado y, si falla, el final de la salida del comando que falló (hasta 60 líneas); con `--json` ese texto viene en `output`. La salida completa de la última corrida queda en la carpeta de Git (`pcdd-gate.log`) y se indica la ruta (`log` en el JSON). Sin Git, o si esa carpeta no se puede escribir, sólo se guarda la de una corrida que falla, en la carpeta temporal del sistema; si tampoco se puede, se imprime todo. No hace falta recortarla con `| tail`, que además oculta el código de salida. En ese modo los comandos no reciben entrada (stdin): uno que pregunta algo falla o sigue sin respuesta, en vez de quedar esperando. Un proceso que un comando deja corriendo sirve a los siguientes; si tiene que seguir después del gate, redirigí su salida. Con la variable `CI` definida se imprime todo, y con `--json` va a stderr.

El contenido son los archivos versionados y los nuevos no ignorados de todo el repositorio, los comandos y la plataforma. `pcdd/changes/` y `pcdd/reviews.md` no cuentan: actualizar el documento de un change o registrar una revisión pendiente no invalida el resultado. Si el proyecto define su propio `gate_ignore`, esa lista reemplaza a la de fábrica: agregale `pcdd/reviews.md`. Lo que Git no muestra hay que declararlo:

```json
{
  "schema": 1,
  "gate": ["npm test"],
  "database_gate": [],
  "gate_inputs": {"commands": ["node --version"], "env": ["CI"], "files": [".env.test"]},
  "gate_ignore": ["pcdd/changes/**", "pcdd/reviews.md"]
}
```

- Sólo se guardan resultados en verde, por 24 horas, en la carpeta de Git (`pcdd-gate.json`). No se versionan ni se comparten: el CI de otra máquina necesita su propio control.
- No se guarda nada si los archivos cambiaron mientras corría, si no hay Git o si hay un submódulo o repositorio anidado.
- Un resultado vale desde el commit donde se obtuvo en adelante, no para un commit anterior: un gate por diferencias pudo haber probado menos.
- Las dependencias instaladas no se miran, sólo su lockfile. Si las cambiaste a mano, usá `--force`. Cada worktree tiene sus propios resultados.
- Si el gate lee lo que está en staging (por ejemplo, un linter de archivos preparados), agregá `git write-tree` a `gate_inputs.commands`: preparar archivos no cambia el contenido en disco.

## Límite de tests: `pcdd tests`

Opcional. Frena un change que agrega muchos más tests que código:

```json
"tests": {
  "files": ["tests/**", "**/*.test.ts"],
  "max_ratio": 1.0,
  "free_lines": 100
}
```

`files` dice qué archivos son tests, con las mismas reglas de rutas que `pcdd risk`. El límite es `free_lines` más `max_ratio` por cada línea de código agregada; si faltan, valen 100 y 1.0. Con el ejemplo, un change que agrega 300 líneas de código puede sumar hasta 400 de test.

```sh
pcdd tests                    # muestra la medición y los archivos de test que más crecieron
pcdd tests --allow "motivo"   # habilita pasar el límite, con el OK del usuario
```

- Mide lo que no está commiteado, tal como está en disco. Cuenta líneas no vacías; de los tests, agregadas menos borradas, así que mover o unir tests no suma. Mover código tampoco da más margen.
- No cuentan los documentos, los datos (JSON, notebooks, CSV, XML, SVG, snapshots), los lockfiles, los binarios, `.pcdd/` ni lo que cubre `gate_ignore`. El código generado sí cuenta, salvo que lo agregues ahí; si lo hacés, tampoco lo mira el gate.
- Si se supera, `pcdd gate` falla sin correr los controles, aunque ese contenido ya hubiera pasado. `pcdd gate --database` no lo mide.
- Aflojar o quitar el límite en el mismo change no sirve: el change tiene que entrar en el límite nuevo y en el del último commit. Para cambiarlo, commiteá la configuración aparte.
- La excepción cubre hasta la cantidad de líneas medida al registrarla y deja de valer con el próximo commit, o si después cambiás `tests` o `gate_ignore`. Vive en la carpeta de Git, no se versiona, y el gate muestra el motivo. El CLI no puede comprobar quién la aprobó.
- Sin Git, antes del primer commit, durante un merge o con todo commiteado (por ejemplo, en CI) no hay nada que medir y el gate sigue normalmente. Por eso no frena a quien commitea sin correr el gate.

## Piso de riesgo: `pcdd risk`

El proyecto puede declarar sus zonas delicadas y el nivel mínimo de revisión:

```json
"risk": {
  "high": ["db/migrations/**", "src/payments/**"],
  "medium": ["src/reports/**"]
}
```

`pcdd risk` compara los archivos cambiados desde HEAD, incluidos los nuevos, borrados y movidos, e informa el nivel mínimo. `--base main` compara desde el commit común con `main`. `*` no cruza carpetas, `**` sí, y una ruta sin comodines incluye todo lo que contiene. No se admiten `[]`, `{}` ni `!`. Si el change modifica las reglas, también valen las anteriores. El agente puede subir el nivel, no bajarlo: es una instrucción, no un bloqueo técnico. Sin `risk` en la configuración no hay mínimo y decide el agente.

## Modelo del revisor en Claude Code

Opcional. Un cambio de riesgo medio lo revisa un agente nuevo que, si no se indica otra cosa, usa el modelo de tu sesión. En `.pcdd/config.json` podés elegirle otro:

```json
"models": { "claude": { "review_medium": "sonnet" } }
```

Después ejecutá `pcdd update`, que crea `.claude/agents/pcdd-reviewer.md`, y abrí una sesión nueva para que Claude Code lo cargue. El valor es un alias (`sonnet`, `opus`) o un ID completo; PCDD no comprueba que exista ni que tu cuenta tenga acceso. Requiere el adaptador `claude`.

- El riesgo alto se revisa siempre con el modelo de la sesión. El orquestador también es ese modelo: lo elegís al abrirla.
- `pcdd doctor` muestra el modelo instalado y avisa si cambiaste la configuración y falta ejecutar `pcdd update`.
- Para volver atrás, quitá la sección y ejecutá `pcdd update`: borra el agente. Si editaste ese archivo a mano, no lo pisa ni lo borra. No lo borres vos: es un archivo administrado y, si falta, `doctor` y `update` se detienen hasta que lo restaures.
- Quien trabaje en el proyecto necesita una versión de PCDD que conozca esta opción; las anteriores rechazan la instalación sin escribir.

En nuestra medición, con 16 defectos puestos a propósito en cuatro cambios de riesgo medio de un proyecto chico y 4 revisiones por cambio, Opus 5.6 informó 64 de 64 y Sonnet 5.6, 62 de 64 a la mitad del costo por revisión. Haiku 5.5 informó 60 y más defectos falsos, por eso no lo recomendamos. En un cambio difícil de riesgo alto Sonnet informó bastante menos que Opus. Son pocos casos: tomalo como orientación.

## Specs vivas: `pcdd specs`

Opcional. Un change cuenta qué se pidió y qué se hizo; una spec viva dice qué reglas rigen hoy en un módulo, para no tener que releer sus changes. Va un archivo por módulo en `pcdd/specs/`, sólo con reglas de negocio (plata, stock, permisos, datos, contratos), no con pantallas ni estilo:

```markdown
# stock

## Rules

- R1 (stock S2) El stock de un depósito nunca queda en negativo.
  Por qué: un saldo negativo esconde un error de conteo. Tests: `tests/stock.test.ts`.

## Removed

- R3 (transferencias S4) Las transferencias pedían dos aprobaciones.

## Unconfirmed

- ¿Un ajuste revertido conserva su número?
```

Cada regla es una línea con su ID, entre paréntesis el change y la spec de donde salió, y una frase verificable. Los encabezados `Rules`, `Removed` y `Unconfirmed` y esa sintaxis no se traducen: el CLI los lee. Un ID quitado no se reutiliza.

```sh
pcdd specs   # lista los módulos y valida la estructura
```

Sale con exit 1 si falta `## Rules`, si una línea de `Rules` o `Removed` que empieza con un ID no sigue esa sintaxis, si hay una regla con su origen fuera de esas dos secciones, si un ID se repite, si un archivo no se puede leer o si las specs de un change nombran una regla que no existe (`stock R9`). Lo que está dentro de un bloque de código no cuenta: los ejemplos van ahí. Avisa, sin fallar, cuando un módulo pasa de 150 líneas, y cuando el origen de una regla vigente nombra un change que no tiene documento en `pcdd/changes/` o un identificador que ese documento no tiene (sólo si el proyecto conserva sus changes). `pcdd doctor` avisa que hay problemas. No juzga el contenido de las reglas.

La spec viva se actualiza cuando un cambio agrega, cambia o quita una regla. Un cambio chico la actualiza sin documento de change, con el pedido en pocas palabras como origen; el riesgo y su revisión valen igual. Una regla que cambia conserva su ID. Para armarla a partir de lo ya hecho, pedile al agente «armá la spec viva de stock»: el skill `pcdd-specs` recorre los changes anteriores del módulo, contrasta cada regla con el código y los tests actuales, y deja como pregunta lo que no puede confirmar. No reescribe los changes anteriores.

La spec viva dice lo esperado; no prueba lo que el código hace hoy. Al armarla, cada regla se escribe desde lo que se ve en el código, no copiando el texto de la spec aprobada. Al leerla, el agente confirma en el código o en su test la regla de la que depende una decisión, y si el código la contradice lo informa como defecto sospechado.

## Consumo sin pasos extra: `pcdd stats`

```sh
pcdd stats                       # totales por cliente
pcdd stats --since 2026-12-01    # sesiones que terminaron desde esa fecha (UTC)
pcdd stats --change primera-feature
pcdd --json stats                # una fila por sesión, con los totales
pcdd stats --csv
```

Lee los registros que Claude Code y Codex ya guardan en tu equipo (`~/.claude/projects` y `~/.codex/sessions`, o `CLAUDE_CONFIG_DIR` y `CODEX_HOME`) y toma sólo las sesiones abiertas en este proyecto o en una de sus carpetas. No escribe nada, no envía nada y el agente no tiene que correr ningún comando para que exista el dato: `pcdd time` se quitó justamente por pedirle eso.

Cada fila es una sesión, o un subagente de Claude Code (`agent`), con sus modelos, inicio y fin, cantidad de respuestas con contadores (`requests`), llamadas a herramientas y `tokens`:

| Campo | Qué cuenta |
|---|---|
| `input` | Toda la entrada, incluida la que salió de caché y la que se escribió en caché |
| `cached_input` | La parte de `input` leída de caché |
| `cache_write` | La parte de `input` escrita en caché |
| `output` | Toda la salida, incluido el razonamiento |
| `reasoning` | La parte de `output` que fue razonamiento |

Claude Code informa la entrada nueva aparte de la caché y Codex la informa ya sumada; `pcdd stats` las lleva a la misma definición sin sumar la caché dos veces. Un contador que el proveedor no informó queda en `null` (vacío en CSV, «desconocido» en pantalla), nunca en cero, y `without_usage` dice cuántas sesiones no traían ninguno.

`changes` lista los changes del proyecto cuyo documento (`pcdd/changes/<nombre>.md`) el agente nombró en una llamada a herramienta: es un vínculo aproximado, no una medición, y una sesión puede figurar en varios. `--change` trae también a los subagentes de cada sesión vinculada, aunque no hayan nombrado el documento. Al retomar o bifurcar una sesión, Claude Code copia las respuestas anteriores al archivo nuevo: cada una se cuenta una sola vez, en la sesión más antigua. Antigravity no deja un registro de texto con contadores, así que figura como `unsupported` y su consumo no se incluye. Los clientes borran sus registros viejos según su propia configuración: para conservar una serie, exportala.

## Actualizar y recuperar

```sh
pcdd update --dry-run
pcdd update
pcdd rollback
```

`update` sincroniza los assets de la copia local del CLI con ese proyecto. No descarga versiones ni modifica otros repositorios. Para actualizar la herramienta, reemplazá su distribución local y luego previsualizá la actualización por proyecto. No existe un comando `upgrade` en v0.8.

Se rechazan archivos administrados modificados o ausentes, symlinks en rutas administradas y manifiestos incompatibles. Resolvé un conflicto explícitamente guardando tus personalizaciones en instrucciones del proyecto y restaurando la versión administrada original si decidís continuar. No hay `--force` ni merge automático.

`rollback` revierte la última instalación o actualización que cambió archivos, y se niega si alguno de esos archivos recibió modificaciones posteriores. Un `update` o `init` sin cambios no reemplaza esa reversión: si la última operación con cambios fue el `init`, `rollback` retira la instalación. Conserva documentos de changes. Las carpetas vacías pueden permanecer. Solo se mantiene una reversión, no un historial ilimitado ni desinstalador completo.

Si un proceso se interrumpe, `doctor` informa la transacción pendiente. Ejecutá `pcdd recover` para restaurar los archivos previos, no para continuar una actualización parcial. Si queda `.pcdd/lock`, verificá que el PID guardado no esté ejecutando una operación PCDD antes de borrar manualmente ese archivo. No borres locks de procesos activos. Archivos temporales `.pcdd-write-*` de procesos muertos pueden quedar; no se consideran archivos del cliente ni bloquean futuras escrituras.

La recuperación cubre interrupciones del proceso. No promete durabilidad frente a pérdida de energía, corrupción de disco o escritores externos simultáneos. Los manifiestos y journals locales no son una frontera de seguridad frente a alguien con escritura en el repositorio.

## Validación

En el repo de PCDD: `make ready`. Tests por CLI, exit code y archivos de proyectos temporales. No requieren base de datos ni acceso a red.

## Idioma y salida (v0.2)

```sh
pcdd init --lang es
pcdd init --lang en
pcdd language es
pcdd language en
pcdd language auto
pcdd language
```

`--lang` vale solo para esa ejecución. `language es/en` guarda una preferencia del usuario en `$XDG_CONFIG_HOME/pcdd/preferences.json` o `~/.config/pcdd/preferences.json`; conserva otras claves. `language auto` vuelve a detección automática. Un lock pendiente de preferencias indica una operación activa o interrumpida: verificá que no haya un proceso PCDD usando ese archivo antes de retirarlo. No se escribe configuración global durante init ni por elegir --lang.

Prioridad: opción explícita, preferencia guardada, LC_ALL, LC_MESSAGES y LANG (primera no vacía). C/POSIX no indican idioma; en macOS se consulta AppleLanguages mediante defaults con timeout. Un idioma no soportado usa español; en otros sistemas sin idioma útil también. Solo es/en están soportados inicialmente.

El idioma afecta mensajes, ayuda y errores del CLI. El núcleo, las skills, los bloques administrados de AGENTS.md/CLAUDE.md y la plantilla fuente se distribuyen siempre en inglés. El agente responde en el idioma del usuario y redacta los documentos en el idioma acordado para el proyecto; si no hay uno, usa el del usuario. Las citas y aprobaciones se conservan textualmente. El logo conserva el nombre completo en inglés; la frase inferior se traduce.

`pcdd new` crea una plantilla en inglés; el agente adapta su contenido al idioma del proyecto. El encabezado `## Tasks`, los IDs y los marcadores de tareas se mantienen porque el CLI los interpreta. La plantilla nueva usa `Continuation`; el agente también reconoce `Continuación` y las convenciones existentes. `update` no traduce ni reemplaza documentos de changes anteriores. El idioma de la conversación no se deduce de `--lang`.

La bienvenida aparece en init/update. El indicador gira solo durante operaciones reales y en terminal interactiva; no hay pausas añadidas. Salida redirigida, TERM=dumb y NO_COLOR desactivan animación. Colores automáticos solo en terminal compatible: logo cian, éxitos verdes, avisos amarillos, errores rojos y textos secundarios atenuados. NO_COLOR, TERM=dumb, salida redirigida y --json los desactivan. Las etiquetas siguen expresando el significado sin depender del color. El símbolo pasa a `>_` si la terminal no admite Unicode.

### Migración de scripts desde v0.1

La salida por defecto es humana y es la que leen los agentes: ocupa menos que el JSON para la misma respuesta. Los scripts agregan `--json`, y un agente también cuando necesita un campo que la salida normal no muestra:

```sh
pcdd init --dry-run --json
pcdd --json doctor
pcdd status primera-feature --json
```

Desde la v0.8.2 el JSON sale compacto, sin espacios después de `,` y `:`, con el mismo esquema: lo que lo lee con un parser no nota la diferencia, y ocupa cerca de un 19 % menos de tokens. Las claves y mensajes de error de máquina permanecen en inglés e independientes del idioma. Errores JSON se escriben en stdout como un único objeto `error` (code/message), con exit code no cero y sin texto adicional en stderr. Help y version también tienen envoltorio JSON al usar --json; el contenido de help está traducido. `acceptance` en status usa el código `requires_user_confirmation`. Los resultados de init/update se emiten solo cuando terminó la operación; una falla no produce un informe de éxito previo.

Se mantiene el esquema 1. La v0.11.0 reconoce el inventario de dos skills de v0.1.0/v0.2.0 y el de cuatro de v0.3.0 a v0.7.0 (incluido Antigravity desde v0.4.0); actualiza al inventario vigente de cinco skills al ejecutar `update` (también al repetir `init`). `pcdd update --dry-run` muestra los archivos nuevos sin escribir. Si ya existe un archivo no administrado en el destino de un skill nuevo, la operación se rechaza sin sobrescribirlo, incluso si su contenido coincide. `rollback` restaura el inventario anterior y retira los skills agregados, siempre que no hayan recibido modificaciones posteriores. No uses un ejecutable anterior sobre la instalación ampliada: para volver, ejecutá primero `rollback` con el CLI nuevo. Actualizar el ejecutable no modifica por sí solo proyectos anteriores.

## Empezar sin un prompt especial

Después de init, abrí una sesión nueva de un cliente compatible en la carpeta y describí tu objetivo, por ejemplo «empecemos con el proyecto» o «continuemos con la búsqueda». El agente recibe las instrucciones mediante AGENTS.md/CLAUDE.md, descubre documentos relevantes y pregunta solo por decisiones faltantes. No ejecuta trabajo automáticamente al instalar: espera tu pedido. La documentación de contexto puede tener cualquier nombre y no hace falta crear un archivo adicional de handoff. La selección y lectura efectiva depende del cliente y sigue pendiente de piloto humano completo.

## Seguir en otra sesión

Pedile al agente **«Guardá el avance para seguir en una sesión nueva»**. Guardará el punto de continuación en el documento del change, con el trabajo pendiente y la evidencia relevante, sin hacer un commit automático.

Abrí una sesión nueva en el mismo proyecto y pedile **«Continuá desde donde quedamos»**. Si hay varios changes activos, indicá cuál. El agente debe contrastar la nota con el estado actual y conservar las aprobaciones anteriores. Son instrucciones de conversación, no comandos `pcdd`.

No hace falta esperar al 90 % de contexto ni disponer de un servicio de memoria externa. La skill mantiene puntos de continuación al cerrar unidades de trabajo. Este protocolo orienta al agente; no controla el mecanismo de compactación del cliente ni garantiza que un modelo siempre lo cumpla.


## Commits con el agente

Los skills se invocan en la conversación, no como subcomandos del CLI. Después de instalar o actualizar, abrí una sesión nueva para que el cliente los descubra:

- `pcdd-commit`: «Commiteá los cambios de esta feature». Inspecciona el diff, conserva trabajo y staging ajenos, ejecuta los checks y crea una unidad coherente dentro del alcance autorizado.
- `pcdd-commit-review`: «Organizá estos cambios en commits y crealos». Presenta mensajes y archivos por intención y dependencias, y ejecuta el plan autorizado.
- «Usá pcdd-commit-review solo para proponer un plan, sin modificar Git» permite revisar sin cambiar archivos, índice ni historial.

Invocar explícitamente el skill autoriza su operación salvo que el pedido la limite a revisión. No exige confirmar otra vez lo mismo; el riesgo medio sigue requiriendo gate y una revisión acotada, y el alto, gate, revisión completa y aprobación de su resumen antes del commit. `pcdd-review` evalúa corrección y riesgos; `pcdd-commit-review` organiza el historial. Pedir un commit no autoriza push, PR ni publicación.

Los tests son proporcionales: antes de agregar uno se amplía el que ya cubre ese comportamiento, en el nivel más barato que pueda fallar por el motivo correcto. El riesgo tiene tres niveles según el efecto de una falla, no según el tipo de archivo: bajo (cosmético o interno), sin revisión; medio (alguien podría recibir un resultado equivocado que los tests no muestren), con un solo revisor; alto (grave y difícil de deshacer), con revisión de código, verificación independiente y aprobación humana. Cada proyecto puede definir los suyos en sus instrucciones. Las pruebas del verificador se descartan salvo que hayan encontrado un defecto real. Una verificación que ya pasó no se repite sobre el mismo código, dependencias, configuración y herramientas.

El núcleo prohíbe agregar `Co-Authored-By`, firmas textuales o atribuciones de IA. Se conserva la identidad Git y se respeta la firma criptográfica configurada, así como los hooks. Si el proyecto no define convención de mensajes, el valor por defecto es Conventional Commits en inglés. No hay dependencia de comandos ni rutas de otros proyectos y los skills existentes `git-commit` / `git-commit-review` no se reemplazan.


## Desarrollar PCDD con PCDD

Este repositorio tiene PCDD instalado para Codex y Claude. Abrí una sesión nueva en su carpeta para que el cliente descubra los skills. `AGENTS.md` conserva las convenciones propias; `.pcdd/core.md` define el flujo compartido y `.pcdd/config.json` configura `make ready` como gate, sin gate de base.

Usá el ejecutable de este checkout para no depender de otra versión en PATH:

```sh
cargo run -q --release -- doctor
cargo run -q --release -- --json status self-hosting
```

Las fuentes distribuibles viven en `src/pcdd_toolkit/assets/`; el código del CLI, en `src/*.rs`. El programa lleva los assets adentro: hay que compilarlo de nuevo para que `update` los use, y `cargo run` lo hace solo. Las copias de `.pcdd/core.md`, `.agents/skills/` y `.claude/skills/` son archivos administrados: no se editan a mano. Durante un cambio de instrucciones se trabaja sobre las fuentes conservando la versión instalada. Después de validar el cambio, actualizar explícitamente esta instalación dentro del alcance autorizado:

```sh
make ready
cargo run -q --release -- update --dry-run
cargo run -q --release -- update
cargo run -q --release -- doctor
```

Abrí otra sesión para cargar los skills actualizados. `doctor` comprueba la instalación contra su manifiesto, no que coincida con fuentes todavía en desarrollo; el preview de `update` muestra esa diferencia. No hay autoactualización ni un enlace que cambie silenciosamente las instrucciones mientras se desarrolla.

Los changes existentes conservan sus citas y evidencia. Los locks, journals y temporales de instalación siguen excluidos de Git, mientras que la configuración, manifiesto y snapshots forman parte de la instalación del proyecto. Autoincorporarse no autoriza commits ni publicaciones.

## Probar Antigravity

En una carpeta descartable, ejecutar desde el checkout:

```sh
cargo run -q --release -- --project /path/to/test-project init --adapters antigravity --dry-run
cargo run -q --release -- --project /path/to/test-project init --adapters antigravity
cargo run -q --release -- --project /path/to/test-project doctor
```

La carpeta debe existir. El preview no escribe. Una operación que aplica cambios puede dejar la carpeta `.pcdd/` vacía al adquirir y retirar el lock aunque después rechace un conflicto; eso no implica que se hayan instalado archivos ni se hayan sobrescrito archivos del cliente. Abrir una sesión nueva de Antigravity allí y pedir: «Sin modificar archivos, identificá las instrucciones y skills de este proyecto y explicá cómo retomarías un change y qué necesitás antes de hacer un commit de alto riesgo». Verificar descubrimiento de las cuatro skills, lectura del núcleo y distinción entre tareas completas y aceptación humana. La prueba automática del CLI no garantiza el cumplimiento de instrucciones por el agente. Para un commit de alto riesgo, el entorno debe ofrecer revisor y verificador independientes; de lo contrario, PCDD indica detener ese paso.
