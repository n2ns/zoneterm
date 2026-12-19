# Process details from /proc. The bridge is single-quoted shell code, so this file
# must not contain single quotes.
sub proc_args {
    my ($pid) = @_;
    open my $file, "<", "/proc/$pid/cmdline" or return;
    local $/;
    return split /\0/, <$file> // "";
}

sub proc_cwd {
    return readlink "/proc/$_[0]/cwd";
}

# Name, parent, process group, controlling terminal device and its foreground group.
sub proc_stat {
    open my $stat, "<", "/proc/$_[0]/stat" or return;
    my $line = <$stat> // "";
    return $line =~ /^\d+ \((.*)\) \S (\d+) (\d+) \d+ (-?\d+) (-?\d+) / ? ($1, $2, $3, $4, $5) : ();
}

# Files with a flock write lease held by the process, as "device:inode". Codex can make
# /proc/PID/fd unreadable, but its leases stay visible.
sub proc_held_files {
    my ($pid) = @_;
    open my $leases, "<", "/proc/locks" or return;
    my @owned;
    while (<$leases>) {
        next unless /^\d+: FLOCK\s+ADVISORY\s+WRITE $pid ([0-9a-f]+):([0-9a-f]+):(\d+) 0 EOF$/;
        my ($major, $minor, $ino) = (hex $1, hex $2, $3);
        my $dev = (($major & 4095) << 8) | (($major >> 12) << 44)
                | ($minor & 255) | (($minor >> 8) << 20);
        push @owned, "$dev:$ino";
    }
    return @owned;
}

sub proc_tty_name {
    return $_[0] =~ m{\A/dev/pts/[0-9]+\z};
}
