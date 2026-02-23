// Types shared between frontend and Rust backend (mirrors Rust types)

// === Engine Types ===

export type Protocol = 'UCI' | 'UCCI' | 'Unknown'

export type EngineOptionType =
  | { type: 'Check'; default: boolean }
  | { type: 'Spin'; default: number; min: number; max: number }
  | { type: 'Combo'; default: string; options: string[] }
  | { type: 'Button' }
  | { type: 'String'; default: string }

export interface EngineOption {
  name: string
  option_type: EngineOptionType
}

export type Score =
  | { Cp: number }
  | { Mate: number }

export interface EngineInfo {
  depth: number | null
  seldepth: number | null
  score: Score | null
  time: number | null
  nodes: number | null
  nps: number | null
  pv: string[]
  multipv: number | null
}

export interface BestMove {
  bestmove: string
  ponder: string | null
}

export type EngineState = 'Stopped' | 'Starting' | 'Ready' | 'Analyzing' | 'Pondering' | 'Error'

export interface EngineConfig {
  id: string
  name: string
  path: string
  protocol: Protocol
  options: Record<string, string>
}

// === Engine Events ===

export type EngineEvent =
  | { type: 'Ready'; protocol: Protocol; name: string; options: EngineOption[] }
  | { type: 'Info' } & EngineInfo
  | { type: 'BestMove'; bestmove: BestMove; elapsed_ms: number }
  | { type: 'Error'; message: string }
  | { type: 'Stopped' }

// === Config Types ===

export type CaptureMode = 'Background' | 'Foreground'
export type MouseMode = 'Background' | 'Foreground'

export interface LinkerConfig {
  capture_mode: CaptureMode
  mouse_mode: MouseMode
  click_interval_ms: number
  move_delay_min_ms: number
  move_delay_max_ms: number
  confirm_frames: number
  dpi_scale: number
  move_retry_count: number
  move_fail_check_count: number
  scan_interval_ms: number
  anti_repetition: boolean
  instant_mate_move: boolean
}

export type TimeControl =
  | { MoveTime: number }
  | { Depth: number }
  | 'Infinite'

export interface EngineSettings {
  engines: EngineConfig[]
  active_engine_id: string | null
  time_control: TimeControl
  engine_move_delay_ms: number
  book_move_delay_ms: number
  ponder_enabled: boolean
  multi_pv: number
}

export type BookStrategy = 'BestScore' | 'BestWinRate' | 'RandomPositive' | 'FullRandom'
export type BookFormat = 'BH' | 'PF' | 'XQB' | 'OBK' | 'CloudDB'

export interface BookMove {
  mv: string
  score: number | null
  win_rate: number | null
  draw_rate: number | null
  note: string | null
}

export interface BookConfig {
  enabled: boolean
  path: string
  format: BookFormat
  priority: number
}

export interface OpenBookSettings {
  enabled: boolean
  books: BookConfig[]
  strategy: BookStrategy
  max_book_moves: number
  cloud_enabled: boolean
  cloud_url: string
  cloud_delay_min_ms: number
  cloud_delay_max_ms: number
}

export interface AutoClickConfig {
  enabled: boolean
  template_path: string | null
  interval_ms: number
  threshold: number
}

export interface UiSettings {
  piece_style: string
  board_style: string
  show_arrows: boolean
  show_pv: boolean
  language: string
}

export interface Profile {
  id: string
  name: string
  window_title: string | null
  window_class: string | null
  linker: LinkerConfig
  time_control: TimeControl
  auto_click: AutoClickConfig
}

export interface AppConfig {
  model_path?: string
  onnx_threads: number
  linker: LinkerConfig
  engine: EngineSettings
  openbook: OpenBookSettings
  auto_click: AutoClickConfig
  profiles: Profile[]
  ui: UiSettings
}

// === Game Types ===

export type PieceColor = 'Red' | 'Black'
export type PieceKind = 'Jiang' | 'Shi' | 'Xiang' | 'Ma' | 'Che' | 'Pao' | 'Bing'

export interface Piece {
  color: PieceColor
  kind: PieceKind
}

export interface GameState {
  board: (Piece | null)[][]
  fen: string
  moves: string[]
  side_to_move: PieceColor
  move_number: number
  halfmove_clock: number
  red_at_bottom: boolean
}

// === Linker Types ===

export type LinkerState =
  | 'Idle'
  | 'WaitingForBoard'
  | 'WaitingForOpponent'
  | 'Analyzing'
  | 'Moving'
  | 'Verifying'
  | 'Paused'
  | 'Error'
