//! An explicit preview and confirmation precede every feedback submission.
//! No automatic collection, network lookup, clipboard access or persistence.
use crate::source;
use serde::Serialize;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Draft {
    identity: String,
    version: String,
    pending: Option<Submission>,
}

/// Only the previewed bytes can be submitted. The endpoint is never included.
#[derive(Clone, Debug)]
pub struct Submission(String);

impl Submission {
    pub fn json(&self) -> &str {
        &self.0
    }
}

#[derive(Serialize)]
struct Report<'a> {
    version: u8,
    plugin_id: &'a str,
    plugin_version: &'a str,
    title: &'a str,
    description: &'a str,
    steps: &'a str,
}

impl Draft {
    pub fn new(identity: &str, version: &str) -> Self {
        Self {
            identity: identity.into(),
            version: version.into(),
            pending: None,
        }
    }

    pub fn preview(
        &mut self,
        title: &str,
        description: &str,
        steps: &str,
    ) -> Result<&str, &'static str> {
        self.cancel();
        let title = title.trim();
        let description = description.trim();
        let steps = steps.trim();
        if title.is_empty() || description.is_empty() {
            return Err("feedback_required");
        }
        if title.chars().count() > 150
            || description.chars().count() > 4000
            || steps.chars().count() > 2000
        {
            return Err("feedback_limit");
        }
        let report = Report {
            version: 1,
            plugin_id: &self.identity,
            plugin_version: &self.version,
            title,
            description,
            steps,
        };
        let json = serde_json::to_string_pretty(&report).map_err(|_| "feedback_invalid")?;
        Ok(self.pending.insert(Submission(json)).json())
    }

    pub fn json(&self) -> Option<&str> {
        self.pending.as_ref().map(Submission::json)
    }

    pub fn cancel(&mut self) {
        self.pending = None;
    }

    pub fn confirm(&mut self) -> Option<Submission> {
        self.pending.take()
    }
}

/// Blocking operation for a worker thread. Unlike package downloads, this
/// one request must never follow a redirect, even to the same origin.
pub fn send(endpoint: &str, submission: &Submission) -> Result<(), &'static str> {
    send_with(endpoint, submission, |url, body| {
        source::public_agent()
            .post(url)
            .header("Content-Type", "application/json")
            .config()
            .timeout_global(Some(Duration::from_secs(15)))
            .build()
            .send(body.as_bytes())
            .map(|response| response.status().as_u16())
    })
}

fn send_with(
    endpoint: &str,
    submission: &Submission,
    post: impl FnOnce(&str, &str) -> Result<u16, ureq::Error>,
) -> Result<(), &'static str> {
    if endpoint.trim() != endpoint || endpoint.len() > 2048 {
        return Err("feedback_invalid");
    }
    let url = source::web_url(endpoint).map_err(|_| "feedback_invalid")?;
    match post(&url, submission.json()) {
        Ok(200..=299) => Ok(()),
        Ok(300..=399) | Err(ureq::Error::TooManyRedirects) => Err("feedback_redirect"),
        Ok(_) => Err("feedback_status"),
        Err(_) => Err("feedback_network"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const ENDPOINT: &str = "https://feedback.example.org/v1/submit";

    #[test]
    fn only_an_explicitly_previewed_report_can_be_confirmed() {
        let mut draft = Draft::new("owner/repo/hello", "1.2.3");
        assert!(draft.confirm().is_none());
        draft.preview("示例", "说明", "").unwrap();
        draft.cancel();
        assert!(draft.json().is_none() && draft.confirm().is_none());

        let preview = draft
            .preview("  计数  ", "点击后未更新", "打开\n再点一次")
            .unwrap()
            .to_owned();
        let expected = json!({
            "version": 1, "plugin_id": "owner/repo/hello", "plugin_version": "1.2.3",
            "title": "计数", "description": "点击后未更新", "steps": "打开\n再点一次"
        });
        assert_eq!(serde_json::from_str::<Value>(&preview).unwrap(), expected);
        let submission = draft.confirm().unwrap();
        assert!(draft.confirm().is_none());
        send_with(ENDPOINT, &submission, |url, body| {
            assert_eq!(url, ENDPOINT);
            assert_eq!(body, preview);
            Ok(204)
        })
        .unwrap();
    }

    #[test]
    fn invalid_edits_invalidate_any_previous_confirmation() {
        let mut draft = Draft::new("hello", "");
        let title = "计".repeat(150);
        let description = "数".repeat(4000);
        let steps = "试".repeat(2000);
        assert!(draft.preview(&title, &description, &steps).is_ok());
        assert_eq!(draft.preview(" ", "a", ""), Err("feedback_required"));
        assert!(draft.confirm().is_none());
        assert_eq!(draft.preview("a", "\n", ""), Err("feedback_required"));
        for (title, description, steps) in [
            (format!("{title}1"), "a".into(), String::new()),
            ("a".into(), format!("{description}1"), String::new()),
            ("a".into(), "b".into(), format!("{steps}1")),
        ] {
            assert_eq!(
                draft.preview(&title, &description, &steps),
                Err("feedback_limit")
            );
        }
    }

    #[test]
    fn post_is_single_shot_and_failed_submissions_keep_the_previewed_text() {
        let mut draft = Draft::new("hello", "");
        let preview = draft.preview("标题", "正文", "").unwrap().to_owned();
        let submission = draft.confirm().unwrap();
        for (response, error) in [
            (Ok(307), "feedback_redirect"),
            (Err(ureq::Error::TooManyRedirects), "feedback_redirect"),
            (Ok(403), "feedback_status"),
            (Ok(503), "feedback_status"),
            (Err(ureq::Error::HostNotFound), "feedback_network"),
        ] {
            let result = send_with(ENDPOINT, &submission, |url, body| {
                assert_eq!(url, ENDPOINT);
                assert_eq!(body, preview);
                response
            });
            assert_eq!(result, Err(error));
            assert_eq!(submission.json(), preview);
        }
        for endpoint in [
            "http://example.org/",
            "https://127.0.0.1/",
            "https://example.org/?token=unused",
            "https://user@example.org/",
            "https://example.org/#fragment",
        ] {
            assert_eq!(
                send_with(endpoint, &submission, |_, _| panic!("unexpected POST")),
                Err("feedback_invalid")
            );
        }
    }
}
