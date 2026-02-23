<script setup lang="ts">
import { ref, reactive, onMounted, watch, computed } from 'vue'
import type { Piece, GameState } from '../types'
import * as api from '../api'
import { useI18n } from '../composables/useI18n'

const { t } = useI18n()

const props = defineProps<{
  initialGameState?: GameState | null
}>()

const emit = defineEmits<{
  close: []
  applied: [fen: string]
}>()

// ── Board constants (mirror ChessBoard.vue) ─────────────────────────
const CELL_SIZE = 50
const PADDING = 25
const BOARD_WIDTH = 8 * CELL_SIZE + 2 * PADDING
const BOARD_HEIGHT = 9 * CELL_SIZE + 2 * PADDING

const canvasRef = ref<HTMLCanvasElement | null>(null)

// ── Board state ──────────────────────────────────────────────────────
const board = reactive<(Piece | null)[][]>(
  Array.from({ length: 10 }, () => Array(9).fill(null)),
)

type Side = 'Red' | 'Black'
const sideToMove = ref<Side>('Red')

// 记录原始棋盘朝向，用于 FEN 生成时还原正确坐标
const originalRedAtBottom = ref(true)

// Selected piece to place (palette selection)
const selectedPiece = ref<Piece | null>(null)

// Drag state
const dragging = ref(false)
const dragSource = ref<[number, number] | null>(null)
const dragPiece = ref<Piece | null>(null)
const dragPos = ref<{ x: number; y: number }>({ x: 0, y: 0 })

// FEN input / output
const fenInput = ref('')
const fenError = ref('')
const msg = ref('')
const msgType = ref<'ok' | 'err'>('ok')

function notify(text: string, ok = true) {
  msg.value = text
  msgType.value = ok ? 'ok' : 'err'
  setTimeout(() => { msg.value = '' }, 2500)
}

// ── Palette (pieces to pick from) ──────────────────────────────────
interface PaletteItem { piece: Piece; label: string }

const palette: PaletteItem[] = [
  { piece: { color: 'Red', kind: 'Jiang' }, label: '帅' },
  { piece: { color: 'Red', kind: 'Shi' }, label: '仕' },
  { piece: { color: 'Red', kind: 'Xiang' }, label: '相' },
  { piece: { color: 'Red', kind: 'Ma' }, label: '馬' },
  { piece: { color: 'Red', kind: 'Che' }, label: '車' },
  { piece: { color: 'Red', kind: 'Pao' }, label: '炮' },
  { piece: { color: 'Red', kind: 'Bing' }, label: '兵' },
  { piece: { color: 'Black', kind: 'Jiang' }, label: '将' },
  { piece: { color: 'Black', kind: 'Shi' }, label: '士' },
  { piece: { color: 'Black', kind: 'Xiang' }, label: '象' },
  { piece: { color: 'Black', kind: 'Ma' }, label: '马' },
  { piece: { color: 'Black', kind: 'Che' }, label: '车' },
  { piece: { color: 'Black', kind: 'Pao' }, label: '砲' },
  { piece: { color: 'Black', kind: 'Bing' }, label: '卒' },
]

// ── Piece symbols ────────────────────────────────────────────────────
const SYMBOLS: Record<string, Record<string, string>> = {
  Red: { Jiang: '帅', Shi: '仕', Xiang: '相', Ma: '馬', Che: '車', Pao: '炮', Bing: '兵' },
  Black: { Jiang: '将', Shi: '士', Xiang: '象', Ma: '马', Che: '车', Pao: '砲', Bing: '卒' },
}
function pieceSymbol(p: Piece) { return SYMBOLS[p.color]?.[p.kind] ?? '?' }

// ── Coordinate helpers ───────────────────────────────────────────────
function gridToPixel(row: number, col: number) {
  return { x: PADDING + col * CELL_SIZE, y: PADDING + row * CELL_SIZE }
}
function pixelToGrid(x: number, y: number): [number, number] | null {
  const col = Math.round((x - PADDING) / CELL_SIZE)
  const row = Math.round((y - PADDING) / CELL_SIZE)
  if (col < 0 || col > 8 || row < 0 || row > 9) return null
  return [row, col]
}

