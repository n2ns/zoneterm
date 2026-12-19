#!/usr/bin/perl
# Short-lived adapter for native AI events. Never save prompt or response data.
use strict;
use JSON::PP;
my ($agent, $event) = @ARGV;
my $input = do { local $/; scalar <STDIN> };
if ($agent eq "agy" && $event eq "tap") {
    # A title command may exit without reading stdin. Still report the event.
    $SIG{PIPE} = "IGNORE";
    print STDOUT $input;
}
my $data = eval { decode_json($input) };
exit 0 unless ref($data) eq "HASH";
my $id = $data->{session_id} || $data->{conversation_id} || "";
$id = "" unless $id =~ /\A[a-zA-Z0-9_-]{1,128}\z/;
my $extra = "";
my $preview = "";
@HANDLERS@
else { exit 0 }
exit 0 unless $event;
my $tty = $ENV{N2N_TTY} // "";
exit 0 unless $tty =~ m{\A/dev/pts/[0-9]+\z} && -c $tty && -o $tty;
open my $out, ">", $tty or exit 0;
# Hooks can run in a separate process group. Only announce a foreground
# group found in this hook's ancestry on the original PTY.
sub foreground {
    my $dir = $ENV{N2N_DIR} // "";
    return "" unless $dir =~ m{\A/tmp/n2n-ai\.[a-zA-Z0-9]{10}\z} && -o $dir;
    my $tty_dev = (stat $out)[6];
    my $pid = getppid();
    for (1..8) {
        last if $pid <= 1;
        open my $stat, "<", "/proc/$pid/stat" or last;
        my $line = <$stat> // "";
        # A detached hook shell has no controlling tty (tpgid -1). Continue
        # walking to the foreground CLI instead of stopping at that shell.
        last unless $line =~ /^\d+ \(.*\) \S (\d+) (\d+) \d+ (-?\d+) (-?\d+) /;
        $pid = $1;
        my $group = $2;
        next unless $3 == $tty_dev && $4 == $group && $group > 1;
        open my $token, "<", "$dir/token" or last;
        my $key = <$token> // "";
        last unless length $key && eval {require Digest::SHA; 1};
        my $body = "source:$agent:$group:$event:$id$preview";
        return "\033]7506;$body:" . Digest::SHA::sha256_hex("$body:$key") . "\007";
    }
    return "";
}
my $report = foreground() || "\033]7502;$agent;$event;$id\007";
syswrite $out, $report . $extra;
exit 0;
