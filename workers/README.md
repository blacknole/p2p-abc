# workers — created with TASK 006 / ADR-008

Isolated document-processing workers (`pdf-inspector`, `pdf-rebuilder`,
`epub-validator`) will live here as separate processes with no network and
no general filesystem access (handbook §24–§26).

Nothing exists yet: the sandboxing model per platform must be decided in
ADR-008 before any worker is built.
