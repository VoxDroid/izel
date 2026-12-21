# Security Policy

## Supported Versions

Security fixes are applied to the current release line on `main`.

| Version | Supported |
| --- | --- |
| `0.39.x` (`main`) | Yes |
| `< 0.39.0` | Best effort / upgrade recommended |

## Release Verification & Supply-Chain Integrity

- Every release tag (`vX.Y.Z`) and commit on `main` is GPG-signed (`8B45D9B35BE8C49B`).
- Official release installers (`install.sh`, `install.ps1`) enforce fail-closed SHA-256 checksum verification against `SHA256SUMS.txt`.
- Package manager git dependencies validate refs with strict allowlists and `--detach` checkout semantics, and `izel audit` checks lockfile SHA-256 integrity alongside local TOML advisories (`izel-advisories.toml`).

## Reporting a Vulnerability

Please do not report security vulnerabilities in public issues or pull requests.

Use one of these private channels:

1. Preferred: GitHub Security Advisories (Report a vulnerability).
2. Alternative: Email `izeno.contact@gmail.com`.
3. Fallback: Contact project maintainers privately through GitHub.

## What to Include

- Affected component, crate, or command path.
- Reproduction steps or proof of concept.
- Expected and actual behavior.
- Potential impact and severity estimate.
- Relevant environment details (OS, toolchain, commit/tag).

## Response Targets

- Initial acknowledgment within 3 business days.
- Triage and severity assessment within 7 business days.
- Coordinated disclosure after a fix or mitigation is validated.
