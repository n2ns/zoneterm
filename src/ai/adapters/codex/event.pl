# Optional, explicitly trusted hook. The monitor also checks writer ownership.
exit 0 if $data->{agent_id} || ($data->{hook_event_name} // "") !~ /\A(?:SessionStart|UserPromptSubmit)\z/;
my $id = $data->{session_id} // "";
my $dir = $ENV{N2N_DIR} // "";
exit 0 unless $id =~ /\A[0-9a-f-]{36}\z/ && $dir =~ m{\A/tmp/n2n-ai\.[a-zA-Z0-9]{10}\z} && -o $dir;
my $pid = getppid();
for (1..8) {
    open my $stat, "<", "/proc/$pid/stat" or last;
    my $line = <$stat> // "";
    last unless $line =~ /^\d+ \((.*)\) \S (\d+) /;
    if ($1 eq "codex") {
        open my $out, ">", "$dir/codex.id" or last;
        print $out "$pid:$id";
        last;
    }
    $pid = $2;
    last if $pid <= 1;
}
exit 0;
