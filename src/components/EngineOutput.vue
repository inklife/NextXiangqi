<script setup lang="ts">
import { ref, onMounted, computed } from 'vue'
import { listen } from '@tauri-apps/api/event'
import type { EngineEvent, EngineInfo, BestMove, Score, EngineState, LinkerState, GameState, Piece, PieceColor } from '../types'
import { iccsToChineseMove, iccsSequenceToChineseNotation } from '../utils/moveNotation'
import { useI18n } from '../composables/useI18n'

const { t } = useI18n()

const props = defineProps<{
  engineState: EngineState
  linkerState: LinkerState
  gameState: GameState | null
}>()

const emit = defineEmits<{
  (e: 'engine-info', info: EngineInfo): void
  (e: 'engine-bestmove', bestmove: BestMove, elapsed: number): void
}>()

// Engine output tracking
const infoLines = ref<EngineInfo[]>([])
const currentDepth = ref<number>(0)
const currentScore = ref<string>('-')
const currentScoreValue = ref<number>(0)
const isIdleScore = ref<boolean>(false)
const currentNps = ref<string>('-')
const currentTime = ref<string>('-')
const pvLines = ref<string[][]>([])
const lastBestMove = ref<string>('')
const lastPonder = ref<string>('')
const lastElapsed = ref<number>(0)
const hasEngineOutput = ref<boolean>(false)
const usingBook = ref<boolean>(false)
const bookSource = ref<string>('')
const analyzingSide = ref<PieceColor | undefined>(undefined)

// 获取当前棋盘用于坐标转换
function getCurrentBoard(): (Piece | null)[][] | null {
  return props.gameState?.board ?? null
}

// 转换为中文记法
const chineseLastBestMove = computed(() => {
  const board = getCurrentBoard()
  const redAtBottom = props.gameState?.red_at_bottom ?? true
  // 使用 analyzingSide，如果未设置则 fallback 到当前 side_to_move
  const sideToMove: PieceColor | undefined = analyzingSide.value ?? props.gameState?.side_to_move
  const move = lastBestMove.value
  
  // 优先使用 lastBestMove，如果没有则从 PV 获取
  let moveToTranslate = move
  let moverSide: PieceColor | undefined = sideToMove
  
  if (!moveToTranslate && pvLines.value.length > 0 && pvLines.value[0].length > 0) {
    moveToTranslate = pvLines.value[0][0]
  }
  
  if (!moveToTranslate) return ''
  
  const translated = iccsToChineseMove(moveToTranslate, board, redAtBottom, moverSide)
  
  // 如果翻译失败（返回原始 ICCS 格式），尝试显示 PV 的第二个走法（对方走法）
  if (translated === moveToTranslate && pvLines.value.length > 0 && pvLines.value[0].length > 1) {
    const opponentSide: PieceColor | undefined = sideToMove === 'Red' ? 'Black' : sideToMove === 'Black' ? 'Red' : undefined
    return iccsToChineseMove(pvLines.value[0][1], board, redAtBottom, opponentSide)
  }
  
  // 如果翻译失败且没有其他走法可显示，返回空字符串
  return translated === moveToTranslate ? '' : translated
})

const chineseLastPonder = computed(() => {
  const board = getCurrentBoard()
  const redAtBottom = props.gameState?.red_at_bottom ?? true
  // 使用 analyzingSide，如果未设置则 fallback 到当前 side_to_move
  const sideToMove: PieceColor | undefined = analyzingSide.value ?? props.gameState?.side_to_move
  const ponderSide: PieceColor | undefined = sideToMove === 'Red' ? 'Black' : sideToMove === 'Black' ? 'Red' : undefined
  const move = lastPonder.value
  
  // 优先使用 lastPonder，如果没有则从 PV 获取第二步
  let moveToTranslate = move
  let moverSide: PieceColor | undefined = ponderSide
  
  if (!moveToTranslate && pvLines.value.length > 0 && pvLines.value[0].length > 1) {
    moveToTranslate = pvLines.value[0][1]
  }
  
  if (!moveToTranslate) return ''
  
  const translated = iccsToChineseMove(moveToTranslate, board, redAtBottom, moverSide)
  
  // 如果翻译失败（返回原始 ICCS 格式），尝试显示 PV 的第三个走法（如果有的话）
  if (translated === moveToTranslate && pvLines.value.length > 0 && pvLines.value[0].length > 2) {
    return iccsToChineseMove(pvLines.value[0][2], board, redAtBottom, sideToMove)
  }
  
  // 如果翻译失败且没有其他走法可显示，返回空字符串
  return translated === moveToTranslate ? '' : translated
})