// ── Canvas rendering ─────────────────────────────────────────────────
function drawBoard(ctx: CanvasRenderingContext2D) {
  ctx.clearRect(0, 0, BOARD_WIDTH, BOARD_HEIGHT)
  ctx.fillStyle = '#f0d9b5'
  ctx.fillRect(0, 0, BOARD_WIDTH, BOARD_HEIGHT)

  ctx.strokeStyle = '#8b4513'
  ctx.lineWidth = 1
  for (let row = 0; row < 10; row++) {
    ctx.beginPath()
    ctx.moveTo(PADDING, PADDING + row * CELL_SIZE)
    ctx.lineTo(PADDING + 8 * CELL_SIZE, PADDING + row * CELL_SIZE)
    ctx.stroke()
  }
  for (let col = 0; col < 9; col++) {
    if (col === 0 || col === 8) {
      ctx.beginPath()
      ctx.moveTo(PADDING + col * CELL_SIZE, PADDING)
      ctx.lineTo(PADDING + col * CELL_SIZE, PADDING + 9 * CELL_SIZE)
      ctx.stroke()
    } else {
      ctx.beginPath()
      ctx.moveTo(PADDING + col * CELL_SIZE, PADDING)
      ctx.lineTo(PADDING + col * CELL_SIZE, PADDING + 4 * CELL_SIZE)
      ctx.stroke()
      ctx.beginPath()
      ctx.moveTo(PADDING + col * CELL_SIZE, PADDING + 5 * CELL_SIZE)
      ctx.lineTo(PADDING + col * CELL_SIZE, PADDING + 9 * CELL_SIZE)
      ctx.stroke()
    }
  }
  // Palace diagonals
  const pd = [[3, 0, 5, 2], [5, 0, 3, 2], [3, 7, 5, 9], [5, 7, 3, 9]]
  for (const [c1, r1, c2, r2] of pd) {
    ctx.beginPath()
    ctx.moveTo(PADDING + c1 * CELL_SIZE, PADDING + r1 * CELL_SIZE)
    ctx.lineTo(PADDING + c2 * CELL_SIZE, PADDING + r2 * CELL_SIZE)
    ctx.stroke()
  }
  ctx.fillStyle = '#8b4513'
  ctx.font = '18px serif'
  ctx.textAlign = 'center'
  ctx.textBaseline = 'middle'
  ctx.fillText('楚 河', PADDING + 2 * CELL_SIZE, PADDING + 4.5 * CELL_SIZE)
  ctx.fillText('汉 界', PADDING + 6 * CELL_SIZE, PADDING + 4.5 * CELL_SIZE)
}

// 计算所有棋子的渲染位置（类似ChessBoard）
const piecePositions = computed(() => {
  const positions: Array<{
    piece: Piece
    x: number
    y: number
    row: number
    col: number
  }> = []
  
  for (let row = 0; row < 10; row++) {
    for (let col = 0; col < 9; col++) {
      // 跳过正在拖拽的棋子源位置
      if (dragging.value && dragSource.value?.[0] === row && dragSource.value?.[1] === col) continue
      const piece = board[row][col]
      if (!piece) continue
      
      const { x, y } = gridToPixel(row, col)
      positions.push({ piece, x, y, row, col })
    }
  }
  
  return positions
})

function render() {
  const canvas = canvasRef.value
  if (!canvas) return
  const ctx = canvas.getContext('2d')
  if (!ctx) return

  // 使用4倍缩放提高清晰度（与ChessBoard.vue一致）
  const scale = 4
  canvas.width = BOARD_WIDTH * scale
  canvas.height = BOARD_HEIGHT * scale
  canvas.style.width = `${BOARD_WIDTH}px`
  canvas.style.height = `${BOARD_HEIGHT}px`
  
  ctx.scale(scale, scale)
  
  // 启用抗锯齿和高质量渲染
  ctx.imageSmoothingEnabled = true
  ctx.imageSmoothingQuality = 'high'

  drawBoard(ctx)
  // 棋子由SVG层渲染，不在canvas中绘制
}

