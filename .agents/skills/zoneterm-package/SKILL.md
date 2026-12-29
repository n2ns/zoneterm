---
name: zoneterm-package
description: Build or verify ZoneTerm Windows installers, macOS app bundles and Linux AppImages, or install a requested local package. Use for packaging and installation work. Ordinary development builds, UI tests and AI CLI installation use other workflows.
---

# ZoneTerm packaging

Run the platform script from the repository root. Read the application version from the root [Cargo.toml](../../../Cargo.toml). Use the requested checkout and keep the lockfile intact.

Packaging ends with a verified artifact. Install, launch, uninstall, publish, or change signing credentials only within the user's requested scope. Preserve settings, layouts, shell startup files and AI configuration. Use the [test skill](../zoneterm-test/SKILL.md) for any requested regression tests or monitor checks.

## Windows x64

- Follow the [build prerequisites](../../../docs/development.md#build-on-windows). Run `& .\windows\build-installer.ps1` in PowerShell. The [script](../../../windows/build-installer.ps1) locates Inno Setup, builds the Release executable and prints the installer path. Keep file selection and per-user setup policy in [setup.iss](../../../windows/setup.iss).
- From WSL, run the script on Windows without a clone there. Export the commit with `git archive <commit> | tar -x -C <directory>` to a new directory in the Windows `%TEMP%`, reached under `/mnt/c`. Start the script there through `/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe -NoProfile -ExecutionPolicy Bypass`, because `powershell.exe` may not be on `PATH`. Write the output to a file. Delete the export and the target directory after the installation. If only the package was requested, first move the installer to a lasting place.
- Keep the path of Cargo's target directory under 50 characters, for example with `$env:CARGO_TARGET_DIR = "$env:TEMP\zt"`. The nested build of n2n-server adds about 200 characters, and the MSVC linker stops with `LNK1104` when a path exceeds the Windows limit of 260.
- Verify a successful compiler exit and a nonempty versioned setup executable in Cargo's `installer` output directory. Report the full path and signing status.
- When local installation is requested, use that exact setup executable under the intended user. For unattended setup use `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /NOCLOSEAPPLICATIONS /NORESTARTAPPLICATIONS` and wait for exit code zero. It also creates a desktop shortcut, unless `/MERGETASKS=!desktopicon` is added. Upgrades keep the earlier choice. Respect running sessions and close prompts.
- Verify the current user's uninstall registration and the Start menu and desktop shortcuts. Compare installed `zoneterm.exe`, `conpty.dll` and `OpenConsole.exe` hashes to the build. For a requested launch, start the shortcut and verify the process path matches its target.

## macOS

- Use an authorized Mac and the [Mac prerequisites](../../../docs/macos.md#building-and-testing-on-the-mac). Run [`sh macos/bundle.sh`](../../../macos/bundle.sh) for Release. The script replaces the generated bundle in the selected build profile.
- Check `codesign --verify --strict "target/release/ZoneTerm.app"` and compare `CFBundleShortVersionString` in Contents/Info.plist with the Cargo version. The bundle is ad hoc signed for local use. A distributable, notarized package requires a separate workflow.
- For a requested preview, open the verified bundle in the logged-in desktop session and confirm the executable path and visible window. Installing into Applications is a separate action.

## Linux x86-64

- Follow the [build prerequisites](../../../docs/linux.md#building). Run [`sh linux/appimage.sh`](../../../linux/appimage.sh). The [development guide](../../../docs/development.md#linux-appimage) describes the output, the pinned tools and the glibc check. To update a tool, change its version and checksum together.
- Verify a successful exit and a nonempty versioned image in Cargo's `appimage` output directory. In an empty temporary directory, run the image with `--appimage-extract` and compare `usr/bin/zoneterm` with the build. Check that `ldd` finds every library and that the required glibc matches [linux.md](../../../docs/linux.md#appimage). Report the full path, and that the image is not signed.
- For a requested preview, start the image with a temporary `XDG_CONFIG_HOME`. Without FUSE add `--appimage-extract-and-run`. In a terminal of the window, `env` must show no `APPDIR`, `APPIMAGE`, `ARGV0` or `OWD`, and `ls -l /proc/self/fd` nothing in the mounted image. On X11, `xprop _NET_WM_ICON WM_CLASS` shows the icon and the class `zoneterm`.
