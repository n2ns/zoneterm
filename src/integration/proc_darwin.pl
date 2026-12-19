# Process details from the proc_info and sysctl system calls, so no helper process
# runs on each check. The bridge is single-quoted shell code, so this file must not
# contain single quotes.
sub proc_args {
    my ($pid) = @_;
    # KERN_PROCARGS2 holds argc, the executable path, padding and then argv.
    my $buf = "\0" x 1048576;
    my $size = pack "Q", length $buf;
    syscall(202, pack("i3", 1, 49, $pid), 3, $buf, $size, 0, 0) == 0 or return;
    $buf = substr $buf, 0, unpack "Q", $size;
    my $argc = unpack "i", $buf;
    my $rest = substr $buf, 4;
    $rest =~ s/\A[^\0]*\0+//;
    my @args = split /\0/, $rest, -1;
    return @args[0 .. $argc - 1];
}

sub proc_cwd {
    # PROC_PIDVNODEPATHINFO: the current directory follows its 152-byte vnode_info.
    my $info = "\0" x 2352;
    syscall(336, 2, 0 + $_[0], 9, 0, $info, length $info) == length $info or return;
    return unpack "x152 Z1024", $info;
}

# Name, parent, process group, controlling terminal device and its foreground group.
sub proc_stat {
    # PROC_PIDTBSDINFO returns struct proc_bsdinfo.
    my $info = "\0" x 136;
    syscall(336, 2, 0 + $_[0], 3, 0, $info, length $info) == length $info or return;
    my ($parent) = unpack "x16 L", $info;
    my ($name, $group, $tty, $active) = unpack "x48 Z16 x36 L x4 L l", $info;
    return ($name, $parent, $group, $tty, $active);
}

# Files the process has open, as "device:inode". macOS has no list of flock owners, so
# this is weaker than the Linux lease check: an open file need not be locked.
sub proc_held_files {
    my ($pid) = @_;
    # PROC_PIDLISTFDS returns 8-byte proc_fdinfo records.
    my $list = "\0" x 65536;
    my $size = syscall(336, 2, 0 + $pid, 1, 0, $list, length $list);
    return if $size <= 0;
    my @owned;
    for my $entry (unpack "(a8)*", substr $list, 0, $size) {
        my ($fd, $type) = unpack "l L", $entry;
        # PROX_FDTYPE_VNODE
        next unless $type == 1;
        # PROC_PIDFDVNODEPATHINFO: vinfo_stat follows the 24-byte proc_fileinfo.
        my $info = "\0" x 1200;
        syscall(336, 3, 0 + $pid, 2, $fd, $info, length $info) == length $info or next;
        my ($dev, $ino) = unpack "x24 L x4 Q", $info;
        push @owned, "$dev:$ino";
    }
    return @owned;
}

sub proc_tty_name {
    return $_[0] =~ m{\A/dev/ttys[0-9]+\z};
}