// ── Mouse events ─────────────────────────────────────────────────────
function canvasOffset(e: MouseEvent): { x: number; y: number } {
  const rect = canvasRef.value!.getBoundingClientRect()
  return { x: e.clientX - rect.left, y: e.clientY - rect.top }
}

function onMouseDown(e: MouseEvent) {
  const { x, y } = canvasOffset(e)
  const grid = pixelToGrid(x, y)
  if (!grid) return

  const [row, col] = grid

  if (e.button === 2) {
    // Right-click: remove piece
    board[row][col] = null
    render()
    updateFen()
    return
  }

  // Left-click
  if (selectedPiece.value) {
    // Place selected palette piece
    board[row][col] = { ...selectedPiece.value }
    render()
    updateFen()
    return
  }

  // Start drag existing piece
  if (board[row][col]) {
    dragging.value = true
    dragSource.value = [row, col]
    dragPiece.value = board[row][col]
    dragPos.value = { x, y }
    render()
  }
}

function onMouseMove(e: MouseEvent) {
  if (!dragging.value) return
  const { x, y } = canvasOffset(e)
  dragPos.value = { x, y }
  render()
}

function onMouseUp(e: MouseEvent) {
  if (!dragging.value) return
  const { x, y } = canvasOffset(e)
  const grid = pixelToGrid(x, y)

  if (grid && dragSource.value) {
    const [toRow, toCol] = grid
    if (toRow !== dragSource.value[0] || toCol !== dragSource.value[1]) {
      board[toRow][toCol] = dragPiece.value
      board[dragSource.value[0]][dragSource.value[1]] = null
    }
  }

  dragging.value = false
  dragSource.value = null
  dragPiece.value = null
  render()
  updateFen()
}

function onContextMenu(e: MouseEvent) {
  e.preventDefault()
}

// ── FEN generation ────────────────────────────────────────────────────
const PIECE_FEN_MAP: Record<string, Record<string, string>> = {
  Red: { Jiang: 'K', Shi: 'A', Xiang: 'B', Ma: 'N', Che: 'R', Pao: 'C', Bing: 'P' },
  Black: { Jiang: 'k', Shi: 'a', Xiang: 'b', Ma: 'n', Che: 'r', Pao: 'c', Bing: 'p' },
}

function boardToFen(): string {
  // 如果编辑器加载时做了 180° 翻转（黑方在下），
  // 生成 FEN 前需翻转回去，否则 FEN 坐标与实际棋盘不一致
  const fenSource = !originalRedAtBottom.value ? flipBoardReactive(board) : board
  const rows: string[] = []
  for (let row = 0; row < 10; row++) {
    let s = ''
    let empty = 0
    for (let col = 0; col < 9; col++) {
      const p = fenSource[row][col]
      if (!p) {
        empty++
      } else {
        if (empty > 0) { s += empty; empty = 0 }
        s += PIECE_FEN_MAP[p.color]?.[p.kind] ?? '?'
      }
    }
    if (empty > 0) s += empty
    rows.push(s)
  }
  const side = sideToMove.value === 'Red' ? 'w' : 'b'
  // Note: For BoardEditor, we always reset halfmove_clock to 0 and move_number to 1
  // since this is typically used for setting up a new position
  return `${rows.join('/')} ${side} - - 0 1`
}

function updateFen() {
  fenInput.value = boardToFen()
  fenError.value = ''
}

// ── FEN parsing ───────────────────────────────────────────────────────
const FEN_PIECE_MAP: Record<string, Piece> = {
  K: { color: 'Red', kind: 'Jiang' },
  A: { color: 'Red', kind: 'Shi' },
  B: { color: 'Red', kind: 'Xiang' },
  N: { color: 'Red', kind: 'Ma' },
  R: { color: 'Red', kind: 'Che' },
  C: { color: 'Red', kind: 'Pao' },
  P: { color: 'Red', kind: 'Bing' },
  k: { color: 'Black', kind: 'Jiang' },
  a: { color: 'Black', kind: 'Shi' },
  b: { color: 'Black', kind: 'Xiang' },
  n: { color: 'Black', kind: 'Ma' },
  r: { color: 'Black', kind: 'Che' },
  c: { color: 'Black', kind: 'Pao' },
  p: { color: 'Black', kind: 'Bing' },
}

