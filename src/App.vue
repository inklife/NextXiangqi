<script setup lang="ts">
import { ref, onMounted, onUnmounted, computed, nextTick } from 'vue'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import type { GameState, LinkerState, EngineState, EngineInfo, BestMove, Piece } from './types'
import * as api from './api'
import ChessBoard from './components/ChessBoard.vue'
import EngineOutput from './components/EngineOutput.vue'
import SettingsPanel from './components/SettingsPanel.vue'
import StatusBar from './components/StatusBar.vue'
import BoardEditor from './components/BoardEditor.vue'
import LinkerQuickActions from './components/LinkerQuickActions.vue'
import { useSound } from './composables/useSound'
import { useI18n, loadLanguageFromConfig } from './composables/useI18n'

const { t } = useI18n()

// Application state
const gameState = ref<GameState | null>(null)
const linkerState = ref<LinkerState>('Idle')
const engineState = ref<EngineState>('Stopped')
const activeEngineName = ref<string>('未选择')
const currentFen = ref('rnbakabnr/9/1c5c1/p1p1p1p1p/9/9/P1P1P1P1P/1C5C1/9/RNBAKABNR w - - 0 1')

// 4种路径：我方真实、我方预测、对方真实、对方预测
const myLastMove = ref<string | null>(null)        // 我方真实路径（蓝色双实线箭头）
const myBestMove = ref<string | null>(null)        // 我方预测路径（蓝色双虚线箭头）
const opponentLastMove = ref<string | null>(null)  // 对方真实路径（橙色双实线箭头）
const opponentPonderMove = ref<string | null>(null) // 对方预测路径（橙色双虚线箭头）

// 用于检测对方走棋
const lastFen = ref<string>('')
const lastBoard = ref<(Piece | null)[][] | null>(null)
const lastMovesCount = ref<number>(0)
const justExecutedMyMove = ref<boolean>(false)
const lastLinkerState = ref<LinkerState>('Idle')

// Right panel tab
const rightTab = ref<'engine' | 'settings'>('engine')

// Board editor visibility
const showBoardEditor = ref(false)

// Refs
const engineOutputRef = ref<InstanceType<typeof EngineOutput> | null>(null)

// Manual analysis
const fenInput = ref('')

// Sound
const { play, preload } = useSound()

// Tauri event unlisteners
const unlisteners: (() => void)[] = []

