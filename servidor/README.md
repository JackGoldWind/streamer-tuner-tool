# Receptor de resultados · Results receiver

**Español.** Recibe lo que comparten los usuarios de Streamer Tuner Tool que han aceptado. Funciona en Cloudflare Workers con una base de datos D1. No guarda nombres ni direcciones de internet.

**English.** Receives what Streamer Tuner Tool users who agreed to share send. It runs on Cloudflare Workers with a D1 database. It stores no names or internet addresses.

| Archivo · File | |
|---|---|
| `receptor.js` | Comprueba, guarda, borra y resume · Validates, stores, deletes and summarises |
| `esquema.sql` | Tablas · Tables |
| `migracion-0.16.sql` | De la base de la 0.15 a la 0.16 · From the 0.15 database to 0.16 |
| `migracion-0.28.sql` | De la base de la 0.16 a la 0.28.3 · From the 0.16 database to 0.28.3 |
| `publicar-datos.mjs` | Lo usa la acción de GitHub para la rama `datos`: `resultados.json` y la página `README.md` · Used by the GitHub action for the `datos` branch |
| `direccion.txt` | Dirección del receptor; vacía = función apagada · Receiver address; empty = feature off |
| `local.mjs` | Receptor de prueba en este PC · Test receiver on this PC |

```
npm run test:servidor
npx wrangler d1 create streamer-tuner-resultados
npx wrangler d1 execute streamer-tuner-resultados --remote --file esquema.sql
npx wrangler deploy
```
