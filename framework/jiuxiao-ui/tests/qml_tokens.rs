use jiuxiao_ui::tokens::harmony::*;

#[test]
fn qml_colours_match_rust() {
    let qml = include_str!("../qml/JiuXiaoTokens.qml");
    for [r, g, b] in [BRAND, SUCCESS, WARNING, DANGER] {
        assert!(qml.contains(&format!("#{r:02X}{g:02X}{b:02X}")));
    }
}
