<script setup lang="ts">
import { ref, onMounted, watch, computed } from 'vue'
import type { Piece, GameState } from '../types'

const props = defineProps<{
  gameState: GameState | null
  myLastMove?: string | null
  myBestMove?: string | null
  opponentLastMove?: string | null
  opponentPonderMove?: string | null
}>()

// Board dimensions
const CELL_SIZE = 50
const PADDING = 25
const BOARD_WIDTH = 8 * CELL_SIZE + 2 * PADDING
const BOARD_HEIGHT = 9 * CELL_SIZE + 2 * PADDING

const canvasRef = ref<HTMLCanvasElement | null>(null)

// 初始局面
function getInitialBoard(): (Piece | null)[][] {
  const board: (Piece | null)[][] = Array.from({ length: 10 }, () => 
    Array.from({ length: 9 }, () => null)
  )
  
  // 黑方（上方）
  board[0][0] = { kind: 'Che', color: 'Black' }
  board[0][1] = { kind: 'Ma', color: 'Black' }
  board[0][2] = { kind: 'Xiang', color: 'Black' }
  board[0][3] = { kind: 'Shi', color: 'Black' }
  board[0][4] = { kind: 'Jiang', color: 'Black' }
  board[0][5] = { kind: 'Shi', color: 'Black' }
  board[0][6] = { kind: 'Xiang', color: 'Black' }
  board[0][7] = { kind: 'Ma', color: 'Black' }
  board[0][8] = { kind: 'Che', color: 'Black' }
  board[2][1] = { kind: 'Pao', color: 'Black' }
  board[2][7] = { kind: 'Pao', color: 'Black' }
  board[3][0] = { kind: 'Bing', color: 'Black' }
  board[3][2] = { kind: 'Bing', color: 'Black' }
  board[3][4] = { kind: 'Bing', color: 'Black' }
  board[3][6] = { kind: 'Bing', color: 'Black' }
  board[3][8] = { kind: 'Bing', color: 'Black' }
  
  // 红方（下方）
  board[9][0] = { kind: 'Che', color: 'Red' }
  board[9][1] = { kind: 'Ma', color: 'Red' }
  board[9][2] = { kind: 'Xiang', color: 'Red' }
  board[9][3] = { kind: 'Shi', color: 'Red' }
  board[9][4] = { kind: 'Jiang', color: 'Red' }
  board[9][5] = { kind: 'Shi', color: 'Red' }
  board[9][6] = { kind: 'Xiang', color: 'Red' }
  board[9][7] = { kind: 'Ma', color: 'Red' }
  board[9][8] = { kind: 'Che', color: 'Red' }
  board[7][1] = { kind: 'Pao', color: 'Red' }
  board[7][7] = { kind: 'Pao', color: 'Red' }
  board[6][0] = { kind: 'Bing', color: 'Red' }
  board[6][2] = { kind: 'Bing', color: 'Red' }
  board[6][4] = { kind: 'Bing', color: 'Red' }
  board[6][6] = { kind: 'Bing', color: 'Red' }
  board[6][8] = { kind: 'Bing', color: 'Red' }
  
  return board
}

