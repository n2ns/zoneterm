# Restore the original mode and ENV before reading the user's startup files.
if [[ -n ${N2N_NORMAL_BASH-} ]]; then
    set +o posix
    # Bash keeps the defaults it picked for POSIX mode. Exported values are the user's own.
    shopt -u inherit_errexit
    if [[ ${HISTFILE-} == "${HOME-}/.sh_history" && ${HISTFILE@a} != *x* ]]; then
        HISTFILE=$HOME/.bash_history
    fi
    if [[ ${MAILCHECK-} == 600 && ${MAILCHECK@a} != *x* ]]; then MAILCHECK=60; fi
fi
unset N2N_NORMAL_BASH
if [[ -n ${N2N_SAVED_ENV+x} ]]; then
    export ENV=$N2N_SAVED_ENV
else
    unset ENV
fi
unset N2N_SAVED_ENV

if [[ -o posix ]]; then
    # Expand ENV as a single filename without eval or a PATH lookup.
    # Escape the prompt-specific sequences before using Bash's @P expansion.
    if [[ -n ${ENV-} ]]; then
        n2n_env=${ENV//\\/\\\\}
        n2n_env=${n2n_env//!/!!}
        n2n_env=${n2n_env@P}
        if [[ $n2n_env == '~/'* ]]; then
            n2n_env=$HOME/${n2n_env#*/}
        elif [[ $n2n_env == '~'*/* ]]; then
            # Resolve the login name, never a literal ~user directory in the project.
            n2n_user=${n2n_env%%/*}
            n2n_user=${n2n_user#\~}
            IFS=: read -r n2n_name _ _ _ _ n2n_home _ <<< "$(/usr/bin/getent -- passwd "$n2n_user")"
            if [ "$n2n_name" = "$n2n_user" ] && [[ $n2n_home == /* ]]; then
                n2n_env=$n2n_home/${n2n_env#*/}
            else
                n2n_env=
            fi
            unset n2n_user n2n_name n2n_home
        elif [[ $n2n_env != */* ]]; then
            n2n_env=./$n2n_env
        fi
        if [[ -f $n2n_env && -r $n2n_env ]]; then
            builtin source -- "$n2n_env"
        fi
        unset n2n_env
    fi
else
    if [[ -r /etc/profile ]]; then
        builtin source /etc/profile
    fi
    if [[ -r $HOME/.bash_profile ]]; then
        builtin source "$HOME/.bash_profile"
    elif [[ -r $HOME/.bash_login ]]; then
        builtin source "$HOME/.bash_login"
    elif [[ -r $HOME/.profile ]]; then
        builtin source "$HOME/.profile"
    fi
fi
n2n_windows_path
