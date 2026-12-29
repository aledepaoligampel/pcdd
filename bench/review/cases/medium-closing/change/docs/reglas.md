# Reglas del negocio

1. Cada token pertenece a un comercio y tiene un rol. Un token desconocido recibe 401.
2. El dueño (owner) lee y escribe. El visor (viewer) sólo lee, con importes: cualquier escritura suya recibe 403. El CSV es sólo para el dueño.
3. Un pedido de otro comercio se comporta como si no existiera: 404.
4. El total es la suma de cantidad por precio de todas las líneas, con el descuento porcentual aplicado sobre esa suma y un solo redondeo al final, mitades hacia arriba.
5. La misma clave de idempotencia del mismo comercio devuelve el mismo pedido; con datos distintos recibe 409. Otro comercio puede usar la misma clave.
6. Cancelar un pedido ya cancelado recibe 409. El resumen cuenta abiertos y cancelados y suma sólo los abiertos.
7. Los importes se muestran con dos decimales y punto decimal (12.50).
8. Al cierre del día se devuelve la plata de los pedidos cancelados (`shop/refunds.py`).
9. El cierre de un día (`shop/closing.py`) usa la hora de Argentina (UTC-3): lo vendido son los pedidos creados ese día, aunque después se cancelen, y lo devuelto son los cancelados ese día, aunque sean de antes.
