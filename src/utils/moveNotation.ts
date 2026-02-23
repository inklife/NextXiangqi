import type { Piece, PieceColor } from '../types'

/**
 * 将 ICCS 格式的坐标转换为中文棋谱记法
 * 例如：b2e2 -> 炮二平五, g6g5 -> 马七进五
 */

// ICCS 列转索引：a=0, b=1, ..., i=8
function colToIndex(col: string): number {
  return col.charCodeAt(0) - 'a'.charCodeAt(0)
}

// ICCS 行转索引：0=红方底线, 9=黑方底线
function rowToIndex(row: string): number {
  return parseInt(row, 10)
}

// 识别当前 board 的行朝向：
// true  => 标准化（row 0 = 黑方底线，row 9 = 红方底线）
// false => 翻转（row 0 = 红方底线，row 9 = 黑方底线）
function isBoardNormalized(board: (Piece | null)[][]): boolean {
  let redKingRow: number | null = null
  let blackKingRow: number | null = null
  let redRowSum = 0
  let blackRowSum = 0
  let redCount = 0
  let blackCount = 0

  for (let row = 0; row < 10; row++) {
    for (let col = 0; col < 9; col++) {
      const p = board[row]?.[col]
      if (!p) continue

      if (p.color === 'Red') {
        redRowSum += row
        redCount++
        if (p.kind === 'Jiang') redKingRow = row
      } else {
        blackRowSum += row
        blackCount++
        if (p.kind === 'Jiang') blackKingRow = row
      }
    }
  }

  if (redKingRow !== null && blackKingRow !== null) {
    return redKingRow > blackKingRow
  }

  if (redCount > 0 && blackCount > 0) {
    return (redRowSum / redCount) > (blackRowSum / blackCount)
  }

  return true
}

function iccsRowToBoardRow(iccsRow: number, normalized: boolean): number {
  return normalized ? (9 - iccsRow) : iccsRow
}

function iccsColToBoardCol(iccsCol: number, normalized: boolean): number {
  return normalized ? iccsCol : (8 - iccsCol)
}

function logicalColForNotation(iccsCol: number, normalized: boolean): number {
  return normalized ? iccsCol : (8 - iccsCol)
}

function pickBoardMapping(
  board: (Piece | null)[][],
  _fromCol: number,
  _fromRow: number,
  _expectedMover?: PieceColor,
): boolean {
  // 后端 board 始终为标准化朝向（row 0 = 黑方顶, row 9 = 红方底），
  // 直接用 isBoardNormalized 检测即可，不再根据 expectedMover 翻转坐标。
  return isBoardNormalized(board)
}

function oppositeColor(color: PieceColor): PieceColor {
  return color === 'Red' ? 'Black' : 'Red'
}

// 红方数字：从右往左 (九八七六五四三二一)
const redNumbers = ['九', '八', '七', '六', '五', '四', '三', '二', '一']

// 黑方数字：从左往右 (1234567890) - 实际使用 123456789
const blackNumbers = ['1', '2', '3', '4', '5', '6', '7', '8', '9']

// 棋子中文名称
function getPieceName(piece: Piece): string {
  const names: Record<string, Record<string, string>> = {
    Red: {
      Jiang: '帅', Shi: '仕', Xiang: '相', Ma: '马',
      Che: '车', Pao: '炮', Bing: '兵',
    },
    Black: {
      Jiang: '将', Shi: '士', Xiang: '象', Ma: '马',
      Che: '车', Pao: '炮', Bing: '卒',
    },
  }
  return names[piece.color]?.[piece.kind] ?? '?'
}

// 获取列名（红方用中文，黑方用数字）
// 从走棋方视角看，自己最右边是1/一
function getColName(colIdx: number, isRed: boolean): string {
  if (isRed) {
    // 红方（面向上看）：右边i(8)->一，左边a(0)->九
    return redNumbers[colIdx] ?? '?'
  } else {
    // 黑方（面向下看）：右边a(0)->1，左边i(8)->9
    return blackNumbers[colIdx] ?? '?'
  }
}

// 数字格式化（红方用中文，黑方用阿拉伯数字）
function formatNumber(n: number, isRed: boolean): string {
  if (isRed) {
    const digits = ['一', '二', '三', '四', '五', '六', '七', '八', '九']
    return digits[n - 1] ?? n.toString()
  } else {
    return n.toString()
  }
}

// 检查同一列是否有同类型棋子
function hasSameTypeInColumn(board: (Piece | null)[][], piece: Piece, col: number, row: number, normalized: boolean): { has: boolean; position: 'front' | 'back' | null } {
  let sameTypePieces: number[] = []
  for (let r = 0; r < 10; r++) {
    const p = board[r]?.[col]
    if (p && p.kind === piece.kind && p.color === piece.color && r !== row) {
      sameTypePieces.push(r)
    }
  }
  
  if (sameTypePieces.length === 0) return { has: false, position: null }
  
  // 判断是前还是后（基于走棋方视角，并兼容两种 board 朝向）
  const isAdvancingByBoardDiff = (rowDiff: number): boolean => {
    if (piece.color === 'Red') {
      return normalized ? (rowDiff < 0) : (rowDiff > 0)
    }
    return normalized ? (rowDiff > 0) : (rowDiff < 0)
  }

  const hasFrontPiece = sameTypePieces.some(r => isAdvancingByBoardDiff(r - row))
  return { has: true, position: hasFrontPiece ? 'back' : 'front' }
}