function toYoloViewBoard(state: GameState): (Piece | null)[][] {
  if (state.red_at_bottom) return state.board

  const flipped: (Piece | null)[][] = Array.from({ length: 10 }, () => Array(9).fill(null))
  for (let row = 0; row < 10; row++) {
    for (let col = 0; col < 9; col++) {
      const piece = state.board[row]?.[col]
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

const displayBoard = computed<(Piece | null)[][]>(() => {
  if (!props.gameState) return getInitialBoard()
  
  const board = toYoloViewBoard(props.gameState)
  // 检查棋盘是否为空（未识别到棋子），如果是空的就显示初始局面
  const pieceCount = board.flat().filter(p => p !== null).length
  if (pieceCount === 0) return getInitialBoard()
  
  return board
})

const displayFen = computed(() => {
  if (!props.gameState) {
    const boardPart = boardToFenBoardPart(displayBoard.value)
    return `${boardPart} w - - 0 1`
  }
  const boardPart = boardToFenBoardPart(displayBoard.value)
  const side = props.gameState.side_to_move === 'Red' ? 'w' : 'b'
  return `${boardPart} ${side} - - ${props.gameState.halfmove_clock} ${props.gameState.move_number}`
})

// Piece symbols
function getPieceSymbol(piece: Piece): string {
  const symbols: Record<string, Record<string, string>> = {
    Red: {
      Jiang: '帅', Shi: '仕', Xiang: '相', Ma: '馬',
      Che: '車', Pao: '炮', Bing: '兵',
    },
    Black: {
      Jiang: '将', Shi: '士', Xiang: '象', Ma: '马',
      Che: '车', Pao: '砲', Bing: '卒',
    },
  }
  return symbols[piece.color]?.[piece.kind] ?? '?'
}

function drawBoard(ctx: CanvasRenderingContext2D) {
  const width = BOARD_WIDTH
  const height = BOARD_HEIGHT
  ctx.clearRect(0, 0, width, height)

  // Background
  ctx.fillStyle = '#f0d9b5'
  ctx.fillRect(0, 0, width, height)

  // Grid lines
  ctx.strokeStyle = '#8b4513'
  ctx.lineWidth = 1

  // Horizontal lines (10 lines)
  for (let row = 0; row < 10; row++) {
    ctx.beginPath()
    ctx.moveTo(PADDING, PADDING + row * CELL_SIZE)
    ctx.lineTo(PADDING + 8 * CELL_SIZE, PADDING + row * CELL_SIZE)
    ctx.stroke()
  }

  // Vertical lines (9 lines, but only full-length on edges)
  for (let col = 0; col < 9; col++) {
    if (col === 0 || col === 8) {
      // Full length
      ctx.beginPath()
      ctx.moveTo(PADDING + col * CELL_SIZE, PADDING)
      ctx.lineTo(PADDING + col * CELL_SIZE, PADDING + 9 * CELL_SIZE)
      ctx.stroke()
    } else {
      // Top half
      ctx.beginPath()
      ctx.moveTo(PADDING + col * CELL_SIZE, PADDING)
      ctx.lineTo(PADDING + col * CELL_SIZE, PADDING + 4 * CELL_SIZE)
      ctx.stroke()
      // Bottom half
      ctx.beginPath()
      ctx.moveTo(PADDING + col * CELL_SIZE, PADDING + 5 * CELL_SIZE)
      ctx.lineTo(PADDING + col * CELL_SIZE, PADDING + 9 * CELL_SIZE)
      ctx.stroke()
    }
  }

  // Palace diagonals
  ctx.beginPath()
  ctx.moveTo(PADDING + 3 * CELL_SIZE, PADDING)
  ctx.lineTo(PADDING + 5 * CELL_SIZE, PADDING + 2 * CELL_SIZE)
  ctx.stroke()
  ctx.beginPath()
  ctx.moveTo(PADDING + 5 * CELL_SIZE, PADDING)
  ctx.lineTo(PADDING + 3 * CELL_SIZE, PADDING + 2 * CELL_SIZE)
  ctx.stroke()
  ctx.beginPath()
  ctx.moveTo(PADDING + 3 * CELL_SIZE, PADDING + 7 * CELL_SIZE)
  ctx.lineTo(PADDING + 5 * CELL_SIZE, PADDING + 9 * CELL_SIZE)
  ctx.stroke()
  ctx.beginPath()
  ctx.moveTo(PADDING + 5 * CELL_SIZE, PADDING + 7 * CELL_SIZE)
  ctx.lineTo(PADDING + 3 * CELL_SIZE, PADDING + 9 * CELL_SIZE)
  ctx.stroke()

  // River text
  ctx.fillStyle = '#8b4513'
  ctx.font = '18px serif'
  ctx.textAlign = 'center'
  ctx.textBaseline = 'middle'
  ctx.fillText('楚 河', PADDING + 2 * CELL_SIZE, PADDING + 4.5 * CELL_SIZE)
  ctx.fillText('汉 界', PADDING + 6 * CELL_SIZE, PADDING + 4.5 * CELL_SIZE)
}

// 计算所有棋子的渲染位置
const piecePositions = computed(() => {
  const board = displayBoard.value
  const positions: Array<{
    piece: Piece
    x: number
    y: number
    row: number
    col: number
  }> = []
  
  for (let row = 0; row < 10; row++) {
    for (let col = 0; col < 9; col++) {
      const piece = board[row]?.[col]
      if (!piece) continue
      
      positions.push({
        piece,
        x: PADDING + col * CELL_SIZE,
        y: PADDING + row * CELL_SIZE,
        row,
        col
      })
    }
  }
  
  return positions
})

// 解析移动字符串（例如"g5f3"）到坐标
function parseMove(move: string | null | undefined): { fromX: number; fromY: number; toX: number; toY: number } | null {
  if (!move || move.length < 4 || !props.gameState) return null
  
  const fc = move.charCodeAt(0) - 'a'.charCodeAt(0)
  const fr = 9 - parseInt(move[1])
  const tc = move.charCodeAt(2) - 'a'.charCodeAt(0)
  const tr = 9 - parseInt(move[3])
  
  let from: [number, number] = [fr, fc]
  let to: [number, number] = [tr, tc]
  
  // 当我方是黑方时（red_at_bottom = false），需要做中心对称旋转
  if (!props.gameState.red_at_bottom) {
    from = [9 - from[0], 8 - from[1]]
    to = [9 - to[0], 8 - to[1]]
  }
  
  return {
    fromX: PADDING + from[1] * CELL_SIZE,
    fromY: PADDING + from[0] * CELL_SIZE,
    toX: PADDING + to[1] * CELL_SIZE,
    toY: PADDING + to[0] * CELL_SIZE
  }
}

// 计算4种路径的渲染坐标
const myLastMoveCoords = computed(() => {
  const coords = parseMove(props.myLastMove)
  if (coords) console.log('[ChessBoard] myLastMove:', props.myLastMove, coords)
  return coords
})
const myBestMoveCoords = computed(() => parseMove(props.myBestMove))
const opponentLastMoveCoords = computed(() => {
  const coords = parseMove(props.opponentLastMove)
  if (coords) console.log('[ChessBoard] opponentLastMove:', props.opponentLastMove, coords)
  return coords
})
const opponentPonderMoveCoords = computed(() => parseMove(props.opponentPonderMove))

function getBottomSideColor(board: (Piece | null)[][]): 'Red' | 'Black' {
  let redKingRow: number | null = null
  let blackKingRow: number | null = null

  for (let row = 0; row < 10; row++) {
    for (let col = 0; col < 9; col++) {
      const piece = board[row]?.[col]
      if (!piece || piece.kind !== 'Jiang') continue
      if (piece.color === 'Red') redKingRow = row
      if (piece.color === 'Black') blackKingRow = row
    }
  }

  if (redKingRow !== null && blackKingRow !== null) {
    return redKingRow > blackKingRow ? 'Red' : 'Black'
  }

  let redSum = 0
  let redCount = 0
  let blackSum = 0
  let blackCount = 0
  for (let row = 0; row < 10; row++) {
    for (let col = 0; col < 9; col++) {
      const piece = board[row]?.[col]
      if (!piece) continue
      if (piece.color === 'Red') {
        redSum += row
        redCount++
      } else {
        blackSum += row
        blackCount++
      }
    }
  }

  if (redCount > 0 && blackCount > 0) {
    return (redSum / redCount) > (blackSum / blackCount) ? 'Red' : 'Black'
  }

  return 'Red'
}

// 绘制箭头函数
function drawArrow(
  ctx: CanvasRenderingContext2D,
  fromX: number,
  fromY: number,
  toX: number,
  toY: number,
  color: string,
  isDashed: boolean
) {
  const angle = Math.atan2(toY - fromY, toX - fromX)
  
  // 箭头大小
  const arrowHeadLen = 12
  const arrowHeadAngle = Math.PI / 6
  
  // 算上箭头的位置（留出一些空间）
  const endX = toX - Math.cos(angle) * 8
  const endY = toY - Math.sin(angle) * 8
  
  ctx.save()
  
  // 设置样式
  if (isDashed) {
    ctx.setLineDash([5, 5])
  } else {
    ctx.setLineDash([])
  }
  
  // 绘制双线箭头主体
  ctx.strokeStyle = color
  ctx.lineWidth = 3
  ctx.lineCap = 'round'
  ctx.lineJoin = 'round'
  
  // 主线条
  ctx.beginPath()
  ctx.moveTo(fromX, fromY)
  ctx.lineTo(endX, endY)
  ctx.stroke()
  
  // 绘制篯头（空心三角形）
  ctx.setLineDash([])
  ctx.lineWidth = 2
  ctx.beginPath()
  ctx.moveTo(toX, toY)
  ctx.lineTo(
    toX - arrowHeadLen * Math.cos(angle - arrowHeadAngle),
    toY - arrowHeadLen * Math.sin(angle - arrowHeadAngle)
  )
  ctx.lineTo(
    toX - arrowHeadLen * Math.cos(angle + arrowHeadAngle),
    toY - arrowHeadLen * Math.sin(angle + arrowHeadAngle)
  )
  ctx.closePath()
  ctx.stroke()
  
  ctx.restore()
}

function render() {
  const canvas = canvasRef.value
  if (!canvas) return
  const ctx = canvas.getContext('2d', { 
    alpha: false,
    desynchronized: false,
  })
  if (!ctx) return

  // 使用4倍缩放提高清晰度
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
  
  console.log('[ChessBoard render]', {
    myLastMove: props.myLastMove,
    myBestMove: props.myBestMove,
    opponentLastMove: props.opponentLastMove,
    opponentPonderMove: props.opponentPonderMove
  })
  
  // 绘制路径箭头（按顺序：先画虚线再画实线，先画对方再画我方）
  const board = displayBoard.value
  const bottomColor = getBottomSideColor(board)
  const topColor = bottomColor === 'Red' ? 'Black' : 'Red'

  const colorBySide = (side: 'Red' | 'Black' | null, dashed: boolean): string => {
    if (side === bottomColor) return dashed ? 'rgba(0, 128, 255, 0.7)' : 'rgba(0, 128, 255, 0.9)'
    if (side === topColor) return dashed ? 'rgba(255, 140, 0, 0.7)' : 'rgba(255, 140, 0, 0.9)'
    return dashed ? 'rgba(0, 128, 255, 0.7)' : 'rgba(0, 128, 255, 0.9)'
  }
  
  // 箭头颜色由 prop 语义决定（my=下方=蓝色, opponent=上方=橙色），
  // 无需从棋盘查找棋子颜色（走子后棋子已移动，查找会失败）。

  // 3. 对方预测路径（橙色虚线箭头）
  if (opponentPonderMoveCoords.value) {
    const { fromX, fromY, toX, toY } = opponentPonderMoveCoords.value
    drawArrow(ctx, fromX, fromY, toX, toY, colorBySide(topColor, true), true)
  }
  
  // 2. 我方预测路径（蓝色虚线箭头）
  if (myBestMoveCoords.value) {
    const { fromX, fromY, toX, toY } = myBestMoveCoords.value
    drawArrow(ctx, fromX, fromY, toX, toY, colorBySide(bottomColor, true), true)
  }
  
  // 4. 对方真实路径（橙色实线箭头）
  if (opponentLastMoveCoords.value) {
    const { fromX, fromY, toX, toY } = opponentLastMoveCoords.value
    drawArrow(ctx, fromX, fromY, toX, toY, colorBySide(topColor, false), false)
  }
  
  // 1. 我方真实路径（蓝色实线箭头）
  if (myLastMoveCoords.value) {
    const { fromX, fromY, toX, toY } = myLastMoveCoords.value
    drawArrow(ctx, fromX, fromY, toX, toY, colorBySide(bottomColor, false), false)
  }
}

onMounted(render)
watch(() => [props.myLastMove, props.myBestMove, props.opponentLastMove, props.opponentPonderMove, props.gameState], render, { deep: true })
</script>

<template>
  <div class="board-container">
    <div class="board-wrapper">
      <canvas ref="canvasRef" :width="BOARD_WIDTH" :height="BOARD_HEIGHT" class="board-canvas" />
      
      <!-- SVG 棋子层 -->
      <svg 
        class="pieces-layer" 
        :width="BOARD_WIDTH" 
        :height="BOARD_HEIGHT"
        :viewBox="`0 0 ${BOARD_WIDTH} ${BOARD_HEIGHT}`"
      >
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
            style="user-select: none; pointer-events: none;"
          >
            {{ getPieceSymbol(pos.piece) }}
          </text>
        </g>
      </svg>
    </div>
    
    <div v-if="gameState" class="board-info">
      <span class="fen-display">{{ displayFen }}</span>
      <span class="move-count">第 {{ gameState.move_number }} 回合</span>
      <span class="side-indicator" :class="gameState.side_to_move.toLowerCase()">
        {{ gameState.side_to_move === 'Red' ? '红方走' : '黑方走' }}
      </span>
    </div>
  </div>
</template>

<style scoped>
.board-container {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  height: 100%;
}

.board-wrapper {
  position: relative;
  border: 2px solid #8b4513;
  border-radius: 4px;
  box-shadow: 0 2px 8px rgba(0, 0, 0, 0.15);
}

.board-canvas {
  display: block;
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

.board-info {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-top: 8px;
  font-size: 12px;
}

.fen-display {
  font-family: 'Consolas', 'Courier New', monospace;
  color: var(--text-secondary);
  max-width: 300px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.move-count {
  color: var(--text-secondary);
}

.side-indicator {
  padding: 2px 8px;
  border-radius: 3px;
  font-weight: 600;
  font-size: 11px;
}

.side-indicator.red {
  background: #cc0000;
  color: white;
}

.side-indicator.black {
  background: #1a1a1a;
  color: white;
}
</style>