onMounted(async () => {
  // Show window after Vue completes DOM updates and rendering
  await nextTick();
  setTimeout(() => {
    getCurrentWindow().show();
  }, 100);

  // Load language settings from backend config
  await loadLanguageFromConfig()
  
  try {
    gameState.value = await api.getGameState()
    currentFen.value = gameState.value.fen
    lastFen.value = gameState.value.fen
    lastBoard.value = JSON.parse(JSON.stringify(gameState.value.board))
    lastMovesCount.value = gameState.value.moves.length
    
    // Load active engine name
    const config = await api.getConfig()
    if (config.engine.active_engine_id) {
      const engines = await api.getEngines()
      const activeEngine = engines.find(e => e.id === config.engine.active_engine_id)
      if (activeEngine) {
        activeEngineName.value = activeEngine.name
      }
    }
  } catch (err) {
    console.error('Init error:', err)
  }

  // Preload sounds
  preload('move', 'capture', 'check', 'start', 'stop')

  // Listen to linker events for sound + board update
  const unlisten1 = await listen<Record<string, unknown>>('linker-event', (e) => {
    const ev = e.payload as Record<string, unknown>
    const evType = ev.type as string

    if (evType === 'board_detected') {
      // Refresh game state when board is detected/changed
      api.getGameState().then(gs => {
        // 清除我方执行标志
        justExecutedMyMove.value = false
        
        // 检测是否是新开局（棋子数量回到初始状态或FEN是初始局面）
        const pieceCount = gs.board.flat().filter(p => p !== null).length
        if (pieceCount === 32 && gs.move_number === 1) {
          // 清空所有路径
          myLastMove.value = null
          myBestMove.value = null
          opponentLastMove.value = null
          opponentPonderMove.value = null
          // 清空引擎输出数据
          if (engineOutputRef.value) {
            engineOutputRef.value.clearOutput()
          }
          console.log('[New Game] Cleared all paths and engine output')
        }
        
        gameState.value = gs
        currentFen.value = gs.fen
        lastFen.value = gs.fen
        lastBoard.value = JSON.parse(JSON.stringify(gs.board))
        lastMovesCount.value = gs.moves.length
      }).catch(() => {})
    }
    if (evType === 'opponent_moved') {
      // 后端检测到对方走棋
      const mv = ev.move_str as string
      if (mv && mv.length >= 4) {
        opponentLastMove.value = mv
        console.log('[✓ Opponent Move from Backend]', mv)
        // 清空预测路径
        myBestMove.value = null
        opponentPonderMove.value = null
        // 清空引擎输出数据，准备显示新局面的分析
        if (engineOutputRef.value) {
          engineOutputRef.value.clearOutput()
        }
      }
    }
    if (evType === 'move_executed') {
      play('move')
      // 我方执行了走法
      const mv = ev.move_str as string
      if (mv && mv.length >= 4) {
        myLastMove.value = mv
        justExecutedMyMove.value = true
        console.log('[My Move]', mv)
        // 清空预测路径
        myBestMove.value = null
        opponentPonderMove.value = null
      }
      // Refresh game state
      api.getGameState().then(gs => {
        gameState.value = gs
        currentFen.value = gs.fen
        lastFen.value = gs.fen
        lastBoard.value = JSON.parse(JSON.stringify(gs.board))
        lastMovesCount.value = gs.moves.length
      }).catch(() => {})
    }
    if (evType === 'state_changed' && 'state' in ev) {
      const newState = ev.state as LinkerState
      const oldState = lastLinkerState.value
      
      console.log(`[State Change] ${oldState} -> ${newState}`)
      
      linkerState.value = newState
      lastLinkerState.value = newState
    }
    if (evType === 'executing_move') {
      // Move is being executed, could show indicator
    }
    if (evType === 'error') {
      // Error from linker
      console.warn('[Linker Error]', ev.message)
    }
  })
  unlisteners.push(unlisten1)

  // Global keyboard shortcuts (fallback: keydown on window)
  window.addEventListener('keydown', onKeyDown)
})

onUnmounted(() => {
  unlisteners.forEach(fn => fn())
  window.removeEventListener('keydown', onKeyDown)
})

function onKeyDown(e: KeyboardEvent) {
  // Ctrl+F1 → start linker (placeholder — requires window selection)
  if (e.ctrlKey && e.key === 'F1') { e.preventDefault(); /* TODO: implement quick start */ }
  // Ctrl+F2 → pause/resume linker
  if (e.ctrlKey && e.key === 'F2') {
    e.preventDefault()
    if (linkerState.value === 'Paused') {
      api.resumeLinker().catch(() => {})
    } else if (linkerState.value !== 'Idle') {
      api.pauseLinker().catch(() => {})
    }
  }
  // Ctrl+F3 → stop linker
  if (e.ctrlKey && e.key === 'F3') {
    e.preventDefault()
    api.stopLinker().catch(() => {})
  }
  // Escape → close board editor (if open)
  if (e.key === 'Escape' && showBoardEditor.value) {
    showBoardEditor.value = false
  }
}

function onEngineStarted(_id: string, name: string) {
  engineState.value = 'Ready'
  activeEngineName.value = name
}

function onEngineStopped() {
  engineState.value = 'Stopped'
  activeEngineName.value = '未选择'
}

function onEngineInfo(info: EngineInfo) {
  // 更新我方预测路径（最佳走法）
  if (info.pv && info.pv.length > 0) {
    myBestMove.value = info.pv[0]
  }
}

