# workers — isolated document processing

`pdf-inspector` lives here as its own binary (workspace member
`workers/pdf-inspector`), shipped with the desktop app as a Tauri
sidecar (`externalBin`). It reads one untrusted document from stdin
and writes extracted metadata (or a normalized PDF with
`--normalize`) as JSON/bytes to stdout: no network, no filesystem
access beyond stdin/stdout, empty environment, temp-dir CWD, size
caps and a wall-clock timeout (see `abc-library` worker spawning and
ADR-008 for the sandbox roadmap).