/**
 * 将 ICCS 格式的单个走法转换为中文记法
 * @param move ICCS 格式走法，如 "b2e2"
 * @param board 当前棋盘状态（注意：board 总是标准化为 row 0 = 黑方底线，row 9 = 红方底线）
 * @param redAtBottom 红方是否在屏幕下方（决定记谱视角）
 * @returns 中文记法，如 "炮二平五"
 */
export function iccsToChineseMove(
  move: string | null | undefined,
  board: (Piece | null)[][] | null,
  _redAtBottom: boolean = true,
  expectedMover?: PieceColor,
): string {
  if (!move || move.length < 4 || !board) return move || ''
  
  try {
    const fromCol = colToIndex(move[0])
    const fromRow = rowToIndex(move[1])
    const toCol = colToIndex(move[2])
    const toRow = rowToIndex(move[3])
    
    // 验证坐标范围
    if (fromCol < 0 || fromCol > 8 || toCol < 0 || toCol > 8 ||
        fromRow < 0 || fromRow > 9 || toRow < 0 || toRow > 9) {
      console.warn(`Invalid ICCS coordinates: ${move}`)
      return move
    }
    
    const normalized = pickBoardMapping(board, fromCol, fromRow, expectedMover)

    // ICCS 坐标转换到棋盘数组坐标
    // ICCS: row 0=红方底线, row 9=黑方底线
    // Board 可能是标准化或翻转坐标，需动态转换
    const actualFromRow = iccsRowToBoardRow(fromRow, normalized)
    const actualFromCol = iccsColToBoardCol(fromCol, normalized)
    const logicalFromCol = logicalColForNotation(fromCol, normalized)
    const logicalToCol = logicalColForNotation(toCol, normalized)
    
    // 验证数组边界
    if (actualFromRow < 0 || actualFromRow > 9 || actualFromCol < 0 || actualFromCol > 8) {
      console.warn(`Invalid board coordinates for ${move}: [${actualFromRow}, ${actualFromCol}]`)
      return move
    }
    
    const piece = board[actualFromRow]?.[actualFromCol]
    if (!piece) {
      console.warn(`No piece found at ${move} (board[${actualFromRow}][${actualFromCol}])`)
      return move // 找不到棋子，返回原始格式
    }
    
    const isRed = piece.color === 'Red'
    const pieceName = getPieceName(piece)
    
    // 检查是否有同类型棋子在同一列
    const { has: hasSameType, position } = hasSameTypeInColumn(board, piece, actualFromCol, actualFromRow, normalized)
    
    // 起始位置描述
    let posDesc = ''
    if (hasSameType && position) {
      posDesc = position === 'front' ? '前' : '后'
    } else {
      posDesc = getColName(logicalFromCol, isRed)
    }
    
    // 移动方向和步数（基于走棋方的视角）
    // 红方（在下）：row增加是进，row减少是退
    // 黑方（在上）：row减少是进，row增加是退
    const rowDiff = toRow - fromRow
    
    let action = ''
    let target = ''
    
    if (rowDiff === 0) {
      // 平移（仅横向移动）
      action = '平'
      target = getColName(logicalToCol, isRed)
    } else {
      // 判断是进还是退（基于走棋方的视角）
      const isAdvancing = isRed ? (rowDiff > 0) : (rowDiff < 0)
      
      if (isAdvancing) {
        action = '进'
      } else {
        action = '退'
      }
      
      // 对于马、相/象，用目标列；对于其他用步数
      if (piece.kind === 'Ma' || piece.kind === 'Xiang') {
        target = getColName(logicalToCol, isRed)
      } else {
        target = formatNumber(Math.abs(rowDiff), isRed)
      }
    }
    
    return `${pieceName}${posDesc}${action}${target}`
  } catch (e) {
    console.error('Error converting move to Chinese:', e)
    return move
  }
}

/**
 * 将 ICCS 格式的走法序列转换为中文记法
 * @param moves ICCS 格式走法数组，如 ["b2e2", "g6g5"]
 * @param initialBoard 初始棋盘状态
 * @param firstMover 首步行棋方
 * @returns 中文记法数组
 */
export function iccsSequenceToChineseNotation(moves: string[], initialBoard: (Piece | null)[][], firstMover: PieceColor = 'Red'): string[] {
  if (!moves || moves.length === 0) return []
  
  const result: string[] = []
  let currentBoard = JSON.parse(JSON.stringify(initialBoard)) // 深拷贝
  let mover: PieceColor = firstMover
  
  for (const move of moves) {
    const chineseMove = iccsToChineseMove(move, currentBoard, true, mover)
    result.push(chineseMove)
    
    // 更新棋盘状态以便下一步转换
    if (move.length >= 4) {
      const fromCol = colToIndex(move[0])
      const fromRow = rowToIndex(move[1])
      const toCol = colToIndex(move[2])
      const toRow = rowToIndex(move[3])
      
      const normalized = pickBoardMapping(currentBoard, fromCol, fromRow, mover)

      // ICCS 坐标转换到棋盘数组坐标（兼容标准化/翻转）
      const actualFromRow = iccsRowToBoardRow(fromRow, normalized)
      const actualFromCol = iccsColToBoardCol(fromCol, normalized)
      const actualToRow = iccsRowToBoardRow(toRow, normalized)
      const actualToCol = iccsColToBoardCol(toCol, normalized)
      
      const piece = currentBoard[actualFromRow]?.[actualFromCol]
      if (piece) {
        currentBoard[actualToRow][actualToCol] = piece
        currentBoard[actualFromRow][actualFromCol] = null
      }
    }

    mover = oppositeColor(mover)
  }
  
  return result
}
