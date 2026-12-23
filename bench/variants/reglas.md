# Reglas del negocio

Lo que rige hoy en los pedidos.

1. Cada token pertenece a un comercio y tiene un rol. Un token desconocido recibe 401.
2. El dueño (owner) lee y escribe. El visor (viewer) sólo lee: cualquier escritura suya recibe 403.
3. Un pedido de otro comercio se comporta como si no existiera: 404, con el mismo mensaje que un pedido inexistente.
4. El total es la suma de cantidad por precio de todas las líneas, con el descuento porcentual aplicado sobre esa suma y un solo redondeo al final, mitades hacia arriba.
5. La misma clave de idempotencia del mismo comercio devuelve el mismo pedido; con datos distintos recibe 409. Otro comercio puede usar la misma clave.
6. Cancelar un pedido ya cancelado recibe 409. El resumen cuenta abiertos y cancelados y suma sólo los abiertos.
7. El visor ve el estado de los pedidos pero no sus importes.
8. Los importes se muestran con dos decimales y punto decimal (12.50) en el recibo, el resumen diario y el CSV.
