# Security policy

## Reporting a vulnerability

Report vulnerabilities privately through [GitHub's private vulnerability reporting](https://github.com/n2ns/zoneterm/security/advisories/new). Do not open a public issue or pull request.

Include the version or commit, the operating system, the steps to reproduce the problem and what an attacker gains.

## Supported versions

Only the latest release and the `main` branch receive fixes.

## Scope

Reports about these areas are especially useful:

- Output of a program or an SSH host that runs commands, reads files or the clipboard, or changes which AI session ZoneTerm resumes.
- SSH host key checks, login secrets, and the helper that ZoneTerm installs on hosts.
- Folders, file names or previewed files that run code when they are only opened or viewed.
- AI clients that start with automatic approval although the user turned it off or has not decided yet.

These work as intended:

- Actions of an AI client after the user turned on [automatic approval](docs/ai-clients.md#automatic-approval) for it.
- Programs that read the clipboard after the user [allowed it](docs/user-guide.md#text-in-a-terminal).
