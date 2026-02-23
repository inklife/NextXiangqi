use super::types::*;

/// Parse an "option" line from engine output into an EngineOption.
///
/// Format: `option name <name> type <type> [default <default>] [min <min>] [max <max>] [var <var>]*`
pub fn parse_option_line(line: &str) -> Option<EngineOption> {
    let line = line.trim();
    let prefix = if line.starts_with("option name ") {
        "option name "
    } else {
        return None;
    };
    let rest = &line[prefix.len()..];

    // Find "type " keyword to split name and type definition
    let type_idx = rest.find(" type ")?;
    let name = rest[..type_idx].to_string();
    let type_rest = &rest[type_idx + 6..]; // skip " type "

    let option_type = parse_option_type(type_rest)?;
    Some(EngineOption { name, option_type })
}

fn parse_option_type(s: &str) -> Option<EngineOptionType> {
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.is_empty() {
        return None;
    }

    match parts[0] {
        "check" => {
            let default = find_value(&parts, "default")
                .map(|v| v == "true")
                .unwrap_or(false);
            Some(EngineOptionType::Check { default })
        }
        "spin" => {
            let default = find_value(&parts, "default")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let min = find_value(&parts, "min")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let max = find_value(&parts, "max")
                .and_then(|v| v.parse().ok())
                .unwrap_or(100);
            Some(EngineOptionType::Spin { default, min, max })
        }
        "combo" => {
            let default = find_value(&parts, "default").unwrap_or_default();
            let mut options = Vec::new();
            let mut i = 0;
            while i < parts.len() {
                if parts[i] == "var" && i + 1 < parts.len() {
                    // Collect everything until next keyword
                    let mut val = parts[i + 1].to_string();
                    i += 2;
                    while i < parts.len() && parts[i] != "var" && parts[i] != "default" {
                        val.push(' ');
                        val.push_str(parts[i]);
                        i += 1;
                    }
                    options.push(val);
                } else {
                    i += 1;
                }
            }
            Some(EngineOptionType::Combo { default, options })
        }
        "button" => Some(EngineOptionType::Button),
        "string" => {
            let default = find_value(&parts, "default").unwrap_or_default();
            Some(EngineOptionType::String { default })
        }
        _ => None,
    }
}

fn find_value(parts: &[&str], key: &str) -> Option<String> {
    parts
        .iter()
        .position(|&p| p == key)
        .and_then(|i| parts.get(i + 1))
        .map(|s| s.to_string())
}

