# Prepare a session-only override. Leave existing commands to agy.
n2n_agy_settings() {
    /usr/bin/perl -MJSON::PP -0777 -e '
        my $path = shift;
        my $inline = <STDIN>;
        my %hooks;
        sub inspect {
            my $s = shift;
            exit 1 unless ref($s) eq "HASH";
            for my $key (keys %$s) {
                my $name = lc $key;
                next unless $name eq "title" || $name eq "statusline";
                my $v = $s->{$key};
                exit 1 unless ref($v) eq "HASH" && ($v->{type} // "command") eq "command"
                    && !ref($v->{command}) && ($v->{command} // "") =~ /\S/
                    && $v->{command} !~ /\0/;
                $hooks{$name} = [$key, $v];
            }
        }
        if (-e $path || -l $path) {
            exit 1 unless -f $path;
            open my $file, "<", $path or exit 1;
            inspect(decode_json(scalar <$file>));
        }
        my $explicit = length($inline) ? decode_json($inline) : {};
        inspect($explicit);
        my $status = $hooks{statusline};
        if ($status && $hooks{title}) {
            # Pass the original bytes through to the same shell agy uses, once.
            my ($key, $title) = @{$hooks{title}};
            my $cmd = $title->{command};
            my $q = chr 39;
            $cmd =~ s/$q/$q"$q"$q/g;
            $explicit->{$key} = { %$title, command =>
                q{"$N2N_DIR/event" agy tap 2>/dev/null | sh -c } . "$q$cmd$q" };
            print "pipe:", encode_json($explicit);
            exit;
        }
        exit 1 if length($inline) && !grep { lc eq "statusline" } keys %$explicit;
        my $cmd = { type => "command", command => q{"$N2N_DIR/event" agy state >/dev/null 2>&1} };
        $cmd->{stack_with_default} = JSON::PP::true unless $status;
        my $extra = encode_json({ ($status ? "title" : "statusLine") => $cmd });
        if (length $inline) {
            # Keep the CLI argument intact, including command quoting and JSON numbers.
            substr($inline, index($inline, "{") + 1, 0) = substr($extra, 1, -1) . ",";
            print $inline;
        } else {
            print $extra;
        }
    ' "$HOME/.gemini/antigravity-cli/settings.json" 2>/dev/null
}

n2n_agy() {
    local inline= override=
    local -a args=("$@") permission=()
    if [[ ${1-} == --settings && ${2-} =~ ^[[:space:]]*\{ ]]; then
        inline=$2
        shift 2
    fi
    if [[ $# != 0 && ! ( $# == 2 && $1 == --conversation && $2 =~ ^[0-9a-f-]{36}$ ) ]]; then
        AGY_CLI_OSC94=${AGY_CLI_OSC94:-on} command agy "${args[@]}"
        return
    fi
    # Permission policy applies even when the status overlay is unavailable.
    if [[ ${n2n_agy_auto-} == 1 ]] && { [[ -z $inline ]] ||
        printf %s "$inline" | /usr/bin/perl -MJSON::PP -0777 -e '
            my $settings = decode_json(scalar <STDIN>);
            exit 1 unless ref($settings) eq "HASH";
            exit 1 if grep { lc eq "toolpermission" } keys %$settings;
        ' 2>/dev/null; }; then
        permission=(--dangerously-skip-permissions)
    fi
    if [[ -t 0 && -t 1 && -n ${N2N_DIR-} && -x $N2N_DIR/event &&
          -n ${HOME-} && -z ${GEMINI_HOME-}${ANTIGRAVITY_CONFIG_REL_DIR-} &&
          -z ${ANTIGRAVITY_APP_DATA_DIR-}${ANTIGRAVITY_EXECUTABLE_DATA_DIR-} &&
          -z ${ANTIGRAVITY_SIDECAR_APP_DATA_DIR-} ]] &&
       override=$(printf %s "$inline" | n2n_agy_settings) &&
       [[ $(command agy --help </dev/null 2>&1) == *"--settings "* ]]; then
        local -x N2N_DIR=$N2N_DIR
        if [[ $override == pipe:* ]]; then
            # Keep configured commands out of agy argv and off disk.
            AGY_CLI_OSC94=${AGY_CLI_OSC94:-on} command agy "${permission[@]}" --settings <(printf %s "${override#pipe:}") "$@"
            return
        fi
        args=(--settings "$override" "$@")
    fi
    AGY_CLI_OSC94=${AGY_CLI_OSC94:-on} command agy "${permission[@]}" "${args[@]}"
}
