# GA-E003 live probe: showcase-stack

Recipe `showcase-stack` at 7307160, from a clean state (`showcase down` first).

- `showcase up`: exit 0; 3 containers running (db, api, storage).
- Drive `curl -sf localhost:3000/users?limit=1`: HTTP 200, body in `users-limit-1.json`.
- Seeded resources served: organizations 2, users 3, tickets 3.
- `showcase down`: exit 0; 0 containers of project `gpui-admin-showcase` remain.
