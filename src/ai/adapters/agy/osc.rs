// OSC 9;4 console progress reports are usable only for the active agy terminal.
pub(crate) fn progress(mut fields: std::str::Split<'_, char>) -> Option<&'static str> {
    let state = match fields.next()? {
        "4" => "waiting",
        "2" => "failed",
        "0" => "clear",
        _ => return None,
    };
    if fields
        .next()
        .is_some_and(|n| !n.is_empty() && !matches!(n.parse::<u8>(), Ok(0..=100)))
        || fields.next().is_some()
    {
        return None;
    }
    Some(state)
}
