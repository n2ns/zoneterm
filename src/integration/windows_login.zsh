# Run once before the first prompt without changing ZDOTDIR or prompt hooks.
# A minimal zsh build without sched can only inherit the early PATH update.
if [[ -o interactive && -n ${WSL_INTEROP-} && -z ${ZSH_EXECUTION_STRING-} ]]; then
    builtin sched +0 n2n_windows_path 2>/dev/null || n2n_windows_path
fi
