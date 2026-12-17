# apps/desktop — deferred to TASK 001b

The Tauri 2 + React + TypeScript (strict) desktop shell is **TASK 001b** in
`DEVELOPMENT_TASKS.md`. It is deliberately not scaffolded in TASK 001
because it needs current registry versions verified and a desktop session to
prove "the app starts".

Acceptance for 001b: frontend builds; one `ping` application command proves
the frontend → application path; `tauri build --debug` runs in CI on
Linux/macOS/Windows; chosen versions recorded in an ADR.
