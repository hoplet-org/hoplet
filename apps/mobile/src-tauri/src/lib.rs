#[cfg(mobile)]
mod mobile;

#[cfg(mobile)]
#[tauri::mobile_entry_point]
pub fn run() {
    mobile::run()
}

#[cfg(any(mobile, test))]
fn origin(input: &str) -> Result<String, String> {
    let invalid = "Enter an HTTPS server address without credentials, path or query.";
    let url = url::Url::parse(input.trim()).map_err(|_| invalid)?;
    if url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid.into());
    }
    Ok(url.origin().ascii_serialization())
}

#[cfg(any(mobile, test))]
fn valid_target(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_https_origins() {
        for value in [
            "https://100.72.1.5:9443",
            "https://box.tail.ts.net",
            "https://[fd00::1]",
            "https://hoplet.example",
        ] {
            assert_eq!(origin(&format!("{value}/")).unwrap(), value);
        }
    }
    #[test]
    fn rejects_unsafe_inputs() {
        for value in [
            "http://box",
            "https://foo@box",
            "https://box/?key",
            "https://box/path",
            "https://box#x",
            "file:///etc",
        ] {
            assert!(origin(value).is_err());
        }
        assert!(valid_target("app_a-2"));
        for value in ["", "../devices", "1?foo", "%2f"] {
            assert!(!valid_target(value));
        }
    }
}
