# SigmaOS-timesync

Time synchronization service for SigmaOS — keeps the system clock accurate using NTP-style server pools, drift tracking, and step/slew correction policies.

## Features

- **Server Pools**: Primary, secondary, and fallback NTP server lists
- **Sync Scheduling**: Configurable poll interval with jitter
- **Drift Tracking**: Measures and records clock offset per sync
- **Correction Policies**: Step (jump) vs slew (gradual) correction
- **Timezone Support**: IANA timezone tracking alongside UTC
- **JSON Persistence**: State under `$XDG_STATE_HOME/sigmaos/timesync.json`

## CLI

```
sigmaos-timesync status
sigmaos-timesync servers
sigmaos-timesync add-server <host> [pool]
sigmaos-timesync remove-server <host>
sigmaos-timesync sync            # force a sync cycle
sigmaos-timesync set-interval <seconds>
sigmaos-timesync set-timezone <iana-name>
sigmaos-timesync set-policy <step|slew>
sigmaos-timesync enable | disable
sigmaos-timesync path
```

## Build & Test

```sh
cargo build
cargo test
```

## What's next

- Harden edge cases, extend differential tests against the reference behavior, and wire the component into the ISO image / dependent suites.
- Agent entry points: `AGENTS.md` (rules), `STATUS.md` (current state + fleet connections), `COMPONENT.toml` (contract), `wiki/` (full docs).

## See Also

- [SigmaOS-timer](https://github.com/AaryanSinghChauhan09/SigmaOS-timer) — SigmaOS integration for GNOME Timer: package management, config deployment, and CLI helpers.
- [SigmaOS-system-services](https://github.com/AaryanSinghChauhan09/SigmaOS-system-services) — system-services — SysV init script catalog and status
