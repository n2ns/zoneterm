//! Claude omits the tool call ID on PermissionRequest. Match its tool fingerprint
//! only if a unique call supplied that fingerprint in the current batch.
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Batch {
    calls: Vec<(String, String)>,
    requests: Vec<Request>,
    pub(super) unverified: Option<String>,
}

struct Request {
    key: String,
    call: Option<String>,
    preview: Option<Arc<str>>,
}

impl Batch {
    pub(super) fn start(&mut self, detail: &str) {
        let Some((id, key)) = detail.split_once(';') else {
            return;
        };
        if key.is_empty()
            || self
                .calls
                .iter()
                .any(|(call, _)| call == id && !id.is_empty())
        {
            return;
        }
        // Even a later parallel call can make an earlier association ambiguous.
        for request in &mut self.requests {
            if request.key == key {
                request.call = None;
            }
        }
        self.calls.push((id.into(), key.into()));
    }

    pub(super) fn request(&mut self, key: &str, preview: Option<Arc<str>>) {
        let mut matches = self.calls.iter().filter(|(_, input)| input == key);
        let mut call = matches
            .next()
            .filter(|(id, _)| !id.is_empty() && matches.next().is_none())
            .map(|(id, _)| id.clone());
        // A parallel PreToolUse may be missing. Never bind two requests to one call.
        for previous in &mut self.requests {
            if previous.key == key {
                previous.call = None;
                call = None;
            }
        }
        self.requests.push(Request {
            key: key.into(),
            call,
            preview,
        });
    }

    pub(super) fn finish(&mut self, id: &str) {
        if id.is_empty() {
            return;
        }
        self.calls.retain(|(call, _)| call != id);
        self.requests.retain(|r| r.call.as_deref() != Some(id));
    }

    pub(super) fn waiting(&self) -> bool {
        self.unverified.is_some() || !self.requests.is_empty()
    }

    pub(super) fn preview(&self) -> Option<Arc<str>> {
        self.requests.iter().find_map(|r| r.preview.clone())
    }
}
