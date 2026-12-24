---
name: n2n-terminal-package
description: Build or verify N2N Terminal Windows installers and macOS app bundles, or install a requested local package. Use for packaging and installation work. Ordinary development builds, UI tests and AI CLI installation use other workflows.
---

# N2N Terminal packaging

Run the platform script from the repository root. Read the application version from the root [Cargo.toml](../../../Cargo.toml). Use the requested checkout and keep the lockfile intact.

Packaging ends with a verified artifact. Install, launch, uninstall, publish, or change signing credentials only within the user's requested scope. Preserve settings, layouts, shell startup files and AI configuration. Use the [test skill](../n2n-terminal-test/SKILL.md) for any requested regression tests or monitor checks.

## Windows x64

- Follow the [build prerequisites](../../../docs/development.md#build-on-windows). Run `& .\windows\build-installer.ps1` in PowerShell. The [script](../../../windows/build-installer.ps1) locates Inno Setup, builds the Release executable and prints the installer path. Keep file selection and per-user setup policy in [setup.iss](../../../windows/setup.iss).
- Verify a successful compiler exit and a nonempty versioned setup executable in Cargo's `installer` output directory. Report the full path and signing status.
- When local installation is requested, use that exact setup executable under the intended user. For unattended setup use `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /NOCLOSEAPPLICATIONS /NORESTARTAPPLICATIONS` and wait for exit code zero. Respect running sessions and close prompts.
- Verify the current user's uninstall registration and Start menu shortcut. Compare installed `n2n-terminal.exe`, `conpty.dll` and `OpenConsole.exe` hashes to the build. For a requested launch, start the shortcut and verify the process path matches its target.

## macOS

- Use an authorized Mac and the [Mac prerequisites](../../../docs/macos.md#building-and-testing-on-the-mac). Run [`sh macos/bundle.sh`](../../../macos/bundle.sh) for Release. The script replaces the generated bundle in the selected build profile.
- Check `codesign --verify --strict "target/release/N2N Terminal.app"` and compare `CFBundleShortVersionString` in Contents/Info.plist with the Cargo version. The bundle is ad hoc signed for local use. A distributable, notarized package requires a separate workflow.
- For a requested preview, open the verified bundle in the logged-in desktop session and confirm the executable path and visible window. Installing into Applications is a separate action.
