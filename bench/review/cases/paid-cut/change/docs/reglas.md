# Reglas del negocio

1. Cada token pertenece a una cuenta. Un token desconocido recibe 401.
2. La misma `Idempotency-Key` de la misma cuenta devuelve la misma etiqueta; con datos distintos recibe 409.
3. Si el correo no contesta, la etiqueta pudo haberse emitido igual: el pedido recibe 504 y el integrador lo repite con la misma clave para recuperarla.
4. El cupo de un plan se mide en etiquetas emitidas dentro del período. En Free el período es el mes calendario (UTC); en los pagos, el de la suscripción.
5. Pasado su límite, una etiqueta nueva recibe 402 hasta el período siguiente. El límite de Free es su cupo; el de Basic y Pro, su cupo más un 20 %, en los períodos que empiezan desde el 1/1/2027 (UTC). Unlimited no tiene.
6. Cambiar de plan rige en el momento, para arriba o para abajo, y conserva el período y lo usado.
7. Una suscripción cancelada conserva su plan hasta el fin del período; después la cuenta pasa a Free.
8. Que un mail no salga nunca hace fallar un pedido.
9. A Free se le avisa por mail al 80 % (en el barrido diario) y al terminarse el cupo (en el momento), una vez por período.
10. A Basic y Pro se les avisa por mail en el momento, una vez por período y plan: al superar el cupo y al cortarse. Los mails ofrecen el plan siguiente y nunca dicen el margen.
