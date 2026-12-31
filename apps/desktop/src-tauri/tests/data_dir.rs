//! 数据目录名与 Tauri 标识符必须相等（阶段 2(b) 决策 D23；SRS DAT-001 / DAT-006）。
//!
//! `application::APP_DIR_NAME` 决定 `paths::data_root()` 的目录名；Tauri 用 `identifier` 决定
//! `app_local_data_dir()`（`WebView2` 用户数据 `EBWebView\` 在那里）；NSIS 卸载器按 `${BUNDLEID}`
//! 删「应用数据」。三处任一不同步，卸载器就删不到数据或 `WebView2` 把缓存写到别处。

#[test]
fn app_dir_name_equals_tauri_identifier() {
    let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json"))
        .expect("tauri.conf.json 应是合法 JSON");
    let identifier = conf
        .get("identifier")
        .and_then(serde_json::Value::as_str)
        .expect("tauri.conf.json 应有 identifier");
    assert_eq!(application::APP_DIR_NAME, identifier);
}

#[test]
fn identifier_is_a_reverse_domain_name() {
    // NSIS 把 ${BUNDLEID} 当目录名（$LOCALAPPDATA\${BUNDLEID}），不能含路径分隔符。
    let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json"))
        .expect("tauri.conf.json 应是合法 JSON");
    let identifier = conf
        .get("identifier")
        .and_then(serde_json::Value::as_str)
        .expect("tauri.conf.json 应有 identifier");
    assert_ne!(identifier, "", "identifier 不能为空");
    assert!(
        identifier
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'),
        "identifier 只能含字母数字、'.'、'-'：{identifier}"
    );
}
