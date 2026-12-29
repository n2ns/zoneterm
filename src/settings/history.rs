use super::{Deserialize, Serialize, Settings};

/// How many sessions AI History keeps for each host.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum HistoryLimit {
    #[serde(rename = "500")]
    Few,
    #[default]
    #[serde(rename = "1000")]
    Normal,
    #[serde(rename = "5000")]
    Many,
    #[serde(rename = "unlimited")]
    Unlimited,
}

impl Settings {
    /// `None` keeps every session, also while the settings that say otherwise cannot be read.
    pub(crate) fn history_limit(&self) -> Option<usize> {
        if self.unreadable.is_some() {
            return None;
        }
        match self.ai_history_limit {
            HistoryLimit::Few => Some(500),
            HistoryLimit::Normal => Some(1000),
            HistoryLimit::Many => Some(5000),
            HistoryLimit::Unlimited => None,
        }
    }
}

#[test]
fn the_limit_defaults_to_1000_and_persists() {
    let mut settings = Settings::default();
    assert_eq!(settings.history_limit(), Some(1000));
    let mut saved = serde_json::to_value(&settings).unwrap();
    // Settings of an older version have no limit.
    saved.as_object_mut().unwrap().remove("ai_history_limit");
    assert_eq!(settings, serde_json::from_value(saved.clone()).unwrap());
    for (value, limit) in [
        ("500", Some(500)),
        ("1000", Some(1000)),
        ("5000", Some(5000)),
        ("unlimited", None),
    ] {
        saved["ai_history_limit"] = value.into();
        settings = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(settings.history_limit(), limit);
        assert_eq!(serde_json::to_value(&settings).unwrap(), saved);
    }
    settings.ai_history_limit = HistoryLimit::Few;
    settings.unreadable = Some("denied".into());
    assert_eq!(settings.history_limit(), None);
}
