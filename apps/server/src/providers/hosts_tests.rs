use super::*;

#[test]
fn the_settings_name_hosts_with_a_key_or_none() {
    let settings = r#"{"provider": "openai", "local": [
        {"name": "box", "url": "http://box.lan:8080", "key": "k"},
        {"name": "mlx", "url": "http://127.0.0.1:9000/v1"},
        "not a host"]}"#;
    let hosts = custom(&serde_json::from_str(settings).unwrap());
    assert_eq!(hosts[0].name, "box");
    assert_eq!(hosts[0].url, "http://box.lan:8080");
    assert_eq!(hosts[0].key, "k");
    assert_eq!((hosts[1].name.as_str(), hosts[1].key.as_str()), ("mlx", ""));
    // One with no name is dropped where the hosts are put together.
    assert_eq!(hosts[2], Custom::default());
    assert!(hosts.iter().all(|host| host.kind == Kind::Local));
    assert_eq!(custom(&Settings::new()), []);
}

#[test]
fn the_settings_name_hosts_anywhere_with_what_they_say_of_their_models() {
    let settings = r#"{"local": [{"name": "mlx", "url": "http://127.0.0.1:9000"}],
        "hosts": [{"name": "work", "url": "https://llm.example/v1", "key": "sk",
                   "models": ["big", 7], "context": 200000, "output": 16000,
                   "reasoning": true}]}"#;
    let hosts = custom(&serde_json::from_str(settings).unwrap());
    assert_eq!(hosts[0].kind, Kind::Local);
    let work = &hosts[1];
    assert_eq!((work.name.as_str(), work.kind), ("work", Kind::Any));
    assert_eq!(work.models, ["big"]);
    assert_eq!(
        (work.context, work.output, work.reasoning),
        (200_000, 16_000, true)
    );
}

#[test]
fn a_host_at_a_providers_address_keeps_what_the_settings_say_of_a_model_the_catalog_lacks() {
    // OpenRouter's address under another name, on a machine whose catalog is still the built-in
    // one: a model released since is known only by what the settings say of it.
    let host = Host {
        id: "hlb".into(),
        name: "hlb".into(),
        kind: Kind::Any,
        base: "https://openrouter.ai/api/v1".into(),
        key: "sk".into(),
        models: vec!["lab/released-today".into()],
        context: 1_048_576,
        output: 393_216,
        reasoning: true,
    };
    assert!(stands_for(&host).is_some());
    let model = entry(&host, "lab/released-today");
    assert_eq!(model.efforts, contracts::catalog::Effort::ALL);
    assert_eq!((model.context, model.output), (1_048_576, 393_216));
    // Without the word of the settings, the catalog's (none known) stands.
    let unsaid = Host {
        context: 0,
        output: 0,
        reasoning: false,
        ..host
    };
    assert!(entry(&unsaid, "lab/released-today").efforts.is_empty());
}