function parseFen(fen: string): boolean {
  try {
    const parts = fen.trim().split(/\s+/)
    const ranks = parts[0].split('/')
    if (ranks.length !== 10) throw new Error('需要 10 行')

    const newBoard: (Piece | null)[][] = Array.from({ length: 10 }, () => Array(9).fill(null))

    for (let row = 0; row < 10; row++) {
      let col = 0
      for (const ch of ranks[row]) {
        if (/\d/.test(ch)) {
          col += parseInt(ch)
        } else {
          const p = FEN_PIECE_MAP[ch]
          if (!p) throw new Error(`未知棋子: ${ch}`)
          if (col >= 9) throw new Error('列超出范围')
          newBoard[row][col] = { ...p }
          col++
        }
      }
      if (col !== 9) throw new Error(`第 ${row + 1} 行棋子数不对`)
    }

    for (let row = 0; row < 10; row++)
      for (let col = 0; col < 9; col++)
        board[row][col] = newBoard[row][col]

    if (parts[1] === 'b') sideToMove.value = 'Black'
    else sideToMove.value = 'Red'

    return true
  } catch (err) {
    fenError.value = String(err)
    return false
  }
}

function applyFenInput() {
  if (!parseFen(fenInput.value)) return
  render()
  notify(t('boardEditor.fenApplied'))
}

function copyFen() {
  updateFen()
  navigator.clipboard.writeText(fenInput.value)
    .then(() => notify(t('boardEditor.fenCopied')))
    .catch(() => notify(t('boardEditor.copyFailed'), false))
}

function setStartingPosition() {
  parseFen('rnbakabnr/9/1c5c1/p1p1p1p1p/9/9/P1P1P1P1P/1C5C1/9/RNBAKABNR w - - 0 1')
  fenError.value = ''
  render()
  updateFen()
}

function clearBoard() {
  for (let r = 0; r < 10; r++)
    for (let c = 0; c < 9; c++)
      board[r][c] = null
  render()
  updateFen()
}

async function applyToGame() {
  updateFen()
  try {
    // 先发送 ucinewgame 清除引擎缓存
    try { await api.engineNewGame() } catch (_) { /* 引擎可能未启动，忽略 */ }
    await api.setPositionFromFen(fenInput.value)
    notify(t('boardEditor.appliedToEngine'))
    emit('applied', fenInput.value)
  } catch (err) {
    notify(String(err), false)
  }
}

// ── Lifecycle ────────────────────────────────────────────────────────
onMounted(() => {
  // 如果传入了外部状态，使用外部状态初始化
  if (props.initialGameState) {
    loadFromGameState(props.initialGameState)
  } else {
    setStartingPosition()
  }
})

watch([sideToMove], () => {
  updateFen()
})

// 从GameState加载棋盘
function loadFromGameState(state: GameState) {
  // 记录原始朝向，用于 FEN 生成时还原
  originalRedAtBottom.value = state.red_at_bottom
  // 根据red_at_bottom决定是否翻转棋盘（编辑器始终以红方在下显示）
  const sourceBoard = state.red_at_bottom ? state.board : flipBoard(state.board)
  
  // 复制棋盘状态
  for (let row = 0; row < 10; row++) {
    for (let col = 0; col < 9; col++) {
      board[row][col] = sourceBoard[row]?.[col] ? { ...sourceBoard[row][col]! } : null
    }
  }
  
  // 设置行棋方
  sideToMove.value = state.side_to_move
  
  // 更新渲染和FEN
  render()
  updateFen()
}

// 翻转棋盘（当红方不在底部时）
function flipBoard(sourceBoard: (Piece | null)[][]): (Piece | null)[][] {
  const flipped: (Piece | null)[][] = Array.from({ length: 10 }, () => Array(9).fill(null))
  for (let row = 0; row < 10; row++) {
    for (let col = 0; col < 9; col++) {
      const piece = sourceBoard[row]?.[col]
      if (!piece) continue
      flipped[9 - row][8 - col] = { ...piece }
    }
  }
  return flipped
}

