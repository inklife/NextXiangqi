pub mod types;

pub use types::*;

use anyhow::Context;
use reqwest::Client;

// ─── Cloud book query ─────────────────────────────────────────────────────────

/// Query chessdb.cn for book moves for the given FEN.
/// Returns parsed book moves on success.
pub async fn query_cloud(
    base_url: &str,
    fen: &str,
) -> anyhow::Result<Vec<BookMove>> {
    let url = format!("{}?action=queryall&board={}", base_url, urlencoded(fen));
    log::info!("云库查询 FEN: {}", fen);
    log::debug!("云库查询 URL: {}", url);
    let client = Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .context("创建 HTTP 客户端失败")?;

    let resp = client
        .get(&url)
        .send()
        .await
        .context("请求云库失败")?;

    if !resp.status().is_success() {
        anyhow::bail!("云库返回错误状态: {}", resp.status());
    }

    let text = resp.text().await.context("读取云库响应失败")?;
    log::info!("云库响应: {}", text);
    parse_chessdb_response(&text)
}

/// Validate board legality by querying chessdb.cn
/// Returns (is_valid, error_message)
pub async fn validate_board(
    base_url: &str,
    fen: &str,
) -> (bool, Option<String>) {
    let url = format!("{}?action=queryall&board={}", base_url, urlencoded(fen));
    log::debug!("局面合法性检查 FEN: {}", fen);
    
    let client = match Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build() {
        Ok(c) => c,
        Err(e) => {
            log::warn!("创建 HTTP 客户端失败: {}", e);
            return (true, Some("无法创建客户端".to_string())); // 假定合法，避免误判
        }
    };

    let resp = match client.get(&url).send().await {
        Ok(r) => r,
        Err(e) => {
            log::warn!("云库请求失败: {}", e);
            return (true, Some("网络请求失败".to_string())); // 假定合法
        }
    };

    if !resp.status().is_success() {
        log::warn!("云库返回错误状态: {}", resp.status());
        return (true, Some(format!("HTTP {}", resp.status())));
    }

    let text = match resp.text().await {
        Ok(t) => t,
        Err(e) => {
            log::warn!("读取云库响应失败: {}", e);
            return (true, Some("读取响应失败".to_string()));
        }
    };

    log::info!("云库合法性检查响应: {}", text);

    // Check for invalid board indicator
    if text.contains("invalid") {
        return (false, Some("云库返回 invalid board".to_string()));
    }
    
    // Check for unknown/error
    if text.contains("unknown") && !text.contains("move:") {
        return (true, Some("云库未知局面（可能合法但未收录）".to_string()));
    }

    (true, None)
}

/// Parse chessdb.cn response format:
/// `action:queryall|move:h2e2,winrate:55.0,score:100;move:b0c2,...`
fn parse_chessdb_response(text: &str) -> anyhow::Result<Vec<BookMove>> {
    // Check for no-move response
    if text.contains("action:nobestmove") || text.contains("unknown") {
        return Ok(vec![]);
    }

    let mut moves = Vec::new();

    // Strip "action:queryall|" prefix
    let data = if let Some(pos) = text.find('|') {
        &text[pos + 1..]
    } else {
        &text[..]
    };

    for entry in data.split(';') {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let mut mv_str = None;
        let mut score = None;
        let mut win_rate = None;

        for kv in entry.split(',') {
            let kv = kv.trim();
            if let Some(v) = kv.strip_prefix("move:") {
                mv_str = Some(v.to_string());
            } else if let Some(v) = kv.strip_prefix("score:") {
                score = v.parse::<i32>().ok();
            } else if let Some(v) = kv.strip_prefix("winrate:") {
                win_rate = v.parse::<f64>().ok().map(|r| r / 100.0);
            }
        }

        if let Some(mv) = mv_str {
            moves.push(BookMove {
                mv,
                score,
                win_rate,
                draw_rate: None,
                note: None,
            });
        }
    }

    Ok(moves)
}

/// Select a move from a list according to strategy.
pub fn select_book_move(moves: &[BookMove], strategy: BookStrategy) -> Option<&BookMove> {
    if moves.is_empty() {
        return None;
    }
    match strategy {
        BookStrategy::BestScore => moves.iter().max_by_key(|m| m.score.unwrap_or(i32::MIN)),
        BookStrategy::BestWinRate => moves
            .iter()
            .max_by(|a, b| {
                a.win_rate
                    .unwrap_or(0.0)
                    .partial_cmp(&b.win_rate.unwrap_or(0.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
        BookStrategy::RandomPositive => {
            let pos: Vec<_> = moves.iter().filter(|m| m.score.unwrap_or(0) > 0).collect();
            let pool: Vec<_> = if pos.is_empty() {
                moves.iter().collect()
            } else {
                pos
            };
            random_pick(&pool)
        }
        BookStrategy::FullRandom => {
            let pool: Vec<_> = moves.iter().collect();
            random_pick(&pool)
        }
    }
}

fn random_pick<'a>(items: &[&'a BookMove]) -> Option<&'a BookMove> {
    if items.is_empty() {
        return None;
    }
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos() as usize;
    Some(items[nanos % items.len()])
}

/// Simple URL encoding for FEN strings (replace spaces with %20).
fn urlencoded(s: &str) -> String {
    s.replace(' ', "%20")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_empty_response() {
        let result = parse_chessdb_response("action:nobestmove").unwrap();
        assert!(result.is_empty());
    }

    #[test]
    fn parse_valid_response() {
        let resp = "action:queryall|move:h2e2,score:100,winrate:55.5;move:b0c2,score:80,winrate:50.0";
        let moves = parse_chessdb_response(resp).unwrap();
        assert_eq!(moves.len(), 2);
        assert_eq!(moves[0].mv, "h2e2");
        assert_eq!(moves[0].score, Some(100));
        assert!((moves[0].win_rate.unwrap() - 0.555).abs() < 0.001);
    }

    #[test]
    fn select_best_score() {
        let moves = vec![
            BookMove { mv: "a".to_string(), score: Some(50), win_rate: None, draw_rate: None, note: None },
            BookMove { mv: "b".to_string(), score: Some(100), win_rate: None, draw_rate: None, note: None },
        ];
        let picked = select_book_move(&moves, BookStrategy::BestScore).unwrap();
        assert_eq!(picked.mv, "b");
    }
}
