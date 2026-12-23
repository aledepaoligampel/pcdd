# Tienda

Pedidos de varios comercios, en memoria.

## Cómo corre

Un solo proceso con 16 hilos atiende a todos los comercios: varias personas de un mismo comercio cargan pedidos a la vez. El comercio más grande llega a 20.000 pedidos por día. El panel vuelve a pedir sus datos cada pocos segundos, y cada respuesta tiene que tardar menos de un segundo.
