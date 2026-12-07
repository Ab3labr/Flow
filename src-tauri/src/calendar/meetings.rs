use crate::calendar::model::{MeetingInfo, MeetingProvider};

fn host_of(url: &str) -> Option<String> {
  let authority = url.strip_prefix("https://")?.split(&['/', '?', '#'][..]).next()?;
  let host = authority.rsplit('@').next()?.split(':').next()?;
  if host.is_empty() || !host.contains('.') {
    return None;
  }
  Some(host.to_ascii_lowercase())
}

fn safe_urls(text: &str) -> Vec<&str> {
  let bytes = text.as_bytes();
  let mut urls = Vec::new();
  let mut search = 0;
  while let Some(relative) = text[search..].find("https://") {
    let start = search + relative;
    let boundary = start == 0
      || matches!(
        bytes[start - 1],
        b' ' | b'\t' | b'\n' | b'\r' | b'(' | b'<' | b'"'
      );
    if boundary {
      let mut end = start;
      while end < bytes.len()
        && !matches!(
          bytes[end],
          b' ' | b'\t' | b'\n' | b'\r' | b'<' | b'>' | b'"' | b'\'' | b')'
        )
      {
        end += 1;
      }
      let mut candidate = &text[start..end];
      while candidate.ends_with(['.', ',', ';', ':', '!']) {
        candidate = &candidate[..candidate.len() - 1];
      }
      if host_of(candidate).is_some() {
        urls.push(candidate);
      }
    }
    search = start + 1;
  }
  urls
}

/// Recognizes known meeting hosts without fetching or rendering the URL.
pub fn detect_meeting_provider(url: &str) -> Option<MeetingProvider> {
  let host = host_of(url)?;
  if host == "meet.google.com" || host.ends_with(".meet.google.com") {
    Some(MeetingProvider::GoogleMeet)
  } else if host == "zoom.us" || host.ends_with(".zoom.us") || host == "zoom.com" {
    Some(MeetingProvider::Zoom)
  } else if host == "teams.microsoft.com"
    || host.ends_with(".teams.microsoft.com")
    || host == "microsoftteams.com"
  {
    Some(MeetingProvider::Teams)
  } else if host == "webex.com" || host.ends_with(".webex.com") {
    Some(MeetingProvider::Webex)
  } else {
    None
  }
}

/// First safe https meeting URL in field order: url, location, description.
pub fn extract_meeting_url(
  url: Option<&str>,
  location: Option<&str>,
  description: Option<&str>,
) -> Option<MeetingInfo> {
  for field in [url, location, description].into_iter().flatten() {
    for candidate in safe_urls(field) {
      if let Some(provider) = detect_meeting_provider(candidate) {
        return Some(MeetingInfo {
          url: candidate.to_string(),
          provider,
        });
      }
    }
  }
  None
}

#[cfg(test)]
mod tests {
  use super::{detect_meeting_provider, extract_meeting_url};
  use crate::calendar::model::MeetingProvider;

  #[test]
  fn google_meet_is_detected_from_description() {
    let url = "https://meet.google.com/abc-defg-hij";
    let meeting = extract_meeting_url(None, None, Some(&format!("Join at {url}"))).unwrap();
    assert_eq!(meeting.url, url);
    assert_eq!(meeting.provider, MeetingProvider::GoogleMeet);
    assert_eq!(detect_meeting_provider(url), Some(MeetingProvider::GoogleMeet));
  }

  #[test]
  fn zoom_is_detected_from_description() {
    let url = "https://zoom.us/j/123456789?pwd=secret";
    let meeting = extract_meeting_url(None, None, Some(url)).unwrap();
    assert_eq!(meeting.url, url);
    assert_eq!(meeting.provider, MeetingProvider::Zoom);
    assert_eq!(detect_meeting_provider(url), Some(MeetingProvider::Zoom));
  }

  #[test]
  fn teams_is_detected_from_provider_url() {
    let url = "https://teams.microsoft.com/l/meetup-join/19%3ameeting";
    let meeting = extract_meeting_url(Some(url), None, None).unwrap();
    assert_eq!(meeting.url, url);
    assert_eq!(meeting.provider, MeetingProvider::Teams);
    assert_eq!(detect_meeting_provider(url), Some(MeetingProvider::Teams));
  }

  #[test]
  fn webex_is_detected_from_location() {
    let url = "https://example.webex.com/meet/jdoe";
    let meeting = extract_meeting_url(None, Some(url), None).unwrap();
    assert_eq!(meeting.url, url);
    assert_eq!(meeting.provider, MeetingProvider::Webex);
    assert_eq!(detect_meeting_provider(url), Some(MeetingProvider::Webex));
  }

  #[test]
  fn non_meeting_url_returns_none() {
    assert_eq!(
      extract_meeting_url(
        Some("https://example.com/calendar/event"),
        Some("/meet/relative"),
        Some("http://meet.google.com/insecure https://evil.example/?next=https://meet.google.com/x")
      ),
      None
    );
    assert_eq!(detect_meeting_provider("https://example.com"), None);
  }

  #[test]
  fn first_safe_url_wins_in_field_order() {
    let meeting = extract_meeting_url(
      None,
      Some("http://zoom.us/j/0 https://meet.google.com/first."),
      Some("https://zoom.us/j/second"),
    )
    .unwrap();
    assert_eq!(meeting.url, "https://meet.google.com/first");
    assert_eq!(meeting.provider, MeetingProvider::GoogleMeet);
  }

  #[test]
  fn unsafe_and_relative_urls_are_ignored() {
    assert_eq!(
      extract_meeting_url(
        None,
        Some("javascript:alert('https://meet.google.com/bad')"),
        Some("data:text/html,https://zoom.us/j/1")
      ),
      None
    );
    let meeting = extract_meeting_url(None, None, Some("see https://meet.google.com/good now")).unwrap();
    assert_eq!(meeting.url, "https://meet.google.com/good");
  }

  #[test]
  fn lookalike_teams_host_is_not_detected() {
    let lookalike = "https://evilteams.microsoft.com/l/meetup-join/fake";
    assert_eq!(detect_meeting_provider(lookalike), None);
    assert_eq!(
      extract_meeting_url(Some(lookalike), None, None),
      None
    );
    // A real subdomain is still recognized.
    assert_eq!(
      detect_meeting_provider("https://teams.microsoft.com.evil.example/join"),
      None
    );
    assert_eq!(
      detect_meeting_provider("https://teams.microsoft.com/l/meetup-join/real"),
      Some(MeetingProvider::Teams)
    );
  }
}