// 翻转 reactive board 数组（用于 FEN 生成时还原坐标）
function flipBoardReactive(src: (Piece | null)[][]): (Piece | null)[][] {
  const flipped: (Piece | null)[][] = Array.from({ length: 10 }, () => Array(9).fill(null))
  for (let row = 0; row < 10; row++) {
    for (let col = 0; col < 9; col++) {
      const piece = src[row]?.[col]
      if (!piece) continue
      flipped[9 - row][8 - col] = { ...piece }
    }
  }
  return flipped
}
</script>

<template>
  <div class="editor-overlay" @click.self="emit('close')">
    <div class="editor-dialog">
      <div class="editor-header">
        <span>{{ t('boardEditor.title') }}</span>
        <button class="btn-close" @click="emit('close')">✕</button>
      </div>

      <!-- Toast -->
      <div v-if="msg" :class="['toast', msgType === 'ok' ? 'toast-ok' : 'toast-err']">{{ msg }}</div>

      <div class="editor-body">
        <!-- Left: Palette -->
        <div class="palette">
          <div class="palette-section">
            <div class="palette-title red-title">{{ t('boardEditor.redPieces') }}</div>
            <div class="palette-pieces">
              <div
                v-for="item in palette.filter(i => i.piece.color === 'Red')"
                :key="item.label"
                :class="['palette-piece', 'red-piece',
                  selectedPiece?.color === item.piece.color && selectedPiece?.kind === item.piece.kind ? 'selected' : '']"
                @click="selectedPiece = (selectedPiece?.kind === item.piece.kind && selectedPiece?.color === item.piece.color) ? null : { ...item.piece }"
              >
                {{ item.label }}
              </div>
            </div>
          </div>
          <div class="palette-section">
            <div class="palette-title black-title">{{ t('boardEditor.blackPieces') }}</div>
            <div class="palette-pieces">
              <div
                v-for="item in palette.filter(i => i.piece.color === 'Black')"
                :key="item.label"
                :class="['palette-piece', 'black-piece',
                  selectedPiece?.color === item.piece.color && selectedPiece?.kind === item.piece.kind ? 'selected' : '']"
                @click="selectedPiece = (selectedPiece?.kind === item.piece.kind && selectedPiece?.color === item.piece.color) ? null : { ...item.piece }"
              >
                {{ item.label }}
              </div>
            </div>
          </div>
          <div class="palette-hint">
            <p v-if="selectedPiece">{{ t('boardEditor.selected') }}</p>
            <p v-else>{{ t('boardEditor.hint') }}</p>
          </div>
          <button
            v-if="selectedPiece"
            class="btn-secondary"
            @click="selectedPiece = null"
            style="margin-top: 4px; width: 100%;"
          >{{ t('common.cancel') }} (Esc)</button>
        </div>

        <!-- Center: Canvas -->
        <div class="canvas-area">
          <div class="board-wrapper">
            <canvas
              ref="canvasRef"
              :width="BOARD_WIDTH"
              :height="BOARD_HEIGHT"
              :class="['board-canvas', selectedPiece ? 'cursor-place' : 'cursor-default']"
              @mousedown="onMouseDown"
              @mousemove="onMouseMove"
              @mouseup="onMouseUp"
              @contextmenu="onContextMenu"
            />
            
            <!-- SVG 棋子层 -->
            <svg 
              class="pieces-layer" 
              :width="BOARD_WIDTH" 
              :height="BOARD_HEIGHT"
              :viewBox="`0 0 ${BOARD_WIDTH} ${BOARD_HEIGHT}`"
              style="pointer-events: none;"
            >
              <!-- 棋盘上的棋子 -->
              <g v-for="(pos, idx) in piecePositions" :key="idx">
                <!-- 棋子背景圆 -->
                <circle
                  :cx="pos.x"
                  :cy="pos.y"
                  :r="CELL_SIZE * 0.42"
                  fill="#fdf5e6"
                  :stroke="pos.piece.color === 'Red' ? '#cc0000' : '#1a1a1a'"
                  stroke-width="2"
                />
                <!-- 棋子内圈 -->
                <circle
                  :cx="pos.x"
                  :cy="pos.y"
                  :r="CELL_SIZE * 0.42 - 3"
                  fill="none"
                  :stroke="pos.piece.color === 'Red' ? '#cc0000' : '#1a1a1a'"
                  stroke-width="1"
                />
                <!-- 棋子文字 -->
                <text
                  :x="pos.x"
                  :y="pos.y"
                  text-anchor="middle"
                  dominant-baseline="central"
                  :fill="pos.piece.color === 'Red' ? '#cc0000' : '#1a1a1a'"
                  font-family="'KaiTi', 'STKaiti', serif"
                  font-size="20"
                  font-weight="bold"
                  style="user-select: none;"
                >
                  {{ pieceSymbol(pos.piece) }}
                </text>
              </g>
              
              <!-- 拖拽中的棋子（半透明） -->
              <g v-if="dragging && dragPiece" opacity="0.75">
                <circle
                  :cx="dragPos.x"
                  :cy="dragPos.y"
                  :r="CELL_SIZE * 0.42"
                  fill="#fdf5e6"
                  :stroke="dragPiece.color === 'Red' ? '#cc0000' : '#1a1a1a'"
                  stroke-width="2"
                />
                <circle
                  :cx="dragPos.x"
                  :cy="dragPos.y"
                  :r="CELL_SIZE * 0.42 - 3"
                  fill="none"
                  :stroke="dragPiece.color === 'Red' ? '#cc0000' : '#1a1a1a'"
                  stroke-width="1"
                />
                <text
                  :x="dragPos.x"
                  :y="dragPos.y"
                  text-anchor="middle"
                  dominant-baseline="central"
                  :fill="dragPiece.color === 'Red' ? '#cc0000' : '#1a1a1a'"
                  font-family="'KaiTi', 'STKaiti', serif"
                  font-size="20"
                  font-weight="bold"
                  style="user-select: none;"
                >
                  {{ pieceSymbol(dragPiece) }}
                </text>
              </g>
            </svg>
          </div>
        </div>

        <!-- Right: Controls -->
        <div class="controls">
          <div class="control-group">
            <label class="sub-label">{{ t('boardEditor.sideToMove') }}</label>
            <div class="radio-row">
              <label><input type="radio" v-model="sideToMove" value="Red" /> {{ t('boardEditor.red') }}</label>
              <label><input type="radio" v-model="sideToMove" value="Black" /> {{ t('boardEditor.black') }}</label>
            </div>
          </div>

          <div class="control-group">
            <label class="sub-label">{{ t('boardEditor.fen') }}</label>
            <textarea
              v-model="fenInput"
              rows="3"
              class="fen-textarea"
              :placeholder="t('boardEditor.fenPlaceholder')"
              spellcheck="false"
            />
            <span v-if="fenError" class="fen-error">{{ fenError }}</span>
            <div class="btn-row">
              <button class="btn-secondary btn-sm" @click="applyFenInput">{{ t('boardEditor.apply') }}</button>
              <button class="btn-secondary btn-sm" @click="copyFen">{{ t('boardEditor.copy') }}</button>
            </div>
          </div>

          <div class="control-group">
            <label class="sub-label">{{ t('boardEditor.quickActions') }}</label>
            <button class="btn-secondary" @click="setStartingPosition">{{ t('boardEditor.initialPosition') }}</button>
            <button class="btn-secondary" @click="clearBoard">{{ t('boardEditor.clearBoard') }}</button>
          </div>

          <div class="control-group">
            <button class="btn-primary" @click="applyToGame">{{ t('boardEditor.applyToEngine') }}</button>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.editor-overlay {
  position: fixed;
  inset: 0;
  background: rgba(0, 0, 0, 0.55);
  z-index: 200;
  display: flex;
  align-items: center;
  justify-content: center;
}