const chinesePvLines = computed(() => {
  const board = getCurrentBoard()
  // 使用 analyzingSide，如果未设置则 fallback 到当前 side_to_move
  const sideToMove = analyzingSide.value ?? props.gameState?.side_to_move ?? 'Red'
  if (!board) return pvLines.value.map(pv => pv.join(' '))
  
  return pvLines.value.map(pv => {
    if (pv.length === 0) return ''
    
    // 尝试翻译所有走法
    const chineseMoves = iccsSequenceToChineseNotation(pv, board, sideToMove)
    
    // 检查第一个走法是否翻译成功（如果翻译后还是原始的 ICCS 格式，说明翻译失败）
    if (chineseMoves.length > 0 && chineseMoves[0] === pv[0]) {
      // 第一个走法翻译失败（在当前棋盘上找不到对应棋子），跳过它
      // 这种情况通常发生在我方走棋后，PV 还是基于旧棋盘的
      if (pv.length > 1) {
        // 从第二个走法开始翻译，轮到对方走
        const opponentSide = sideToMove === 'Red' ? 'Black' : 'Red'
        const remainingMoves = iccsSequenceToChineseNotation(pv.slice(1), board, opponentSide)
        return remainingMoves.join(' ')
      }
      return '' // 如果只有一个走法且翻译失败，返回空字符串
    }
    
    return chineseMoves.join(' ')
  })
})

const linkerStateLabel = computed(() => {
  const map: Record<string, string> = {
    'Idle': t('status.linker.idle'),
    'WaitingForBoard': t('status.linker.scanning'),
    'WaitingForOpponent': t('status.linker.waitingOpponent'),
    'Analyzing': t('status.engine.analyzing'),
    'Moving': t('status.linker.myTurn'),
    'Verifying': t('status.linker.myTurn'),
    'Paused': t('status.linker.paused'),
    'Error': t('common.error'),
  }
  return props.linkerState ? (map[props.linkerState] || props.linkerState) : t('status.linker.idle')
})

function formatScore(score: Score | null): string {
  if (!score) {
    isIdleScore.value = false
    return '-'
  }
  if ('Cp' in score) {
    currentScoreValue.value = score.Cp
    isIdleScore.value = false
    return score.Cp.toString()
  }
  if ('Mate' in score) {
    // 特殊处理 Mate(0)：显示为绿色的"休息中"
    if (score.Mate === 0) {
      currentScoreValue.value = 0
      isIdleScore.value = true
      return t('engineOutput.idle')
    }
    currentScoreValue.value = score.Mate > 0 ? 100000 : -100000
    isIdleScore.value = false
    return score.Mate > 0 ? `${t('engineOutput.mateIn')} ${score.Mate}` : `${t('engineOutput.matedIn')} ${score.Mate}`
  }
  isIdleScore.value = false
  return '-'
}

function formatNps(nps: number | null): string {
  if (!nps) return '-'
  if (nps >= 1_000_000) return `${(nps / 1_000_000).toFixed(1)}M`
  if (nps >= 1_000) return `${(nps / 1_000).toFixed(1)}K`
  return nps.toString()
}

function formatTime(ms: number | null): string {
  if (ms === null) return '-'
  if (ms < 1000) return `${ms}ms`
  return `${(ms / 1000).toFixed(1)}s`
}

