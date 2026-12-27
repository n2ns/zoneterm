# SSH hosts

Choose **File → Connect to SSH Host** to list the hosts in `~/.ssh/config`, including files it includes. Names on one `Host` line that has a `HostName` share an entry, unless other settings apply to only some of them, and code hosting sites such as `github.com` are left out. Pick one to connect, then choose a folder on it. The folder opens as a workspace in the same window, next to those of WSL and other hosts. The status bar shows the location of the selected workspace.

In the folder picker, click the name at the left of the address bar to list every location. Pick one to browse it. A connected host needs no other login. Pick **Connect to SSH Host…** to connect to another host.

You can also pass `ssh:` and the host name to the program. It connects and asks for a folder, unless you add an absolute path, as in `'ssh:my-server' '/srv/app'`.

## SSH configuration

ZoneTerm connects by itself and runs the installed `ssh -G` only to read the configuration for the host. It uses the host name, port, user, identity files, agent, `known_hosts`, `StrictHostKeyChecking`, `HashKnownHosts`, `RevokedHostKeys`, `HostKeyAlias`, `UserKnownHostsFile`, `GlobalKnownHostsFile`, `IdentitiesOnly`, `IdentityAgent`, `PreferredAuthentications`, `ConnectTimeout`, `ProxyJump` and `ProxyCommand` settings. Other options, such as port forwarding, have no effect. A list of revoked keys must be a text file, because ZoneTerm does not read the binary format of `ssh-keygen -k`. It does not use host certificates.

### Jump hosts and proxy commands

- **`ProxyJump`.** ZoneTerm logs in to each jump host and goes on from there, through as many as the setting and the configuration of the jump hosts name. It checks the key of every server with the settings of that server, and a question names the jump host that asks. A jump host stays connected for the other hosts behind it and for its own terminals. It must allow TCP forwarding, but needs no shell. ZoneTerm refuses jump hosts that lead back to themselves.
- **`ProxyCommand`.** The command runs on this computer, on macOS and Linux with your `SHELL` and on Windows without a shell, as in OpenSSH. It cannot ask you anything, so give it what it needs to log in, for example through the agent. If the connection fails, ZoneTerm shows the last lines the command printed as an error. `ConnectTimeout`, 15 seconds by default, includes the time the command needs. ZoneTerm refuses `ProxyUseFdpass`, and host names with characters that a shell would interpret.

## Connect and log in

- **First connection.** ZoneTerm shows the fingerprint of the server's key. Compare it with the one from the host's administrator before you trust it. ZoneTerm then records the key in `known_hosts`. With `StrictHostKeyChecking` set to `accept-new` or `no`, it records a new key without asking. With `yes`, it refuses an unknown host.
- **Changed key.** A reinstalled server has a new key. ZoneTerm shows the old and the new fingerprint, and you decide whether to update the key or cancel. No password is sent before that. This applies with `StrictHostKeyChecking no` too. **Update Key and Connect** replaces the old key of this host in `known_hosts`, keeps the records of other hosts and goes on with the login. ZoneTerm refuses a changed key if it is revoked, if `StrictHostKeyChecking` is `yes`, or if the old key is in a file of the system, which ZoneTerm does not edit. If another ZoneTerm window records a different key during confirmation, reconnect to review the new record.
- **Login.** ZoneTerm tries the SSH agent and your identity files, asking for the passphrase of an encrypted key, then asks for a password or a verification code when the server wants one. Each question names its host. It keeps passwords and unlocked keys in memory until the window closes and never saves them. Questions that the server asks itself, such as a verification code, come again with every login.
- **Keys.** Add hardware keys to the agent with `ssh-add`. An encrypted key that is not in OpenSSH format needs its `.pub` file beside it.
- **More sessions.** The terminals of a host share one connection. When the server allows no more sessions on it (10 by default in OpenSSH), ZoneTerm logs in again, which can ask for another verification code.
- **Lost connection.** The last output stays readable. Click **Reconnect** in any disconnected terminal to log in once and start a new shell in each disconnected terminal of that host. Other hosts are not affected. When session restore is on, a terminal whose AI client was running resumes the same session instead. ZoneTerm does not run earlier commands again.
- **Next start.** The saved layout includes SSH workspaces. ZoneTerm logs in to a host when you first show one of its terminals, not before.

## The helper on the host

On hosts that run x86-64 Linux and on Macs with Apple silicon (Intel Macs instead when ZoneTerm itself runs on an Intel Mac, and ARM64 Linux too when it runs there), ZoneTerm also browses folders, previews and [edits](user-guide.md#editing-a-file) files, follows `cd`, detects and installs AI clients, shows their status and restores their sessions, as with WSL. Which AI clients work depends on the system and login shell of the host, see [ai-clients.md](ai-clients.md#support-by-location). For this, ZoneTerm copies a helper of about 4 MB to `~/.n2n-server` on the host at the first login and after an update that changes the helper. The helper runs as your user and only while ZoneTerm is connected. If the host has another system, or the copy fails, terminals open as plain shells without these features, in the home directory or a folder you used before. The copy may take two minutes, which needs an upload speed of about 16 KB/s. On a slower link, a terminal with a saved AI session stays disconnected.

You can delete `~/.n2n-server` when ZoneTerm is not connected. The next login copies the helper again. [architecture.md](architecture.md#n2n-server) describes how it works.

## Dropped files

Drop files of this computer on a terminal to copy them to its host and insert their quoted paths there. You press Enter yourself. The copies go to `~/.cache/zoneterm/drops`, each in a private folder of its own, so a file keeps its name and never replaces another one. When you drop files later, the helper removes copies older than 30 days. One drop can hold up to 100 MiB and no folders. Without the helper, dropping files does not work.

## Limits

Once the server accepts the terminal command, its startup script must signal readiness within 15 seconds, with at most 64 KiB of output before that signal. **Send to Active Terminal** in Explorer works. Programs on an SSH host can copy to your clipboard but cannot read it. The AI settings, including automatic approval, apply to SSH hosts too.