/// Parse an "info" line from engine output.
///
/// Format: `info depth <n> seldepth <n> score cp <n> time <n> nodes <n> nps <n> pv <moves...>`
pub fn parse_info_line(line: &str) -> Option<EngineInfo> {
    let line = line.trim();
    if !line.starts_with("info ") {
        return None;
    }

    let parts: Vec<&str> = line.split_whitespace().collect();
    let mut info = EngineInfo::default();
    let mut i = 1; // skip "info"

    while i < parts.len() {
        match parts[i] {
            "depth" => {
                if i + 1 < parts.len() {
                    info.depth = parts[i + 1].parse().ok();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "seldepth" => {
                if i + 1 < parts.len() {
                    info.seldepth = parts[i + 1].parse().ok();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "multipv" => {
                if i + 1 < parts.len() {
                    info.multipv = parts[i + 1].parse().ok();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "score" => {
                if i + 2 < parts.len() {
                    match parts[i + 1] {
                        "cp" => {
                            if let Ok(cp) = parts[i + 2].parse::<i32>() {
                                info.score = Some(Score::Cp(cp));
                            }
                            i += 3;
                        }
                        "mate" => {
                            if let Ok(m) = parts[i + 2].parse::<i32>() {
                                info.score = Some(Score::Mate(m));
                            }
                            i += 3;
                        }
                        _ => {
                            i += 2;
                        }
                    }
                } else {
                    i += 1;
                }
            }
            "time" => {
                if i + 1 < parts.len() {
                    info.time = parts[i + 1].parse().ok();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "nodes" => {
                if i + 1 < parts.len() {
                    info.nodes = parts[i + 1].parse().ok();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "nps" => {
                if i + 1 < parts.len() {
                    info.nps = parts[i + 1].parse().ok();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "pv" => {
                // Everything after "pv" is the principal variation
                info.pv = parts[i + 1..].iter().map(|s| s.to_string()).collect();
                break;
            }
            _ => {
                i += 1;
            }
        }
    }

    // Only return if we have at least depth or score
    if info.depth.is_some() || info.score.is_some() {
        Some(info)
    } else {
        None
    }
}

/// Parse a "bestmove" line from engine output.
///
/// Format: `bestmove <move> [ponder <move>]`
pub fn parse_bestmove_line(line: &str) -> Option<BestMove> {
    let line = line.trim();
    if !line.starts_with("bestmove ") {
        return None;
    }

    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() < 2 {
        return None;
    }

    let bestmove = parts[1].to_string();
    if bestmove == "(none)" || bestmove == "null" {
        return None;
    }

    let ponder = if parts.len() >= 4 && parts[2] == "ponder" {
        let p = parts[3].to_string();
        if p == "(none)" || p == "null" {
            None
        } else {
            Some(p)
        }
    } else {
        None
    };

    Some(BestMove { bestmove, ponder })
}

/// Parse "id name <name>" line
pub fn parse_id_name(line: &str) -> Option<String> {
    let line = line.trim();
    if line.starts_with("id name ") {
        Some(line["id name ".len()..].to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_option_spin() {
        let line = "option name Threads type spin default 1 min 1 max 1024";
        let opt = parse_option_line(line).unwrap();
        assert_eq!(opt.name, "Threads");
        match opt.option_type {
            EngineOptionType::Spin { default, min, max } => {
                assert_eq!(default, 1);
                assert_eq!(min, 1);
                assert_eq!(max, 1024);
            }
            _ => panic!("Expected Spin"),
        }
    }

    #[test]
    fn test_parse_option_check() {
        let line = "option name Ponder type check default false";
        let opt = parse_option_line(line).unwrap();
        assert_eq!(opt.name, "Ponder");
        match opt.option_type {
            EngineOptionType::Check { default } => {
                assert!(!default);
            }
            _ => panic!("Expected Check"),
        }
    }

    #[test]
    fn test_parse_info_line() {
        let line = "info depth 20 seldepth 30 score cp 150 time 1234 nodes 5000000 nps 4050000 pv e2e4 e7e5 g1f3";
        let info = parse_info_line(line).unwrap();
        assert_eq!(info.depth, Some(20));
        assert_eq!(info.seldepth, Some(30));
        assert!(matches!(info.score, Some(Score::Cp(150))));
        assert_eq!(info.time, Some(1234));
        assert_eq!(info.nodes, Some(5000000));
        assert_eq!(info.nps, Some(4050000));
        assert_eq!(info.pv, vec!["e2e4", "e7e5", "g1f3"]);
    }

    #[test]
    fn test_parse_info_mate() {
        let line = "info depth 15 score mate 3 pv h2e2 e8e9 e2e9";
        let info = parse_info_line(line).unwrap();
        assert!(matches!(info.score, Some(Score::Mate(3))));
    }

    #[test]
    fn test_parse_bestmove() {
        let line = "bestmove h2e2 ponder e8e9";
        let bm = parse_bestmove_line(line).unwrap();
        assert_eq!(bm.bestmove, "h2e2");
        assert_eq!(bm.ponder, Some("e8e9".to_string()));
    }

    #[test]
    fn test_parse_bestmove_no_ponder() {
        let line = "bestmove a0a1";
        let bm = parse_bestmove_line(line).unwrap();
        assert_eq!(bm.bestmove, "a0a1");
        assert_eq!(bm.ponder, None);
    }

    #[test]
    fn test_parse_id_name() {
        assert_eq!(
            parse_id_name("id name Pikafish 2024-01-01"),
            Some("Pikafish 2024-01-01".to_string())
        );
        assert_eq!(parse_id_name("id author test"), None);
    }
}