function onEngineBestMove(bestmove: BestMove, _elapsed: number) {
  engineState.value = 'Ready'
  // 更新对方预测路径
  opponentPonderMove.value = bestmove.ponder
}

async function analyzeCurrentPosition() {
  const fen = currentFen.value
  try {
    const config = await api.getConfig()
    const tc = config.engine.time_control
    let movetime: number | undefined
    let depth: number | undefined
    if (typeof tc === 'object' && 'MoveTime' in tc) movetime = tc.MoveTime
    if (typeof tc === 'object' && 'Depth' in tc) depth = tc.Depth
    engineState.value = 'Analyzing'
    engineOutputRef.value?.clearOutput()
    await api.engineGo(fen, [], movetime, depth)
  } catch (err) {
    console.error('Analysis error:', err)
    engineState.value = 'Ready'
  }
}

async function stopAnalysis() {
  try {
    await api.engineStop()
    engineState.value = 'Ready'
  } catch (err) {
    console.error('Stop error:', err)
  }
}

async function loadFen() {
  if (!fenInput.value.trim()) return
  try {
    gameState.value = await api.setPositionFromFen(fenInput.value.trim())
    currentFen.value = gameState.value.fen
    fenInput.value = ''
  } catch (err) {
    console.error('FEN error:', err)
  }
}

function onBoardEditorApplied(fen: string) {
  // 保留编辑器打开前的棋盘朝向（"黑分状态"：黑方在下时 red_at_bottom=false）
  const prevRedAtBottom = gameState.value?.red_at_bottom ?? true
  currentFen.value = fen
  api.getGameState().then(gs => {
    // from_fen() 硬编码 red_at_bottom=true，需还原为实际朝向
    gs.red_at_bottom = prevRedAtBottom
    gameState.value = gs
  }).catch(() => {})
  showBoardEditor.value = false
}

const yoloMySideLabel = computed(() => {
  if (!gameState.value) return '未识别'
  return gameState.value.red_at_bottom ? '红方' : '黑方'
})

function toYoloViewBoard(state: GameState): (Piece | null)[][] {
  const board = state.board
  if (state.red_at_bottom) return board

  const flipped: (Piece | null)[][] = Array.from({ length: 10 }, () => Array(9).fill(null))
  for (let row = 0; row < 10; row++) {
    for (let col = 0; col < 9; col++) {
      const piece = board[row]?.[col]
      if (!piece) continue
      flipped[9 - row][8 - col] = {
        ...piece,
      }
    }
  }
  return flipped
}

function boardToFenBoardPart(board: (Piece | null)[][]): string {
  return board.map((row) => {
    let out = ''
    let empty = 0
    for (let col = 0; col < 9; col++) {
      const piece = row?.[col]
      if (!piece) {
        empty += 1
        continue
      }
      if (empty > 0) {
        out += String(empty)
        empty = 0
      }
      const kindMap: Record<Piece['kind'], string> = {
        Jiang: 'k',
        Shi: 'a',
        Xiang: 'b',
        Ma: 'n',
        Che: 'r',
        Pao: 'c',
        Bing: 'p',
      }
      const c = kindMap[piece.kind]
      out += piece.color === 'Red' ? c.toUpperCase() : c
    }
    if (empty > 0) out += String(empty)
    return out
  }).join('/')
}

const displayFen = computed(() => {
  if (!gameState.value) return currentFen.value
  const board = toYoloViewBoard(gameState.value)
  const boardPart = boardToFenBoardPart(board)
  const side = gameState.value.side_to_move === 'Red' ? 'w' : 'b'
  return `${boardPart} ${side} - - ${gameState.value.halfmove_clock} ${gameState.value.move_number}`
})
</script>

