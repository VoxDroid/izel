# Security Policy

## Supported Versions

Security fixes are applied to the current release line on `main`.

| Version | Supported |
| --- | --- |
| `0.114.x` (`main`) | Yes |
| `< 0.114.0` | Best effort / upgrade recommended |

## Release Verification & Supply-Chain Integrity

- Release tags (`vX.Y.Z`) and release commits on `main` are GPG-signed (`8B45D9B35BE8C49B`, full fingerprint `D378 0016 4E54 43B7 0081 AEB9 8B45 D9B3 5BE8 C49B`), and each GitHub Release publishes a combined `SHA256SUMS.txt`.
- Official release installers (`install.sh`, `install.ps1`) enforce fail-closed SHA-256 checksum verification against `SHA256SUMS.txt`.
- Package manager git dependencies validate refs with strict allowlists and `--detach` checkout semantics, and `izel audit` checks lockfile SHA-256 integrity alongside local-file-only TOML advisories (`izel-advisories.toml`; no hosted upstream advisory database is queried yet).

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

## Verifying Signed Releases & Checksums

Release tags and release commits are GPG-signed with key `8B45D9B35BE8C49B` (`D378 0016 4E54 43B7 0081 AEB9 8B45 D9B3 5BE8 C49B`), and every GitHub Release includes a combined `SHA256SUMS.txt`:

```bash
# Verify a signed release tag
git tag -v v0.114.0

# Verify a downloaded release archive against SHA256SUMS.txt
sha256sum -c SHA256SUMS.txt --ignore-missing
```
