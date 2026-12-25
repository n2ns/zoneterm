# SSH hosts

Choose **File → Connect to SSH Host** to list the hosts in `~/.ssh/config`, including files it includes. Names on one `Host` line that has a `HostName` share an entry, unless other settings apply to only some of them, and code hosting sites such as `github.com` are left out. Pick one to connect, then choose a folder on it. The folder opens as a workspace in the same window, next to those of WSL and other hosts. The status bar shows the location of the selected workspace.

In the folder picker, click the name at the left of the address bar to list every location. Pick one to browse it. A connected host needs no other login. Pick **Connect to SSH Host…** to connect to another host.

You can also pass `ssh:` and the host name to the program. It connects and asks for a folder, unless you add an absolute path, as in `'ssh:my-server' '/srv/app'`.

## SSH configuration

N2N connects by itself and runs the installed `ssh -G` only to read the configuration for the host. It uses the host name, port, user, identity files, agent, `known_hosts`, `StrictHostKeyChecking`, `HashKnownHosts`, `RevokedHostKeys`, `HostKeyAlias`, `UserKnownHostsFile`, `GlobalKnownHostsFile`, `IdentitiesOnly`, `IdentityAgent`, `PreferredAuthentications` and `ConnectTimeout` settings. Other options, such as port forwarding, have no effect. A list of revoked keys must be a text file, because N2N does not read the binary format of `ssh-keygen -k`. N2N refuses hosts that use `ProxyJump` or `ProxyCommand`, which are not supported yet. It does not use host certificates.

## Connect and log in

- **First connection.** N2N shows the fingerprint of the server's key. Compare it with the one from the host's administrator before you trust it. N2N then records the key in `known_hosts`. With `StrictHostKeyChecking` set to `accept-new` or `no`, it records a new key without asking. With `yes`, it refuses an unknown host.
- **Changed key.** A reinstalled server has a new key. N2N shows the old and the new fingerprint, and you decide whether to update the key or cancel. No password is sent before that. This applies with `StrictHostKeyChecking no` too. **Update Key and Connect** replaces the old key of this host in `known_hosts`, keeps the records of other hosts and goes on with the login. N2N refuses a changed key if it is revoked, if `StrictHostKeyChecking` is `yes`, or if the old key is in a file of the system, which N2N does not edit. If another N2N window records a different key during confirmation, reconnect to review the new record.
- **Login.** N2N tries the SSH agent and your identity files, asking for the passphrase of an encrypted key, then asks for a password or a verification code when the server wants one. Each question names its host. It keeps passwords and unlocked keys in memory until the window closes and never saves them. Questions that the server asks itself, such as a verification code, come again with every login.
- **Keys.** Add hardware keys to the agent with `ssh-add`. An encrypted key that is not in OpenSSH format needs its `.pub` file beside it.
- **More sessions.** The terminals of a host share one connection. When the server allows no more sessions on it (10 by default in OpenSSH), N2N logs in again, which can ask for another verification code.
- **Lost connection.** The last output stays readable. Click **Reconnect** in any disconnected terminal to log in once and start a new shell in each disconnected terminal of that host. Other hosts are not affected. When session restore is on, a terminal whose AI client was running resumes the same session instead. N2N does not run earlier commands again.
- **Next start.** The saved layout includes SSH workspaces. N2N logs in to a host when you first show one of its terminals, not before.

## The helper on the host

On hosts that run x86-64 Linux and on Macs with Apple silicon (Intel Macs instead when N2N itself runs on an Intel Mac), N2N also browses folders, previews files, follows `cd`, detects and installs AI clients, shows their status and restores their sessions, as with WSL. Which AI clients work depends on the system and login shell of the host, see [ai-clients.md](ai-clients.md#support-by-location). For this, N2N copies a helper of about 4 MB to `~/.n2n-server` on the host at the first login and after an update that changes the helper. The helper runs as your user and only while N2N is connected. If the host has another system, or the copy fails, terminals open as plain shells without these features, in the home directory or a folder you used before. The copy may take two minutes, which needs an upload speed of about 16 KB/s. On a slower link, a terminal with a saved AI session stays disconnected.

You can delete `~/.n2n-server` when N2N is not connected. The next login copies the helper again. [architecture.md](architecture.md#n2n-server) describes how it works.

## Limits

Terminals on SSH hosts do not accept dropped files yet. Once the server accepts the terminal command, its startup script must signal readiness within 15 seconds, with at most 64 KiB of output before that signal. **Send to Active Terminal** in Explorer works. Programs on an SSH host can copy to your clipboard but cannot read it. The AI settings, including automatic approval, apply to SSH hosts too.