<template>
  <div class="app-layout">
    <!-- Top Bar -->
    <div class="top-bar">
      <div class="app-title">{{ t('app.title') }}</div>
      <div class="top-actions">
        <div class="fen-bar">
          <input
            v-model="fenInput"
            :placeholder="t('topbar.fenPlaceholder')"
            class="fen-input"
            @keyup.enter="loadFen"
          />
          <button class="btn btn-sm" @click="loadFen">{{ t('topbar.load') }}</button>
        </div>
        <button class="btn btn-sm" @click="showBoardEditor = true" :title="t('topbar.edit')">{{ t('topbar.edit') }}</button>
        <button
          class="btn btn-sm btn-primary"
          :disabled="engineState === 'Stopped' || engineState === 'Analyzing'"
          @click="analyzeCurrentPosition"
        >
          {{ t('topbar.analyze') }}
        </button>
        <button
          class="btn btn-sm btn-danger"
          :disabled="engineState !== 'Analyzing'"
          @click="stopAnalysis"
        >
          {{ t('topbar.stop') }}
        </button>
      </div>
    </div>

    <!-- Main Content -->
    <div class="main-content">
      <!-- Left: Chess Board -->
      <div class="board-area">
        <ChessBoard 
          :game-state="gameState" 
          :my-last-move="myLastMove"
          :my-best-move="myBestMove"
          :opponent-last-move="opponentLastMove"
          :opponent-ponder-move="opponentPonderMove"
        />
      </div>

      <!-- Right: Engine + Settings -->
      <div class="right-panel">
        <div class="right-tabs">
          <button
            :class="['tab', { active: rightTab === 'engine' }]"
            @click="rightTab = 'engine'"
          >{{ t('tabs.board') }}</button>
          <button
            :class="['tab', { active: rightTab === 'settings' }]"
            @click="rightTab = 'settings'"
          >{{ t('tabs.settings') }}</button>
        </div>

        <div class="right-content">
          <div v-show="rightTab === 'engine'" class="right-tab-content">
            <LinkerQuickActions 
              :linker-state="linkerState"
            />
            <div class="output-section">
              <EngineOutput
                ref="engineOutputRef"
                :engine-state="engineState"
                :linker-state="linkerState"
                :game-state="gameState"
                @engine-info="onEngineInfo"
                @engine-bestmove="onEngineBestMove"
              />
            </div>
          </div>

          <div v-show="rightTab === 'settings'" class="right-tab-content">
            <SettingsPanel 
              :linker-state="linkerState" 
              :yolo-my-side="yoloMySideLabel"
              @engine-started="onEngineStarted"
              @engine-stopped="onEngineStopped"
            />
          </div>
        </div>
      </div>
    </div>

    <!-- Status Bar -->
    <StatusBar
      :linker-state="linkerState"
      :engine-state="engineState"
      :fen="displayFen"
    />

    <!-- Board Editor Modal -->
    <BoardEditor
      v-if="showBoardEditor"
      :initial-game-state="gameState"
      @close="showBoardEditor = false"
      @applied="onBoardEditorApplied"
    />
  </div>
</template>

<style>
/* === CSS Variables (Theme) === */
:root {
  --bg-primary: #ffffff;
  --bg-secondary: #f8f9fa;
  --bg-hover: #e9ecef;
  --bg-active: #e3f2fd;
  --bg-highlight: #fff8e1;
  --text-primary: #212529;
  --text-secondary: #6c757d;
  --border-color: #dee2e6;
  --color-primary: #1976d2;
  --color-success: #2e7d32;
  --color-warning: #f57f17;
  --color-danger: #c62828;
  --color-info: #0277bd;

  font-family: 'Segoe UI', 'Microsoft YaHei', system-ui, -apple-system, sans-serif;
  font-size: 14px;
  line-height: 1.5;
  color: var(--text-primary);
  background-color: var(--bg-primary);
}