onMounted(async () => {
  // Listen to linker events for book moves
  await listen<Record<string, unknown>>('linker-event', (event) => {
    const ev = event.payload as Record<string, unknown>
    const evType = ev.type as string
    
    if (evType === 'executing_move') {
      // 当执行走法时，如果没有引擎输出，则认为是使用了云库
      if (!hasEngineOutput.value && currentDepth.value === 0) {
        usingBook.value = true
        bookSource.value = t('engineOutput.cloudBook')
      }
    }
  })
  
  await listen<EngineEvent>('engine-event', (event) => {
    const data = event.payload
    if (data.type === 'Info') {
      const info = data as EngineInfo
      hasEngineOutput.value = true
      usingBook.value = false
      // 在引擎分析开始时捕获当前走棋方，避免后续 side_to_move 切换后翻译错误
      if (!analyzingSide.value) {
        analyzingSide.value = props.gameState?.side_to_move
      }
      
      if (info.depth) currentDepth.value = info.depth
      if (info.score) currentScore.value = formatScore(info.score)
      if (info.nps) currentNps.value = formatNps(info.nps)
      if (info.time !== null && info.time !== undefined) currentTime.value = formatTime(info.time)

      // Update PV lines (MultiPV support)
      const pvIdx = (info.multipv ?? 1) - 1
      // Ensure array has enough slots
      if (pvIdx >= pvLines.value.length) {
        pvLines.value = [...pvLines.value, ...Array(pvIdx - pvLines.value.length + 1).fill([])]
      }
      // Update the PV line (create new array to trigger reactivity)
      const newPvLines = [...pvLines.value]
      newPvLines[pvIdx] = info.pv
      pvLines.value = newPvLines

      // Keep last 50 info lines
      infoLines.value.push(info)
      if (infoLines.value.length > 50) {
        infoLines.value.shift()
      }

      emit('engine-info', info)
    } else if (data.type === 'BestMove') {
      lastBestMove.value = data.bestmove.bestmove
      lastPonder.value = data.bestmove.ponder ?? ''
      lastElapsed.value = data.elapsed_ms
      
      // 如果没有引擎输出但有bestmove，可能是使用了开局库
      if (!hasEngineOutput.value && currentDepth.value === 0) {
        usingBook.value = true
        bookSource.value = t('engineOutput.cloudBook')
      }
      
      emit('engine-bestmove', data.bestmove, data.elapsed_ms)
    }
  })
})

function clearOutput() {
  infoLines.value = []
  pvLines.value = []
  currentDepth.value = 0
  currentScore.value = '-'
  currentNps.value = '-'
  currentTime.value = '-'
  lastBestMove.value = ''
  lastPonder.value = ''
  lastElapsed.value = 0
  hasEngineOutput.value = false
  usingBook.value = false
  bookSource.value = ''
  analyzingSide.value = undefined
}

defineExpose({ clearOutput })
</script>

<template>
  <div class="engine-output">
    <div class="engine-stats">
      <div class="stat-item">
        <span class="stat-label">{{ t('engineOutput.status') }}</span>
        <span class="stat-value" :class="'state-' + (linkerState || 'idle').toLowerCase()">
          {{ linkerStateLabel }}
        </span>
      </div>
      <div class="stat-item">
        <span class="stat-label">{{ t('engineOutput.depth') }}</span>
        <span class="stat-value">{{ currentDepth || '-' }}</span>
      </div>
      <div class="stat-item">
        <span class="stat-label">{{ t('engineOutput.score') }}</span>
        <span class="stat-value" :class="{
          'score-positive': currentScoreValue > 0 && !isIdleScore,
          'score-negative': currentScoreValue < 0,
          'score-idle': isIdleScore
        }">{{ currentScore }}</span>
      </div>
      <div class="stat-item">
        <span class="stat-label">{{ t('engineOutput.speed') }}</span>
        <span class="stat-value">{{ currentNps }}</span>
      </div>
      <div class="stat-item">
        <span class="stat-label">{{ t('engineOutput.time') }}</span>
        <span class="stat-value">{{ currentTime }}</span>
      </div>
    </div>

    <div v-if="chineseLastBestMove" class="bestmove-line">
      <span class="bm-label">{{ t('engineOutput.bestMove') }}</span>
      <span class="bm-value">{{ chineseLastBestMove }}</span>
      <span v-if="chineseLastPonder" class="bm-ponder"> ({{ t('engineOutput.ponder') }}{{ chineseLastPonder }})</span>
      <span class="bm-elapsed"> {{ formatTime(lastElapsed) }}</span>
      <span v-if="usingBook" class="bm-book-badge">📖 {{ bookSource }}</span>
    </div>

    <div class="pv-section">
      <div class="section-title">{{ t('engineOutput.pv') }}</div>
      <div v-if="chinesePvLines.length === 0" class="pv-empty">
        <span v-if="usingBook" class="book-indicator">✔ {{ t('engineOutput.usingBook') }}{{ bookSource }}</span>
        <span v-else class="waiting-text">{{ t('engineOutput.noOutput') }}</span>
      </div>
      <div v-for="(pvChinese, idx) in chinesePvLines" :key="idx" class="pv-line">
        <span class="pv-idx">{{ idx + 1 }}.</span>
        <span class="pv-moves">{{ pvChinese }}</span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.engine-output {
  display: flex;
  flex-direction: column;
  height: 100%;
  font-size: 13px;
}

