# Etiquetas

API que emite etiquetas de envío con un correo. Cada cuenta tiene un plan con un cupo de etiquetas por período.

## Cómo corre

Un solo proceso con un solo hilo atiende de a un pedido. El barrido (`Notices.sweep`) corre una vez por día. El proveedor de pagos avisa cada cobro (`billing.renewed`) y la pantalla de plan usa `billing.change_plan` y `billing.cancel`.

## Planes

Free, 100 etiquetas; Basic, 1.000; Pro, 10.000; Unlimited, sin límite. Al superar el cupo se avisa por mail; pasado cierto uso, la API rechaza las nuevas.
