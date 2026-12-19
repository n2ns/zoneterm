# Optional, explicitly trusted hook. The monitor also checks writer ownership.
exit 0 if $data->{agent_id} || ($data->{hook_event_name} // "") !~ /\A(?:SessionStart|UserPromptSubmit)\z/;
my $id = $data->{session_id} // "";
my $dir = $ENV{N2N_DIR} // "";
exit 0 unless $id =~ /\A[0-9a-f-]{36}\z/ && $dir =~ m{\A/tmp/n2n-ai\.[a-zA-Z0-9]{10}\z} && -o $dir;
my $pid = getppid();
for (1..8) {
    my ($name, $parent) = proc_stat($pid) or last;
    if ($name eq "codex") {
        open my $out, ">", "$dir/codex.id" or last;
        print $out "$pid:$id";
        last;
    }
    $pid = $parent;
    last if $pid <= 1;
}
exit 0;
