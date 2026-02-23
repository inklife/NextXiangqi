/// Integration tests for engine communication.
///
/// These tests use the actual Pikafish engine binary located at:
///   <workspace>/res/engines/Pikafish/2026-01-02/Windows/pikafish-avx2.exe
///
/// Run with:
///   cargo test --test engine_integration -- --nocapture
use std::path::PathBuf;
use std::time::Duration;

use nextxiangqi_lib::engine::{EngineEvent, EngineProcess, GoParams};

fn pikafish_path() -> PathBuf {
    // CARGO_MANIFEST_DIR = <workspace>/src-tauri
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    base.join("../res/engines/pikafish-avx2.exe")
}

const START_FEN: &str = "rnbakabnr/9/1c5c1/p1p1p1p1p/9/9/P1P1P1P1P/1C5C1/9/RNBAKABNR w - - 0 1";

/// Helper: drain events until a condition is met or timeout.
/// Returns the matching event, or panics with a message if timed out.
async fn wait_for_event<F, T>(
    rx: &mut tokio::sync::broadcast::Receiver<EngineEvent>,
    mut matcher: F,
    timeout_secs: u64,
    description: &str,
) -> T
where
    F: FnMut(EngineEvent) -> Option<T>,
{
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            panic!("Timeout waiting for: {}", description);
        }
        match tokio::time::timeout(remaining, rx.recv()).await {
            Ok(Ok(ev)) => {
                if let Some(result) = matcher(ev) {
                    return result;
                }
            }
            Ok(Err(e)) => panic!("Event channel error while waiting for {}: {}", description, e),
            Err(_) => panic!("Timeout waiting for: {}", description),
        }
    }
}

// ─── Test 1: Engine spawns and reaches Ready state ──────────────────────────
#[tokio::test]
async fn test_engine_init_ready() {
    let path = pikafish_path();
    assert!(path.exists(), "引擎文件不存在: {:?}", path);

    let engine = EngineProcess::spawn(path).await.expect("spawn failed");
    let mut rx = engine.subscribe();

    engine.init().await.expect("init send failed");

    let (protocol, name) = wait_for_event(
        &mut rx,
        |ev| match ev {
            EngineEvent::Ready { protocol, name, .. } => Some((protocol, name)),
            _ => None,
        },
        15,
        "EngineEvent::Ready",
    )
    .await;

    println!("Protocol: {:?},  Name: {}", protocol, name);
    assert!(!name.is_empty(), "引擎名称应非空");

    engine.quit().await.ok();
}

// ─── Test 2: Set position + go movetime → receive BestMove ──────────────────
#[tokio::test]
async fn test_analysis_bestmove() {
    let engine = EngineProcess::spawn(pikafish_path()).await.expect("spawn");
    let mut rx = engine.subscribe();

    engine.init().await.unwrap();

    // Wait for Ready
    wait_for_event(
        &mut rx,
        |ev| matches!(ev, EngineEvent::Ready { .. }).then_some(()),
        15,
        "Ready before go",
    )
    .await;

    // Set starting position
    engine
        .set_position(START_FEN, &[])
        .await
        .expect("set_position");

    // Analyze for 2 seconds
    engine
        .go(GoParams {
            movetime: Some(2000),
            depth: None,
            infinite: false,
        })
        .await
        .expect("go");

    let (bestmove, elapsed) = wait_for_event(
        &mut rx,
        |ev| match ev {
            EngineEvent::BestMove { bestmove, elapsed_ms } => Some((bestmove, elapsed_ms)),
            _ => None,
        },
        15,
        "BestMove",
    )
    .await;

    println!(
        "Bestmove: {:?}  (elapsed {}ms)",
        bestmove.bestmove, elapsed
    );

    // A valid UCCI/UCI move string is 4-5 chars like "h2e2" or "h2e2+"
    assert!(
        bestmove.bestmove.len() >= 4,
        "bestmove 应至少 4 个字符，got: {:?}",
        bestmove.bestmove
    );
    // Elapsed should be roughly 2000ms (allow generous tolerance for CI)
    assert!(elapsed < 10_000, "elapsed {} ms seems too long", elapsed);

    engine.quit().await.ok();
}

