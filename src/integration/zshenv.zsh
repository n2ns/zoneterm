# zsh reads this file from a per-terminal ZDOTDIR. Restore the user's own ZDOTDIR first,
# so zsh then reads their .zprofile, .zshrc and .zlogin. No user file is edited.
if [[ -n ${N2N_ZDOTDIR+x} ]]; then
    ZDOTDIR=$N2N_ZDOTDIR
else
    unset ZDOTDIR
fi
unset N2N_ZDOTDIR
# Define the wrappers before the user's files, so user aliases and functions take precedence.
@FUNCTIONS@
# As in zsh itself, only an unset ZDOTDIR means $HOME. An empty one means /.
if [[ -r ${ZDOTDIR-$HOME}/.zshenv ]]; then
    builtin source -- "${ZDOTDIR-$HOME}/.zshenv"
fi