.editor-dialog {
  background: var(--bg-primary);
  border: 1px solid var(--border-color);
  border-radius: 8px;
  display: flex;
  flex-direction: column;
  max-height: 92vh;
  overflow: hidden;
  box-shadow: 0 8px 32px rgba(0, 0, 0, 0.4);
}

.editor-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 10px 14px;
  border-bottom: 1px solid var(--border-color);
  font-weight: 600;
}

.btn-close {
  background: none;
  border: none;
  color: var(--text-secondary);
  cursor: pointer;
  font-size: 16px;
  padding: 2px 6px;
  border-radius: 3px;
}
.btn-close:hover { background: var(--bg-hover); }

.toast {
  position: absolute;
  top: 46px;
  left: 50%;
  transform: translateX(-50%);
  padding: 4px 14px;
  border-radius: 4px;
  font-size: 12px;
  z-index: 10;
  pointer-events: none;
  animation: fadein 0.2s;
}
.toast-ok { background: #2a6532; color: #a8f0b0; }
.toast-err { background: #652a2a; color: #f0a8a8; }
@keyframes fadein { from { opacity: 0; } to { opacity: 1; } }

.editor-body {
  display: flex;
  gap: 12px;
  padding: 12px;
  overflow-y: auto;
  align-items: flex-start;
}

/* Palette */
.palette {
  width: 100px;
  flex-shrink: 0;
}

.palette-section { margin-bottom: 8px; }
.palette-title {
  font-size: 11px;
  font-weight: 600;
  margin-bottom: 4px;
  text-align: center;
}
.red-title { color: #cc0000; }
.black-title { color: #222; }

.palette-pieces { display: flex; flex-wrap: wrap; gap: 4px; justify-content: center; }

.palette-piece {
  width: 34px;
  height: 34px;
  border-radius: 50%;
  display: flex;
  align-items: center;
  justify-content: center;
  font-family: "KaiTi", "STKaiti", serif;
  font-size: 16px;
  font-weight: bold;
  cursor: pointer;
  border: 2px solid transparent;
  background: #fdf5e6;
  transition: all 0.1s;
  user-select: none;
}
.red-piece { color: #cc0000; border-color: #cc0000; }
.black-piece { color: #1a1a1a; border-color: #1a1a1a; }
.palette-piece:hover { transform: scale(1.1); box-shadow: 0 0 0 2px rgba(0,120,255,0.4); }
.palette-piece.selected { box-shadow: 0 0 0 3px #0078d4; background: #e5f1ff; }

.palette-hint {
  font-size: 10px;
  color: var(--text-secondary);
  margin-top: 6px;
  line-height: 1.4;
  text-align: center;
}
.palette-hint p { margin: 0; }

/* Canvas */
.canvas-area { flex-shrink: 0; }

.board-wrapper {
  position: relative;
}

.board-canvas {
  border: 2px solid #8b4513;
  border-radius: 4px;
  display: block;
  box-shadow: 0 2px 8px rgba(0,0,0,0.15);
}

.pieces-layer {
  position: absolute;
  top: 0;
  left: 0;
  pointer-events: none;
  /* SVG 文本渲染优化 */
  text-rendering: optimizeLegibility;
  shape-rendering: geometricPrecision;
}

.cursor-place { cursor: crosshair; }
.cursor-default { cursor: default; }

/* Controls */
.controls {
  width: 130px;
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.control-group { display: flex; flex-direction: column; gap: 4px; }
.sub-label { font-size: 11px; color: var(--text-secondary); }

.radio-row {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 13px;
}
.radio-row label { display: flex; align-items: center; gap: 4px; cursor: pointer; }

.fen-textarea {
  width: 100%;
  padding: 4px 6px;
  border: 1px solid var(--border-color);
  border-radius: 4px;
  background: var(--bg-primary);
  color: var(--text-primary);
  font-size: 11px;
  font-family: 'Consolas', monospace;
  resize: vertical;
  box-sizing: border-box;
}
.fen-textarea:focus { outline: none; border-color: var(--color-primary); }

.fen-error {
  font-size: 11px;
  color: #f0a8a8;
}

.btn-row { display: flex; gap: 4px; }

.btn-primary, .btn-secondary {
  width: 100%;
  padding: 6px 8px;
  border-radius: 4px;
  border: none;
  cursor: pointer;
  font-size: 12px;
}
.btn-primary { background: var(--color-primary); color: white; }
.btn-primary:hover { opacity: 0.85; }
.btn-secondary { background: var(--bg-secondary); color: var(--text-primary); border: 1px solid var(--border-color); }
.btn-secondary:hover { background: var(--bg-hover); }
.btn-sm { flex: 1; }
</style>