.engine-stats {
  display: grid;
  grid-template-columns: repeat(5, 1fr);
  gap: 4px;
  padding: 8px;
  background: var(--bg-secondary);
  border-bottom: 1px solid var(--border-color);
}

.stat-item {
  display: flex;
  flex-direction: column;
  align-items: center;
}

.stat-label {
  font-size: 11px;
  color: var(--text-secondary);
}

.stat-value {
  font-weight: 600;
  font-family: 'Consolas', 'Courier New', monospace;
}

.state-analyzing { color: var(--color-info); }
.state-ready { color: var(--color-success); }
.state-pondering { color: var(--color-warning); }
.state-stopped { color: var(--text-secondary); }
.state-error { color: var(--color-danger); }
.state-idle { color: var(--text-secondary); }
.state-waitingforboard { color: #f59e0b; }
.state-waitingforopponent { color: #f59e0b; }
.state-moving { color: #10b981; }
.state-verifying { color: #10b981; }
.state-paused { color: #6b7280; }

.score-positive { color: #22c55e; }
.score-negative { color: #ef4444; }
.score-idle { color: #22c55e; }

.bestmove-line {
  padding: 6px 8px;
  background: var(--bg-highlight);
  border-bottom: 1px solid var(--border-color);
  font-family: 'Consolas', 'Courier New', monospace;
}

.bm-label { color: var(--text-secondary); }
.bm-value { color: var(--color-primary); font-weight: 600; }
.bm-ponder { color: var(--text-secondary); }
.bm-elapsed { color: var(--text-secondary); font-size: 11px; }
.bm-book-badge { 
  color: #8b5cf6; 
  font-weight: 600; 
  margin-left: 8px;
  background: #f3e8ff;
  padding: 2px 6px;
  border-radius: 3px;
  font-size: 11px;
}

.pv-section {
  flex: 1;
  overflow-y: auto;
  padding: 8px;
}

.section-title {
  font-size: 11px;
  color: var(--text-secondary);
  margin-bottom: 4px;
  text-transform: uppercase;
  letter-spacing: 0.5px;
}

.pv-line {
  padding: 2px 0;
  font-family: 'Consolas', 'Courier New', monospace;
  font-size: 12px;
}

.pv-idx {
  color: var(--text-secondary);
  margin-right: 4px;
  min-width: 20px;
  display: inline-block;
}

.pv-moves {
  color: var(--text-primary);
  word-break: break-all;
}

.pv-empty {
  color: var(--text-secondary);
  font-style: italic;
  padding: 12px 0;
  text-align: center;
}

.waiting-text {
  color: #9ca3af;
  font-size: 12px;
}

.book-indicator {
  color: #8b5cf6;
  font-weight: 600;
  font-size: 13px;
  font-style: normal;
}
</style>