// ─── Test 3: Analysis returns non-trivial depth ──────────────────────────────
#[tokio::test]
async fn test_analysis_reaches_depth() {
    let engine = EngineProcess::spawn(pikafish_path()).await.expect("spawn");
    let mut rx = engine.subscribe();

    engine.init().await.unwrap();
    wait_for_event(&mut rx, |ev| matches!(ev, EngineEvent::Ready { .. }).then_some(()), 15, "Ready").await;

    engine.set_position(START_FEN, &[]).await.unwrap();
    engine
        .go(GoParams { movetime: Some(3000), depth: None, infinite: false })
        .await
        .unwrap();

    // Collect Info events until BestMove
    let mut max_depth = 0u32;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() { panic!("Timeout before BestMove"); }
        let ev = tokio::time::timeout(remaining, rx.recv()).await
            .expect("timeout")
            .expect("channel error");
        match ev {
            EngineEvent::Info(info) => {
                if let Some(d) = info.depth {
                    max_depth = max_depth.max(d);
                }
            }
            EngineEvent::BestMove { .. } => break,
            _ => {}
        }
    }

    println!("Max depth reached: {}", max_depth);
    assert!(max_depth >= 5, "搜索深度应 >= 5，got {}", max_depth);

    engine.quit().await.ok();
}

// ─── Test 4: Multiple subscribers via broadcast ──────────────────────────────
#[tokio::test]
async fn test_multiple_subscribers() {
    let engine = EngineProcess::spawn(pikafish_path()).await.expect("spawn");
    let mut rx1 = engine.subscribe();
    let mut rx2 = engine.subscribe();

    engine.init().await.unwrap();

    // Both subscribers should see Ready
    let t1 = tokio::spawn(async move {
        wait_for_event(&mut rx1, |ev| matches!(ev, EngineEvent::Ready { .. }).then_some(()), 15, "Ready on rx1").await
    });
    let t2 = tokio::spawn(async move {
        wait_for_event(&mut rx2, |ev| matches!(ev, EngineEvent::Ready { .. }).then_some(()), 15, "Ready on rx2").await
    });

    t1.await.unwrap();
    t2.await.unwrap();
    println!("Both subscribers received Ready");

    engine.quit().await.ok();
}

// ─── Test 5: go depth (fixed depth analysis) ────────────────────────────────
#[tokio::test]
async fn test_go_depth() {
    let engine = EngineProcess::spawn(pikafish_path()).await.expect("spawn");
    let mut rx = engine.subscribe();

    engine.init().await.unwrap();
    wait_for_event(&mut rx, |ev| matches!(ev, EngineEvent::Ready { .. }).then_some(()), 15, "Ready").await;

    engine.set_position(START_FEN, &[]).await.unwrap();
    engine.go(GoParams { movetime: None, depth: Some(8), infinite: false }).await.unwrap();

    let (bm, elapsed) = wait_for_event(
        &mut rx,
        |ev| match ev {
            EngineEvent::BestMove { bestmove, elapsed_ms } => Some((bestmove, elapsed_ms)),
            _ => None,
        },
        30,
        "BestMove depth 8",
    ).await;

    println!("Depth-8 bestmove: {:?}  elapsed {}ms", bm.bestmove, elapsed);
    assert!(bm.bestmove.len() >= 4);

    engine.quit().await.ok();
}

// ─── Test 6: Stop analysis early ────────────────────────────────────────────
#[tokio::test]
async fn test_stop_analysis() {
    let engine = EngineProcess::spawn(pikafish_path()).await.expect("spawn");
    let mut rx = engine.subscribe();

    engine.init().await.unwrap();
    wait_for_event(&mut rx, |ev| matches!(ev, EngineEvent::Ready { .. }).then_some(()), 15, "Ready").await;

    engine.set_position(START_FEN, &[]).await.unwrap();
    // Start infinite analysis
    engine.go(GoParams { movetime: None, depth: None, infinite: true }).await.unwrap();

    // Wait a moment then stop
    tokio::time::sleep(Duration::from_millis(500)).await;
    engine.stop().await.unwrap();

    // Should receive BestMove after stop
    let bm = wait_for_event(
        &mut rx,
        |ev| match ev {
            EngineEvent::BestMove { bestmove, .. } => Some(bestmove),
            _ => None,
        },
        10,
        "BestMove after stop",
    ).await;

    println!("BestMove after stop: {:?}", bm.bestmove);
    assert!(bm.bestmove.len() >= 4);

    engine.quit().await.ok();
}

