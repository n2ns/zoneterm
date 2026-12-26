# Run independently of the Bash fixture so a missing zsh is visible.
set -e
if [ ! -x /usr/bin/zsh ]; then
    echo "The zsh login regression requires /usr/bin/zsh" >&2
    exit 1
fi
home=$(mktemp -d /tmp/n2n-zsh.XXXXXXXXXX)
trap 'rm -rf -- "$home"' EXIT
export HOME="$home" SHELL=/usr/bin/zsh HISTFILE=/dev/null WSL_INTEROP=enabled
unset ZDOTDIR N2N_PTY_TOKEN
eval "${N2N_BRIDGE:?missing ZoneTerm bridge}"
n2n_dir="$home/integration"
mkdir "$n2n_dir" "$home/custom zsh"
prepare_integrations

win=/mnt/c/Windows
ln -s "$win/System32" "$home/system link"
export EXPECTED="/usr/bin:/bin:$home/system link:$win:$win/System32/WindowsPowerShell/v1.0"
cat > "$home/.zshenv" <<'PROFILE'
ZDOTDIR="$HOME/custom zsh"
if [[ -n ${LOCK_ZDOTDIR-} ]]; then readonly ZDOTDIR; fi
PROFILE
cat > "$home/custom zsh/.zprofile" <<'PROFILE'
[[ $ZDOTDIR == "$HOME/custom zsh" ]] || exit 1
steps=p
PROFILE
cat > "$home/custom zsh/.zshrc" <<'PROFILE'
[[ $ZDOTDIR == "$HOME/custom zsh" ]] || exit 1
steps+=r
# Read the fixture's pipe even when WSL supplies a controlling terminal.
unsetopt zle
precmd_functions=(user_prompt)
user_prompt() { :; }
PROFILE
cat > "$home/custom zsh/.zlogin" <<'PROFILE'
[[ $steps == pr && $ZDOTDIR == "$HOME/custom zsh" ]] || exit 1
export PATH="/usr/bin:/bin:$HOME/system link"
PROFILE

check='[[ $PATH == "$EXPECTED" && $ZDOTDIR == "$HOME/custom zsh" ]] || exit 1'
for LOCK_ZDOTDIR in "" readonly; do
    export LOCK_ZDOTDIR
    printf '%s\n' "$check" '[[ $precmd_functions == user_prompt ]] || exit 1' \
        'PATH=/usr/bin' '[ "$PATH" = /usr/bin ] || exit 1' 'exit 0' | (login_shell -il)
    (login_shell -ilc "$check" n2n-launch)
    # Global compinit may write a dump before the user's .zshrc runs.
    for file in "$n2n_dir/zsh"/.zcompdump*; do
        if [ -e "$file" ]; then echo "Unexpected completion cache: $file" >&2; exit 1; fi
    done
done
