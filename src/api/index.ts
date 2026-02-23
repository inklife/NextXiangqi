// Composable for Tauri IPC calls
import { invoke } from '@tauri-apps/api/core'
import type {
  AppConfig,
  AutoClickConfig,
  BookMove,
  LinkerConfig,
  EngineConfig,
  EngineState,
  GameState,
  LinkerState,
  Profile,
} from '../types'

// === Config ===
export async function getConfig(): Promise<AppConfig> {
  return invoke('get_config')
}

export async function saveConfig(config: AppConfig): Promise<void> {
  return invoke('save_config_cmd', { config })
}

export async function updateLinkerConfig(linker: LinkerConfig): Promise<void> {
  return invoke('update_linker_config', { linker })
}

// === Engine Management ===
export async function addEngine(name: string, path: string): Promise<EngineConfig> {
  return invoke('add_engine', { name, path })
}

export async function removeEngine(engineId: string): Promise<void> {
  return invoke('remove_engine', { engineId })
}

export async function getEngines(): Promise<EngineConfig[]> {
  return invoke('get_engines')
}

export async function startEngine(engineId: string): Promise<void> {
  return invoke('start_engine', { engineId })
}

export async function stopEngine(): Promise<void> {
  return invoke('stop_engine')
}

export async function engineSetOption(name: string, value: string): Promise<void> {
  return invoke('engine_set_option', { name, value })
}

export async function engineGo(
  fen: string,
  moves: string[],
  movetime?: number,
  depth?: number,
): Promise<void> {
  return invoke('engine_go', { fen, moves, movetime, depth })
}

export async function engineStop(): Promise<void> {
  return invoke('engine_stop')
}

export async function engineNewGame(): Promise<void> {
  return invoke('engine_new_game')
}

export async function engineGoPonder(
  fen: string,
  moves: string[],
  movetime?: number,
  depth?: number,
): Promise<void> {
  return invoke('engine_go_ponder', { fen, moves, movetime, depth })
}

export async function enginePonderhit(): Promise<void> {
  return invoke('engine_ponderhit')
}

export async function engineBanMoves(moves: string[]): Promise<void> {
  return invoke('engine_ban_moves', { moves })
}

export async function getEngineState(): Promise<EngineState> {
  return invoke('get_engine_state')
}

// === Game ===
export async function getGameState(): Promise<GameState> {
  return invoke('get_game_state')
}

export async function setPositionFromFen(fen: string): Promise<GameState> {
  return invoke('set_position_from_fen', { fen })
}

export async function getLinkerState(): Promise<LinkerState> {
  return invoke('get_linker_state')
}

// === Capture ===
export async function listWindows(): Promise<{ hwnd: number; title: string; class_name: string }[]> {
  return invoke('list_windows')
}

export async function screenshotWindow(hwnd: number, mode: string): Promise<string> {
  return invoke('screenshot_window', { hwnd, mode })
}

// === Recognizer ===
export async function loadModel(modelPath: string): Promise<void> {
  return invoke('load_model', { modelPath })
}

export async function getModelStatus(): Promise<[boolean, string | null, string | null]> {
  return invoke('get_model_status')
}

export async function listModelFiles(): Promise<string[]> {
  return invoke('list_model_files')
}

export async function listEngineFiles(): Promise<string[]> {
  return invoke('list_engine_files')
}

export async function copyEngineToLocal(sourcePath: string): Promise<string> {
  return invoke('copy_engine_to_local', { sourcePath })
}

export async function getEnginePath(filename: string): Promise<string> {
  return invoke('get_engine_path', { filename })
}

export async function recognizeWindow(hwnd: number, mode: string): Promise<unknown> {
  return invoke('recognize_window', { hwnd, mode })
}

// === Linker ===
export async function startLinker(hwnd: number, myTurnFirst: boolean): Promise<void> {
  return invoke('start_linker', { hwnd, myTurnFirst })
}

export async function stopLinker(): Promise<void> {
  return invoke('stop_linker')
}

export async function pauseLinker(): Promise<void> {
  return invoke('pause_linker')
}

export async function resumeLinker(): Promise<void> {
  return invoke('resume_linker')
}

// === Auto-click ===
export async function startAutoClick(hwnd: number): Promise<void> {
  return invoke('start_auto_click', { hwnd })
}

export async function stopAutoClick(): Promise<void> {
  return invoke('stop_auto_click')
}

export async function updateAutoClickConfig(config: AutoClickConfig): Promise<void> {
  return invoke('update_auto_click_config', { config })
}

export async function saveXupanImage(
  imageData: Uint8Array,
  profileName: string,
  format: string
): Promise<string> {
  return invoke('save_xupan_image', { imageData: Array.from(imageData), profileName, format })
}

export async function listXupanImages(profileName: string): Promise<string[]> {
  return invoke('list_xupan_images', { profileName })
}

export async function getXupanImagePath(filename: string): Promise<string> {
  return invoke('get_xupan_image_path', { filename })
}

export async function deleteXupanImage(filename: string): Promise<void> {
  return invoke('delete_xupan_image', { filename })
}

// === Openbook ===
export async function queryCloudBook(fen: string): Promise<BookMove[]> {
  return invoke('query_cloud_book', { fen })
}

export async function selectBookMove(moves: BookMove[]): Promise<BookMove | null> {
  return invoke('select_book_move_cmd', { moves })
}

// === Profiles ===
export async function getProfiles(): Promise<Profile[]> {
  return invoke('get_profiles')
}

export async function saveProfile(
  name: string,
  windowTitle: string | null,
  windowClass: string | null,
): Promise<Profile> {
  return invoke('save_profile', { name, windowTitle, windowClass })
}

export async function loadProfile(profileId: string): Promise<void> {
  return invoke('load_profile', { profileId })
}

export async function deleteProfile(profileId: string): Promise<void> {
  return invoke('delete_profile', { profileId })
}
