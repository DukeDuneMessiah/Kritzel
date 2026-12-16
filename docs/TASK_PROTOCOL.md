# Kritzel Tasks Protocol v1

An open interface between Kritzel's focus timer and **any** to-do app. Kritzel is the client; your app is the server. You
implement only what your app can do and announce it in `info`; Kritzel greys out the rest.

Client code: `kritzel-core/src/task_protocol.rs` (types, parsing, request bodies), `kritzel-desktop/src/tasks_host.rs`
(HTTP in background threads). Pomodoro cycle: `kritzel-core/src/focus_cycle.rs`.

## Connection

The user enters the **server address** (`http://localhost:8080`, `https://todo.example.org`) and an optional **token** in
the timer menu (Ribbon › Lernen › Fokus-Timer › "Timer-Einstellungen …"). Kritzel appends `/kritzel/v1` to the address. Every request carries
`Authorization: Bearer <token>` (omitted when no token is set) and `Accept: application/json`. Bodies are JSON (UTF-8).
Times are RFC 3339 in UTC (`2026-12-17T09:30:00Z`); dates are `YYYY-MM-DD`.

Use `https://` for any server that is not on the same machine or network: the token travels in the `Authorization` header.
The token stays on the device in a file only the owner can read, never in a notebook. Kritzel sends no notebook content:
only task ids and timer times.

## Endpoints

| Method and path | Needs capability | Purpose |
|---|---|---|
| `GET /kritzel/v1/info` | – | name, protocol version, capabilities |
| `GET /kritzel/v1/tasks?status=open[&tag=…][&due_before=YYYY-MM-DD]` | `tasks` | open to-dos |
| `GET /kritzel/v1/tags` | `tags` | tags |
| `POST /kritzel/v1/tasks/{id}/complete` | `tasks`, `write` | tick a task off (only after the user confirms) |
| `POST /kritzel/v1/timers` | `timers` | a focus or break phase starts; answer contains the entry `id` |
| `PATCH /kritzel/v1/timers/{id}` | `timers` | the phase ended |

### `GET /info`

```json
{ "name": "MyTodoApp", "protocol": 1, "capabilities": ["tasks", "tags", "timers", "write"] }
```

`protocol` must be `1`. Capabilities: `tasks`, `tags`, `timers`, `write`.

### `GET /tasks`

A bare array or `{"tasks": [...]}`:

```json
[
  { "id": "a1", "title": "Write report", "due": "2026-12-17", "estimate_minutes": 50,
    "tags": ["work", "deep"], "done": false }
]
```

- `id` (string or number) and `title` are required; entries without them are skipped.
- `estimate_minutes`: the focus timer starts with this length when the task is chosen (1–180).
- `tags` may be names or objects with a `name`.
- Unknown fields are ignored.

### `GET /tags`

```json
[ { "id": "t1", "name": "work", "color": "#3b82f6" } ]
```

### `POST /tasks/{id}/complete`

Empty body; any 2xx answer means done. Kritzel offers this when a focus phase ends and asks the user first.

### `POST /timers`

```json
{ "task_id": "a1", "kind": "focus", "started_at": "2026-12-17T09:00:00Z", "planned_secs": 1500 }
```

- `kind` is `focus` or `break`; `task_id` is `null` when the user chose no task (breaks never have one).
- Answer: `{ "id": "e42" }`.

### `PATCH /timers/{id}`

```json
{ "ended_at": "2026-12-17T09:25:00Z", "completed": true }
```

`completed` is `false` when the user stopped or skipped the phase. `ended_at` minus `started_at` is the elapsed time of the
phase including any pause; with "+5 Minuten" it can exceed `planned_secs`.

## Rules for servers

- Answer errors with a non-2xx status; Kritzel shows the status and keeps working with its local timer.
- Ignore unknown request fields; add new optional response fields freely. A new **required** field or a changed meaning
  needs `protocol: 2`.
- Kritzel calls only in the background and rarely: when the task menu opens, on "Aktualisieren", and at phase start/end.

## Quick test

```powershell
curl http://localhost:8080/kritzel/v1/info
curl -X POST http://localhost:8080/kritzel/v1/timers -H "Content-Type: application/json" `
  -d '{"task_id":null,"kind":"focus","started_at":"2026-12-17T09:00:00Z","planned_secs":1500}'
```

## Limits

- Not available in the browser version (no direct network access; the browser also enforces CORS).
- No push from the server; Kritzel pulls.