// ─── Test 7: Position with moves history ────────────────────────────────────
#[tokio::test]
async fn test_position_with_moves() {
    let engine = EngineProcess::spawn(pikafish_path()).await.expect("spawn");
    let mut rx = engine.subscribe();

    engine.init().await.unwrap();
    wait_for_event(&mut rx, |ev| matches!(ev, EngineEvent::Ready { .. }).then_some(()), 15, "Ready").await;

    // Some opening moves in UCCI coordinate notation
    let moves = vec!["h2e2".to_string(), "h7e7".to_string()];
    engine.set_position(START_FEN, &moves).await.unwrap();
    engine.go(GoParams { movetime: Some(1000), depth: None, infinite: false }).await.unwrap();

    let bm = wait_for_event(
        &mut rx,
        |ev| match ev {
            EngineEvent::BestMove { bestmove, .. } => Some(bestmove),
            _ => None,
        },
        15,
        "BestMove with moves history",
    ).await;

    println!("After moves {:?}: best={:?}", moves, bm.bestmove);
    assert!(bm.bestmove.len() >= 4);

    engine.quit().await.ok();
}

// ─── Test 7: Custom FEN position analysis ───────────────────────────────────
#[tokio::test]
async fn test_custom_fen_position() {
    // Try a simpler position first - just a few moves from start
    let simple_fen = "rnbakabnr/9/1c5c1/p1p1p1p1p/9/2P6/P3P1P1P/1C5C1/9/RNBAKAB1R w - - 0 2";
    
    println!("\n=== 测试简单FEN: {} ===", simple_fen);
    let engine = EngineProcess::spawn(pikafish_path()).await.expect("spawn");
    let mut rx = engine.subscribe();

    engine.init().await.unwrap();
    wait_for_event(&mut rx, |ev| matches!(ev, EngineEvent::Ready { .. }).then_some(()), 15, "Ready").await;

    engine.set_position(simple_fen, &[]).await.unwrap();
    tokio::time::sleep(tokio::time::Duration::from_millis(200)).await;
    
    engine.go(GoParams { 
        movetime: Some(1000), 
        depth: None, 
        infinite: false 
    }).await.unwrap();

    let bestmove = wait_for_event(
        &mut rx,
        |ev| match ev {
            EngineEvent::BestMove { bestmove, .. } => Some(bestmove),
            _ => None,
        },
        5,
        "BestMove for simple FEN",
    ).await;
    
    println!("简单FEN最佳着法: {:?}", bestmove.bestmove);
    
    engine.quit().await.ok();
    
    // Now try the original FEN
    println!("\n=== 测试原始FEN ===");
    let custom_fen = "R1BAK2NR/4A4/1CN1B2C1/P3P1P1P/2r6/9/p3p1p1p/2c4c1/9/rnbakabnr b - - 0 1";
    
    let engine2 = EngineProcess::spawn(pikafish_path()).await.expect("spawn");
    let mut rx2 = engine2.subscribe();

    println!("初始化引擎...");
    engine2.init().await.unwrap();
    wait_for_event(&mut rx2, |ev| {
        println!("Ready事件: 协议={:?}", match &ev {
            EngineEvent::Ready { protocol, .. } => Some(protocol),
            _ => None,
        });
        matches!(ev, EngineEvent::Ready { .. }).then_some(())
    }, 15, "Ready").await;

    println!("设置位置: {}", custom_fen);
    engine2.set_position(custom_fen, &[]).await.unwrap();
    
    // Longer delay to ensure position is set
    tokio::time::sleep(tokio::time::Duration::from_millis(300)).await;
    
    println!("开始分析...");
    engine2.go(GoParams { 
        movetime: Some(1000), 
        depth: None, 
        infinite: false 
    }).await.unwrap();

    // Wait for events
    let mut event_count = 0;
    let start_time = tokio::time::Instant::now();
    
    loop {
        event_count += 1;
        match tokio::time::timeout(tokio::time::Duration::from_secs(5), rx2.recv()).await {
            Ok(Ok(ev)) => {
                let elapsed = start_time.elapsed().as_millis();
                println!("[{}ms] 事件 #{}: {:?}", elapsed, event_count, ev);
                match &ev {
                    EngineEvent::Info(info) => {
                        println!("  分析信息: depth={:?} score={:?}", info.depth, info.score);
                    }
                    EngineEvent::BestMove { bestmove, elapsed_ms } => {
                        println!("最佳着法: {:?} ({}ms)", bestmove.bestmove, elapsed_ms);
                        assert!(bestmove.bestmove.len() >= 4);
                        println!("测试成功!");
                        break;
                    }
                    EngineEvent::Error { message } => {
                        println!("!!! 引擎错误: {} !!!", message);
                        panic!("引擎错误: {}", message);
                    }
                    _ => {}
                }
            }
            Ok(Err(e)) => panic!("通道错误: {}", e),
            Err(_) => panic!("超时: 收到 {} 个事件", event_count - 1),
        }
    }

    engine2.quit().await.ok();
}
