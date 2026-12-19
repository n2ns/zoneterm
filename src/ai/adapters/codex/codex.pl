        # Included in the existing PTY foreground watcher. Never enumerate other
        # terminals or look for the most recently written conversation.
        my $reported = "0:";
        # Codex can make /proc/PID/fd unreadable. Match the exact device and
        # inode of the writer lease to the foreground process instead.
        sub codex_thread {
            my ($pid) = @_;
            open my $leases, "<", "/proc/locks" or return "";
            my %owned;
            while (<$leases>) {
                next unless /^\d+: FLOCK\s+ADVISORY\s+WRITE $pid ([0-9a-f]+):([0-9a-f]+):(\d+) 0 EOF$/;
                my ($major, $minor, $ino) = (hex $1, hex $2, $3);
                my $dev = (($major & 4095) << 8) | (($major >> 12) << 44)
                        | ($minor & 255) | (($minor >> 8) << 20);
                $owned{"$dev:$ino"} = 1;
            }
            return "" unless %owned;
            my $home = $ENV{CODEX_HOME} || "$ENV{HOME}/.codex";
            my $root = "$home/thread-writer-locks";
            opendir my $files, $root or return "";
            my @ids;
            while (defined(my $file = readdir $files)) {
                next unless $file =~ /\A([0-9a-f-]{36})\.lock\z/;
                my $id = $1;
                my ($dev, $ino) = lstat "$root/$file";
                push @ids, $id if defined $ino && -f _ && $owned{"$dev:$ino"};
            }
            return $ids[0] if @ids == 1;
            # A trusted hook may disambiguate a side chat or a previous thread.
            if ($dir && open my $hook, "<", "$dir/codex.id") {
                my $record = <$hook> // "";
                return $_ for grep { $record eq "$pid:$_" } @ids;
            }
            return "";
        }

        sub codex_owner {
            my ($pid) = @_;
            return unless length $key && ($pid || $reported ne "0:");
            return unless eval { require Digest::SHA; 1 };
            my $id = $pid ? codex_thread($pid) : "";
            my $body = "$pid:$id";
            return if $reported eq $body;
            return unless (POSIX::tcgetpgrp(1) // 0) == $pid || !$pid;
            report(7503, $body);
            $reported = $body;
        }
