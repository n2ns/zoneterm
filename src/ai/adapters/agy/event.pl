my %states = (working => "running", tool_use => "running", reviewing => "running",
              idle => "idle", error => "failed", authenticating => "waiting");
$event = $data->{tool_confirmation_pending} ? "waiting" : $states{$data->{agent_state}};
if ($id ne "" && ($data->{conversation_id} // "") eq $id &&
    defined $data->{conversation_title} && !ref $data->{conversation_title}) {
    # Emit only the title of this conversation, never the rest of the status payload.
    my $title = substr($data->{conversation_title}, 0, 128);
    utf8::encode($title);
    require MIME::Base64;
    $extra = "\033]7505;agy;$id;" . MIME::Base64::encode_base64($title, "") . "\007";
}
