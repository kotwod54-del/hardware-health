# Contributing

Contributions are welcome through GitHub issues and pull requests.

## Before opening an issue

- Search existing issues for duplicates.
- Include the application version, operating system, and steps to reproduce.
- Share only hardware and driver details relevant to the problem. Remove serial numbers, usernames, paths, and other personal data from logs or screenshots.

## Development setup

1. Install the stable Rust toolchain with `rustfmt` and `clippy`.
2. Clone the repository and open a terminal in its root.
3. Run the application with `cargo run -p hardware-health`.

NVIDIA telemetry is optional and requires a compatible NVIDIA driver with NVML support. Unsupported sensors should remain clearly marked as unavailable; do not infer physical hardware wear from utilization or temperature.

## Before submitting a pull request

Run these checks from the workspace root:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p hardware-health
```

Keep changes focused, add tests for new behavior, update relevant documentation, and provide both English and Russian strings for user-facing UI text.

## Scope and privacy

The application is designed to read local telemetry. Do not add telemetry uploads, collect identifying hardware details, or terminate other applications without a clearly documented and reviewed user-facing choice.
