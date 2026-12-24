use serde::Deserialize;

#[derive(Deserialize)]
pub struct Config {
    pub kanata: Keyboard,
}

#[derive(Deserialize)]
pub struct Keyboard {
    pub keys: Vec<String>,
    pub rows: Vec<usize>,
}

impl Config {
    pub fn example() -> Self {
        serde_json::from_str(include_str!("../assets/keyboard.json"))
            .expect("valid bundled keyboard")
    }
}

#[test]
fn physical_layout_has_unique_stable_positions() {
    let kb = Config::example().kanata;
    assert!(!kb.rows.contains(&0));
    assert_eq!(kb.rows.iter().sum::<usize>(), kb.keys.len());
    assert_eq!(
        kb.keys
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        kb.keys.len()
    );
    assert_eq!(kb.keys[13], "grv");
}
