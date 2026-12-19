exit 0 if $data->{agent_id};
my %events = (SessionStart => "start", UserPromptSubmit => "running",
              PermissionRequest => "waiting", PostToolUse => "running",
              Stop => "done", StopFailure => "failed", Interrupt => "clear");
$event = $events{$data->{hook_event_name}};
if ($event eq "done" && $id ne "" && !ref $data->{last_assistant_message}) {
    my $line = substr($data->{last_assistant_message} // "", 0, 128);
    $line =~ s/[\r\n].*//s;
    if (length($line) && eval { require MIME::Base64; 1 }) {
        utf8::encode($line);
        $preview = ";" . MIME::Base64::encode_base64($line, "");
    }
}
