# The bridge sees pipes, so the fixture owns the private directory and its cleanup.
set -e
home=$(mktemp -d /tmp/n2n-path.XXXXXXXXXX)
trap 'rm -rf -- "$home"' EXIT
export HOME="$home" SHELL=/bin/bash HISTFILE=/dev/null WSL_INTEROP=enabled
unset ZDOTDIR N2N_PTY_TOKEN PROMPT_COMMAND ENV POSIXLY_CORRECT POSIX_PEDANTIC
bridge=${N2N_BRIDGE:?missing ZoneTerm bridge}
eval "$bridge"
n2n_dir="$home/integration"
mkdir "$n2n_dir"
prepare_integrations

win=/mnt/c/Windows
ps=$win/System32/WindowsPowerShell/v1.0
ln -s "$win/System32" "$home/system link"
export EXPECTED="/usr/bin:/bin:$home/system link:$win:$ps"
cat > "$home/.bash_profile" <<'PROFILE'
shopt -q login_shell && [[ ! -o posix ]] || exit 1
[[ -z ${profile_loaded-} && -z ${N2N_SAVED_ENV+x} ]] || exit 1
profile_loaded=1
export PATH="/usr/bin:/bin:$HOME/system link"
PROFILE
printf '%s\n' 'exit 1' > "$home/.bash_login"
printf '%s\n' 'exit 1' > "$home/.profile"
check='[ "$PATH" = "$EXPECTED" ] || { echo "unexpected PATH: $PATH" >&2; exit 1; }'
(login_shell -ilc "$check"' && [ "$1" = "with spaces" ]' n2n-launch "with spaces")

# Bash invoked as sh enters POSIX mode locally. Its child must still read .bash_profile.
ln -s /bin/bash "$home/sh"
printf '%s\n' '[[ ! -o posix && $profile_loaded == 1 ]] || exit 1' "$check" 'exit 0' |
    /usr/bin/env -u POSIXLY_CORRECT -u POSIX_PEDANTIC -u SHELLOPTS N2N_BRIDGE="$bridge" "$home/sh" -c '
        [[ -o posix ]] || exit 1
        eval "$N2N_BRIDGE"
        n2n_dir="$HOME/integration"
        login_shell -il
    '
unset bridge

# An interactive login must retain existing prompt hooks and run ZoneTerm only once.
printf '%s\n' "$check" '[ -z "${PROMPT_COMMAND-}${ENV+x}" ] || exit 1' 'exit 0' | (login_shell -il)
export PROMPT_COMMAND='((++prompts))'
printf '%s\n' "$check" 'PATH=/usr/bin' '[ "$PATH" = /usr/bin ] && [ "$prompts" = 3 ] || exit 1' 'exit 0' |
    (login_shell -il)
unset PROMPT_COMMAND

# A profile may replace the prompt command without exporting it to child shells.
cat >> "$home/.bash_profile" <<'PROFILE'
export PATH="$PATH:/mnt/c/Windows/"
PROMPT_COMMAND=:
PROFILE
export EXPECTED="/usr/bin:/bin:$home/system link:$win/:$ps"
(login_shell -ilc "$check" n2n-launch)
export ENV="$home/original env"
printf '%s\n' "$check" '[[ $PROMPT_COMMAND == : && $ENV == "$HOME/original env" ]] || exit 1' \
    '! /usr/bin/printenv PROMPT_COMMAND || exit 1' 'exit 0' | (login_shell -il)
unset ENV

# Prepending a command with whitespace must not make PATH updates recur.
cat > "$home/.bash_profile" <<'PROFILE'
export PATH="/usr/bin:/bin:$HOME/system link:/mnt/c/Windows/"
PROMPT_COMMAND="history -a; $PROMPT_COMMAND"
PROFILE
printf '%s\n' "$check" '[[ $PROMPT_COMMAND == "history -a; " ]] || exit 1' \
    'PATH=/usr/bin' '[ "$PATH" = /usr/bin ] || exit 1' 'exit 0' | (login_shell -il)

# Keep the inherited PATH. A pre-login append would duplicate the user's entry.
cat > "$home/.bash_profile" <<'PROFILE'
[[ :$PATH: != *:/mnt/c/Windows:* ]] || exit 1
export EXPECTED="$PATH:/mnt/c/Windows/:/mnt/c/Windows/System32:/mnt/c/Windows/System32/WindowsPowerShell/v1.0"
export PATH="$PATH:/mnt/c/Windows/"
PROFILE
printf '%s\n' "$check" 'exit 0' | (export PATH=/usr/bin:/bin; login_shell -il)
(export PATH=/usr/bin:/bin; login_shell -ilc "$check" n2n-launch)

