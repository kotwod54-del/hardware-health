# Hardware Health

[![CI](https://github.com/kotwod54-del/hardware-health/actions/workflows/ci.yml/badge.svg)](https://github.com/kotwod54-del/hardware-health/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

A local-first desktop dashboard for monitoring hardware and system telemetry. Built with Rust and egui, with English and Russian UI.

## Features

- **Processor:** model, aggregate and per-core utilization, frequency, logical core count, and a two-minute load history.
- **Graphics:** NVIDIA GPU utilization, temperature, power, and VRAM usage through NVML when available, with VRAM-pressure status.
- **Memory:** RAM usage and availability, page-file usage, recent history, resource-pressure status, and optional Windows standby-cache cleanup.
- **System:** OS and kernel versions, host name, architecture, uptime, and per-volume storage usage. Volumes with the least free space appear first and show capacity-pressure status.
- **Support summary:** one-click, review-before-sharing clipboard summary that excludes the computer name and storage paths.
- Manual refresh, explicit unavailable-sensor states, and a responsive interface.

## Support and limitations

Windows is the primary target. Other operating systems may work, but sensor availability and UI support can vary. NVIDIA telemetry requires a compatible NVIDIA driver with NVML support; AMD and Intel GPU telemetry is not currently integrated.

CPU temperature is not currently provided by a sensor backend. The thermal status is therefore unknown when the reading is unavailable. Thermal and resource-pressure statuses describe current reported telemetry only: they do not measure silicon wear, drive SMART health, or predict component lifetime. Storage figures show capacity and free space, not drive SMART health.

Standby-cache cleanup is Windows-only, requires explicit confirmation, and needs the Windows `SeProfileSingleProcessPrivilege`. Hardware Health enables that privilege when Windows grants it; otherwise, run the application as an administrator. The action does not close applications or free memory actively used by them; clearing cache may temporarily slow the system.

## Build and run

Install the stable Rust toolchain, including `rustfmt` and `clippy`, then run these commands from the workspace root:

```powershell
cargo run -p hardware-health
```

Build an optimized executable:

```powershell
cargo build --release -p hardware-health
```

The application works without NVML; unsupported GPU telemetry is shown as unavailable.

## Development checks

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

GitHub Actions runs formatting, Clippy, tests, and a release build on Windows for pushes and pull requests.

## Privacy

Hardware and system readings are collected locally for display. The application does not upload telemetry. The copied support summary excludes the computer name and storage paths, but you should still review it before sharing. When reporting an issue, remove usernames, serial numbers, private file paths, and other personal information from screenshots or logs.

## Contributing

Bug reports, feature requests, and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) and use the issue templates where possible.

## License

This project is distributed under the MIT License. See [LICENSE](LICENSE).
