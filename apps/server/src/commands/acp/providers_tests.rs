use super::*;

#[test]
fn an_address_is_http_or_https_with_a_host() {
    assert_eq!(
        address("https://gw.test/v1/").ok().unwrap(),
        "https://gw.test/v1"
    );
    assert_eq!(
        address("http://127.0.0.1:8080").ok().unwrap(),
        "http://127.0.0.1:8080"
    );
    for bad in [
        "not a url",
        "ftp://gw.test",
        "https://",
        "https:///v1",
        "http://a b/",
    ] {
        assert!(address(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_header_goes_out_only_as_a_token_and_a_value_on_one_line() {
    assert!(header("Authorization", "Bearer k"));
    assert!(header("X-Gateway", ""));
    for (name, value) in [
        ("", "v"),
        ("Bad Name", "v"),
        ("X:Y", "v"),
        ("X", "a\r\nInjected: 1"),
    ] {
        assert!(!header(name, value), "{name:?} {value:?}");
    }
}