@media (prefers-color-scheme: dark) {
  :root {
    --bg-primary: #1e1e1e;
    --bg-secondary: #252526;
    --bg-hover: #2a2d2e;
    --bg-active: #37373d;
    --bg-highlight: #3c3c00;
    --text-primary: #cccccc;
    --text-secondary: #858585;
    --border-color: #3e3e42;
    --color-primary: #569cd6;
    --color-success: #6a9955;
    --color-warning: #d7ba7d;
    --color-danger: #f44747;
    --color-info: #4fc1ff;
  }
}

* {
  margin: 0;
  padding: 0;
  box-sizing: border-box;
}

html, body, #app {
  height: 100%;
  overflow: hidden;
}

/* === Common Button Styles === */
.btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 6px 14px;
  border: 1px solid var(--border-color);
  border-radius: 4px;
  background: var(--bg-primary);
  color: var(--text-primary);
  cursor: pointer;
  font-size: 13px;
  font-family: inherit;
  transition: all 0.15s;
  white-space: nowrap;
}

.btn:hover:not(:disabled) {
  background: var(--bg-hover);
}

.btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.btn-sm {
  padding: 3px 10px;
  font-size: 12px;
}

.btn-primary {
  background: var(--color-primary);
  color: white;
  border-color: var(--color-primary);
}

.btn-primary:hover:not(:disabled) {
  filter: brightness(1.1);
}

.btn-success {
  background: var(--color-success);
  color: white;
  border-color: var(--color-success);
}

.btn-danger {
  background: var(--color-danger);
  color: white;
  border-color: var(--color-danger);
}

.btn-ghost {
  background: transparent;
  border-color: transparent;
  color: var(--text-secondary);
}

.btn-ghost:hover:not(:disabled) {
  color: var(--text-primary);
  background: var(--bg-hover);
}
</style>

<style scoped>
.app-layout {
  display: flex;
  flex-direction: column;
  height: 100vh;
  overflow: hidden;
}

/* Top Bar */
.top-bar {
  display: flex;
  align-items: center;
  padding: 6px 12px;
  background: var(--bg-secondary);
  border-bottom: 1px solid var(--border-color);
  gap: 16px;
  min-height: 40px;
}

.app-title {
  font-weight: 700;
  font-size: 15px;
  color: var(--color-primary);
  white-space: nowrap;
}

.top-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: 1;
}

.fen-bar {
  display: flex;
  align-items: center;
  gap: 4px;
  flex: 1;
}

.fen-input {
  flex: 1;
  padding: 4px 8px;
  border: 1px solid var(--border-color);
  border-radius: 4px;
  background: var(--bg-primary);
  color: var(--text-primary);
  font-size: 12px;
  font-family: 'Consolas', 'Courier New', monospace;
}

.fen-input:focus {
  outline: none;
  border-color: var(--color-primary);
}

/* Main Content */
.main-content {
  display: flex;
  flex: 1;
  overflow: hidden;
}

.board-area {
  flex: 0 0 auto;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 12px;
  background: var(--bg-primary);
  border-right: 1px solid var(--border-color);
}

.right-panel {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-width: 300px;
  overflow: hidden;
}

.right-tabs {
  display: flex;
  border-bottom: 1px solid var(--border-color);
  background: var(--bg-secondary);
}

.tab {
  flex: 1;
  padding: 8px;
  border: none;
  background: none;
  color: var(--text-secondary);
  cursor: pointer;
  font-size: 13px;
  font-family: inherit;
  border-bottom: 2px solid transparent;
  transition: all 0.15s;
}

.tab:hover {
  color: var(--text-primary);
  background: var(--bg-hover);
}

.tab.active {
  color: var(--color-primary);
  border-bottom-color: var(--color-primary);
}

.right-content {
  flex: 1;
  overflow: hidden;
}

.right-tab-content {
  display: flex;
  flex-direction: column;
  height: 100%;
}

.engine-section {
  flex: 0 0 auto;
  max-height: 40%;
  overflow-y: auto;
  border-bottom: 1px solid var(--border-color);
}

.output-section {
  flex: 1;
  overflow: hidden;
}
</style>