# A manually invoked wrapper must still repair its own PATH. Use only a local stub.
mkdir "$home/bin"
printf '%s\n' '#!/bin/sh' "$check" > "$home/bin/claude"
chmod 700 "$home/bin/claude"
printf '%s\n' 'export PATH="$HOME/bin"' > "$home/.bash_profile"
export EXPECTED="$home/bin:$home/.local/bin:$home/.opencode/bin:$win:$win/System32:$ps"
printf '%s\n' 'PATH="$HOME/bin"' '[ "$(type -P claude)" -ef "$N2N_DIR/../bin/claude" ] || exit 1' \
    'claude || exit 1' '[ "$PATH" = "$HOME/bin" ] || exit 1' 'exit 0' | (login_shell -il)

# A default Ubuntu login may delegate from .profile to .bashrc.
rm "$home/.bash_profile" "$home/.bash_login"
printf '%s\n' '. "$HOME/.bashrc"' > "$home/.profile"
printf '%s\n' 'export PATH=/usr/bin:/bin' 'PROMPT_COMMAND=:' > "$home/.bashrc"
export EXPECTED="/usr/bin:/bin:$win:$win/System32:$ps"
printf '%s\n' "$check" 'exit 0' | (login_shell -il)

# Starting in POSIX mode must not leave its history file or other defaults behind.
echo 'old command' > "$home/.bash_history"
defaults='[[ $HISTFILE == "$HOME/.bash_history" && $MAILCHECK == 60 ]] || exit 1
shopt -q inherit_errexit && exit 1
[[ $(history 1) == *"old command" ]] || exit 1'
printf '%s\n' "PROMPT_COMMAND='$(printf %s "$defaults" | tr '\n' ';')'" >> "$home/.bashrc"
printf '%s\n' 'exit 0' | (unset HISTFILE MAILCHECK; login_shell -il)
printf '%s\n' 'export PATH=/usr/bin:/bin' 'PROMPT_COMMAND=:' > "$home/.bashrc"
# Values from the environment stay.
printf '%s\n' '[[ $HISTFILE == "$HOME/.sh_history" && $MAILCHECK == 600 ]] || exit 1' 'exit 0' |
    (export HISTFILE="$home/.sh_history" MAILCHECK=600; login_shell -il)

# Explicit POSIX logins read the expanded ENV path once, not the normal profile.
printf '%s\n' 'exit 1' > "$home/.profile"
export ORIGINAL_ENV='$HOME/posix env'
export ENV="$ORIGINAL_ENV"
cat > "$home/posix env" <<'PROFILE'
[[ -o posix && $ENV == "$ORIGINAL_ENV" && -z ${posix_loaded-} ]] || exit 1
posix_loaded=1
export PATH=/usr/bin:/bin
PROFILE
posix_check='[[ -o posix && $ENV == "$ORIGINAL_ENV" && $posix_loaded == 1 ]] || exit 1; '"$check"
for option in POSIXLY_CORRECT=1 POSIX_PEDANTIC=1 SHELLOPTS=posix; do
    printf '%s\n' "$posix_check" 'exit 0' | (export "$option"; login_shell -il)
    (export "$option"; login_shell -ilc "$posix_check" n2n-launch)
done

# Without an ENV file, explicit POSIX mode must still skip the normal profile.
unset ENV
printf '%s\n' '[[ -o posix && -z ${ENV+x} ]] || exit 1' "$check" 'exit 0' |
    (export POSIXLY_CORRECT=1 PATH=/usr/bin:/bin; login_shell -il)

# Ubuntu's daemon home is /usr/sbin. The expanded path reaches the fixture,
# while a literal ~daemon in the working directory leads to a failing decoy.
export ORIGINAL_ENV="~daemon/../../tmp/${home##*/}/posix env"
export ENV="$ORIGINAL_ENV" POSIXLY_CORRECT=1
mkdir -p "$home/project/~daemon" "$home/tmp/${home##*/}"
printf '%s\n' 'exit 1' > "$home/tmp/${home##*/}/posix env"
cd "$home/project"
printf '%s\n' "$posix_check" 'exit 0' | (login_shell -il)
(login_shell -ilc "$posix_check" n2n-launch)
