<script setup lang="ts">
import { ref, onMounted, onUnmounted } from 'vue'
import type { AppConfig, Profile } from '../types'
import * as api from '../api'
import { useI18n } from '../composables/useI18n'

const { t, selectedLanguage, setLanguage } = useI18n()

const config = ref<AppConfig | null>(null)
const profiles = ref<Profile[]>([])
const activeTab = ref<'linker' | 'engine' | 'openbook' | 'autoclick' | 'profiles' | 'more'>('linker')

// YOLO Model management
const modelList = ref<string[]>([])
const selectedModel = ref<string | null>(null)
const isLoadingModels = ref(false)
const modelLoaded = ref(false)
const currentModelPath = ref<string | null>(null)
const modelProvider = ref<string | null>(null)

// Engine management
const availableEngines = ref<string[]>([])
const showAddEngineForm = ref(false)
const newEngineName = ref('')
const newEnginePath = ref('')

// Auto-click image management
const xupanImages = ref<string[]>([])
const xupanImageUrls = ref<Map<string, string>>(new Map())
const autoclickLogs = ref<string[]>([])
const isPastingImage = ref(false)

// Event listeners cleanup
const unlistenLinker = ref<(() => void) | null>(null)

// State messages
const msg = ref('')
const msgType = ref<'ok' | 'err'>('ok')

function notify(text: string, ok = true) {
  msg.value = text
  msgType.value = ok ? 'ok' : 'err'
  setTimeout(() => { msg.value = '' }, 2500)
}

// Handle language change
async function handleLanguageChange() {
  try {
    await setLanguage(selectedLanguage.value)
  } catch (err) {
    console.error('Failed to save language setting:', err)
  }
}

// Time control UI
const timeControlMode = ref<'movetime' | 'depth' | 'infinite'>('movetime')
const moveTimeValue = ref(3000)
const depthValue = ref(20)

// Profile creation
const newProfileName = ref('')

onMounted(async () => {
  try {
    config.value = await api.getConfig()
    profiles.value = await api.getProfiles()
    // Parse time control
    const tc = config.value.engine.time_control
    if (typeof tc === 'string' && tc === 'Infinite') {
      timeControlMode.value = 'infinite'
    } else if (typeof tc === 'object' && 'MoveTime' in tc) {
      timeControlMode.value = 'movetime'
      moveTimeValue.value = tc.MoveTime
    } else if (typeof tc === 'object' && 'Depth' in tc) {
      timeControlMode.value = 'depth'
      depthValue.value = tc.Depth
    }
    // Load model list and status
    await refreshModels()
    // Load available engine files
    await loadAvailableEngines()
    // Load xupan images
    await loadXupanImages()
    // Setup paste event listener
    setupPasteListener()
    // Setup autoclick event listener
    setupAutoclickListener()
    // Setup linker event listener
    await setupLinkerListener()
  } catch (err) {
    console.error('Failed to load config:', err)
  }
})

onUnmounted(() => {
  if (unlistenLinker.value) {
    unlistenLinker.value()
  }
})

async function saveLinkerSettings() {
  if (!config.value) return
  try {
    await api.updateLinkerConfig(config.value.linker)
    notify(t('linker.settingsSaved'))
  } catch (err) {
    notify(String(err), false)
  }
}

async function saveFullConfig() {
  if (!config.value) return
  // Build time control
  if (timeControlMode.value === 'movetime') {
    config.value.engine.time_control = { MoveTime: moveTimeValue.value }
  } else if (timeControlMode.value === 'depth') {
    config.value.engine.time_control = { Depth: depthValue.value }
  } else {
    config.value.engine.time_control = 'Infinite'
  }
  try {
    await api.saveConfig(config.value)
    notify(t('common.settingsSaved'))
  } catch (err) {
    notify(String(err), false)
  }
}

async function saveAutoClickConfig() {
  if (!config.value) return
  try {
    await api.updateAutoClickConfig(config.value.auto_click)
    notify(t('autoclick.settingsSaved'))
  } catch (err) {
    notify(String(err), false)
  }
}

async function createProfile() {
  if (!newProfileName.value.trim()) {
    notify(t('profiles.enterName'), false)
    return
  }
  try {
    const p = await api.saveProfile(newProfileName.value.trim(), null, null)
    profiles.value.push(p)
    newProfileName.value = ''
    notify(t('profiles.profileSaved'))
  } catch (err) {
    notify(String(err), false)
  }
}

async function applyProfile(id: string) {
  try {
    await api.loadProfile(id)
    config.value = await api.getConfig()
    notify(t('profiles.profileLoaded'))
  } catch (err) {
    notify(String(err), false)
  }
}

async function removeProfile(id: string) {
  try {
    await api.deleteProfile(id)
    profiles.value = profiles.value.filter(p => p.id !== id)
    notify(t('profiles.profileDeleted'))
  } catch (err) {
    notify(String(err), false)
  }
}

async function refreshModels() {
  isLoadingModels.value = true
  try {
    modelList.value = await api.listModelFiles()
    // Get current model status
    const [loaded, path, provider] = await api.getModelStatus()
    modelLoaded.value = loaded
    currentModelPath.value = path
    modelProvider.value = provider
    if (path && !selectedModel.value) {
      selectedModel.value = path
    } else if (!selectedModel.value && modelList.value.length > 0) {
      selectedModel.value = modelList.value[0]
    }
  } catch (err) {
    console.error('Failed to list models:', err)
  } finally {
    isLoadingModels.value = false
  }
}

async function loadSelectedModel() {
  if (!selectedModel.value) return
  try {
    await api.loadModel(selectedModel.value)
    const [loaded, path, provider] = await api.getModelStatus()
    modelLoaded.value = loaded
    currentModelPath.value = path
    modelProvider.value = provider
    if (config.value) {
      config.value.model_path = selectedModel.value
      await api.saveConfig(config.value)
    }
    const providerInfo = provider ? ` (${provider})` : ''
    notify(t('linker.modelLoaded') + providerInfo)
  } catch (err) {
    notify(String(err), false)
  }
}

async function loadAvailableEngines() {
  try {
    availableEngines.value = await api.listEngineFiles()
  } catch (err) {
    console.error('Failed to load available engines:', err)
  }
}

async function addEngine() {
  if (!newEngineName.value.trim() || !newEnginePath.value.trim()) {
    notify(t('engine.engineName') + ' / ' + t('engine.enginePath') + ' required', false)
    return
  }
  try {
    const cleanPath = newEnginePath.value.trim().replace(/^"|"$/g, '').replace(/^'|'$/g, '').trim()
    const engine = await api.addEngine(newEngineName.value.trim(), cleanPath)
    if (config.value) {
      config.value.engine.engines.push(engine)
      // If no active engine, set this as active
      if (!config.value.engine.active_engine_id) {
        config.value.engine.active_engine_id = engine.id
        await api.saveConfig(config.value)
      }
    }
    newEngineName.value = ''
    newEnginePath.value = ''
    showAddEngineForm.value = false
    notify(t('engine.engineAdded'))
  } catch (err) {
    notify(String(err), false)
  }
}

async function removeEngine(engineId: string) {
  if (!config.value) return
  // Don't allow removing if only one engine
  if (config.value.engine.engines.length <= 1) {
    notify(t('engine.cannotRemoveLastEngine'), false)
    return
  }
  try {
    await api.removeEngine(engineId)
    config.value.engine.engines = config.value.engine.engines.filter(e => e.id !== engineId)
    // If removing active engine, clear it
    if (config.value.engine.active_engine_id === engineId) {
      config.value.engine.active_engine_id = null
      await api.saveConfig(config.value)
    }
    notify(t('engine.engineRemoved'))
  } catch (err) {
    notify(String(err), false)
  }
}

async function selectEngineFile(filename: string) {
  try {
    const path = await api.getEnginePath(filename)
    newEnginePath.value = path
  } catch (err) {
    console.error('Failed to get engine path:', err)
  }
}

async function loadXupanImages() {
  try {
    xupanImages.value = await api.listXupanImages('default')
    // Load image URLs
    xupanImageUrls.value.clear()
    for (const img of xupanImages.value) {
      try {
        const path = await api.getXupanImagePath(img)
        // Use convertFileSrc from Tauri to get proper asset URL
        const { convertFileSrc } = await import('@tauri-apps/api/core')
        xupanImageUrls.value.set(img, convertFileSrc(path))
      } catch (err) {
        console.error(`Failed to load image path for ${img}:`, err)
      }
    }
  } catch (err) {
    console.error('Failed to load xupan images:', err)
  }
}

function getImageUrl(filename: string): string {
  return xupanImageUrls.value.get(filename) || ''
}

async function handlePasteImage(event: ClipboardEvent) {
  const items = event.clipboardData?.items
  if (!items) return

  for (let i = 0; i < items.length; i++) {
    const item = items[i]
    if (item.type.indexOf('image') !== -1) {
      isPastingImage.value = true
      try {
        const blob = item.getAsFile()
        if (!blob) continue

        const arrayBuffer = await blob.arrayBuffer()
        const uint8Array = new Uint8Array(arrayBuffer)
        
        const format = item.type.split('/')[1] || 'png'
        const filename = await api.saveXupanImage(uint8Array, 'default', format)
        
        await loadXupanImages()
        notify(t('autoclick.imageManagement') + ': ' + filename)
      } catch (err) {
        notify(String(err), false)
      } finally {
        isPastingImage.value = false
      }
      break
    }
  }
}

function setupPasteListener() {
  window.addEventListener('paste', handlePasteImage)
}

async function deleteImage(filename: string) {
  try {
    await api.deleteXupanImage(filename)
    await loadXupanImages()
    notify(t('common.deleted') || '已删除')
  } catch (err) {
    notify(String(err), false)
  }
}

function setupAutoclickListener() {
  // Listen to autoclick events from backend
  if (typeof window !== 'undefined' && 'listen' in window) {
    import('@tauri-apps/api/event').then(({ listen }) => {
      listen('autoclick-event', (event: any) => {
        const data = event.payload
        let logMessage = ''
        
        switch (data.type) {
          case 'Started':
            logMessage = t('autoclick.log.started', { 
              interval: String(data.interval_ms), 
              threshold: String(data.threshold) 
            })
            break
          case 'Scanning':
            logMessage = t('autoclick.log.scanning', { count: String(data.scan_count) })
            break
          case 'FoundMatch':
            logMessage = t('autoclick.log.found', { 
              count: String(data.scan_count), 
              x: String(data.x), 
              y: String(data.y) 
            })
            break
          case 'NoMatch':
            logMessage = t('autoclick.log.notFound', { count: String(data.scan_count) })
            break
          case 'Clicked':
            logMessage = t('autoclick.log.clicked')
            break
          case 'Stopped':
            logMessage = t('autoclick.log.stopped', { scans: String(data.total_scans) })
            break
          case 'Error':
            logMessage = t('autoclick.log.error', { message: data.message })
            break
        }
        
        if (logMessage) {
          const timestamp = new Date().toLocaleTimeString()
          autoclickLogs.value.unshift(`[${timestamp}] ${logMessage}`)
          // Keep only last 50 logs
          if (autoclickLogs.value.length > 50) {
            autoclickLogs.value = autoclickLogs.value.slice(0, 50)
          }
        }
      })
    })
  }
}

async function setupLinkerListener() {
  // Listen to linker events from backend
  const { listen } = await import('@tauri-apps/api/event')
  unlistenLinker.value = await listen<Record<string, unknown>>('linker-event', (event) => {
    const data = event.payload as Record<string, unknown>
    const evType = data.type as string
    
    // Handle model_switched event
    if (evType === 'model_switched') {
      const modelPath = data.model_path as string
      if (modelPath) {
        // Update selected model in UI
        selectedModel.value = modelPath
        currentModelPath.value = modelPath
        // Refresh model status
        refreshModels().catch(() => {})
        console.log('[Model Switched]', modelPath)
      }
    }
  })
}
</script>

<template>
  <div class="settings-panel">
    <!-- Toast notification -->
    <div v-if="msg" :class="['toast', msgType === 'ok' ? 'toast-ok' : 'toast-err']">{{ msg }}</div>

    <!-- Tabs -->
    <div class="settings-tabs">
      <button :class="['tab', { active: activeTab === 'linker' }]" @click="activeTab = 'linker'">{{ t('settings.linker') }}</button>
      <button :class="['tab', { active: activeTab === 'engine' }]" @click="activeTab = 'engine'">{{ t('settings.engine') }}</button>
      <button :class="['tab', { active: activeTab === 'openbook' }]" @click="activeTab = 'openbook'">{{ t('settings.openbook') }}</button>
      <button :class="['tab', { active: activeTab === 'autoclick' }]" @click="activeTab = 'autoclick'">{{ t('settings.autoclick') }}</button>
      <button :class="['tab', { active: activeTab === 'profiles' }]" @click="activeTab = 'profiles'">{{ t('settings.profiles') }}</button>
      <button :class="['tab', { active: activeTab === 'more' }]" @click="activeTab = 'more'">{{ t('settings.more') }}</button>
    </div>

    <div class="settings-content" v-if="config">

      <!-- ─── Linker Settings ─── -->
      <div v-show="activeTab === 'linker'" class="tab-content">
        <div class="setting-group">
          <h4>{{ t('linker.captureMode') }}</h4>
          <div class="radio-group">
            <label><input type="radio" v-model="config.linker.capture_mode" value="Background" @change="saveLinkerSettings" /> {{ t('linker.captureMode.background') }}</label>
            <label><input type="radio" v-model="config.linker.capture_mode" value="Foreground" @change="saveLinkerSettings" /> {{ t('linker.captureMode.foreground') }}</label>
          </div>
        </div>

        <div class="setting-group">
          <h4>{{ t('linker.mouseMode') }}</h4>
          <div class="radio-group">
            <label><input type="radio" v-model="config.linker.mouse_mode" value="Background" @change="saveLinkerSettings" /> {{ t('linker.mouseMode.background') }}</label>
            <label><input type="radio" v-model="config.linker.mouse_mode" value="Foreground" @change="saveLinkerSettings" /> {{ t('linker.mouseMode.foreground') }}</label>
          </div>
        </div>

        <div class="setting-group">
          <h4>{{ t('linker.clickInterval') }}</h4>
          <input type="number" v-model.number="config.linker.click_interval_ms" min="50" max="1000" class="form-input" @change="saveLinkerSettings" />
        </div>

        <div class="setting-group">
          <h4>{{ t('linker.moveDelayRange') }}</h4>
          <div class="range-inputs">
            <input type="number" v-model.number="config.linker.move_delay_min_ms" min="0" max="10000" class="form-input" :placeholder="t('linker.moveDelayMin')" @change="saveLinkerSettings" />
            <span>~</span>
            <input type="number" v-model.number="config.linker.move_delay_max_ms" min="0" max="10000" class="form-input" :placeholder="t('linker.moveDelayMax')" @change="saveLinkerSettings" />
          </div>
        </div>

        <div class="setting-group">
          <h4>{{ t('linker.confirmFrames') }}</h4>
          <input type="number" v-model.number="config.linker.confirm_frames" min="1" max="10" class="form-input" @change="saveLinkerSettings" />
        </div>

        <div class="setting-group">
          <h4>{{ t('linker.dpiScale') }}</h4>
          <input type="number" v-model.number="config.linker.dpi_scale" min="0.5" max="4" step="0.25" class="form-input" @change="saveLinkerSettings" />
        </div>

        <div class="setting-group">
          <h4>{{ t('linker.scanInterval') }}</h4>
          <input type="number" v-model.number="config.linker.scan_interval_ms" min="50" max="2000" class="form-input" @change="saveLinkerSettings" />
          <p class="hint">{{ t('linker.scanIntervalHint') }}</p>
        </div>

        <div class="setting-group">
          <h4>{{ t('linker.onnxThreads') }}</h4>
          <input type="number" v-model.number="config.onnx_threads" min="1" max="32" class="form-input" @change="saveFullConfig" />
          <p class="hint">{{ t('linker.onnxThreadsHint') }}</p>
        </div>

        <div class="setting-group">
          <h4>{{ t('linker.model') }}</h4>
          <div class="inline-group">
            <select 
              v-model="selectedModel" 
              class="form-input" 
              @change="loadSelectedModel"
            >
              <option :value="null" disabled>{{ t('linker.selectModel') }}</option>
              <option v-for="model in modelList" :key="model" :value="model">
                {{ model }}
              </option>
            </select>
            <button class="btn-primary" @click="refreshModels" :disabled="isLoadingModels">
              {{ isLoadingModels ? '...' : '↻' }}
            </button>
          </div>
          <div v-if="modelLoaded && currentModelPath" class="model-status-info">
            <span class="status-badge status-loaded">{{ t('linker.modelLoaded') }}</span>
            <span class="model-path">{{ currentModelPath }}</span>
            <span v-if="modelProvider" class="provider-badge" :class="{ 'gpu-provider': modelProvider.includes('GPU') || modelProvider.includes('DirectML') }">{{ modelProvider }}</span>
          </div>
          <div v-else class="model-status-info">
            <span class="status-badge status-not-loaded">{{ t('linker.modelNotLoaded') }}</span>
          </div>
          <p class="hint">{{ t('linker.modelHint') }}</p>
        </div>

        <div class="setting-group">
          <h4>{{ t('linker.moveRetry') }}</h4>
          <div class="two-col">
            <div>
              <label class="sub-label">{{ t('linker.maxRetries') }}</label>
              <input type="number" v-model.number="config.linker.move_retry_count" min="0" max="10" class="form-input" @change="saveLinkerSettings" />
            </div>
            <div>
              <label class="sub-label">{{ t('linker.failureThreshold') }}</label>
              <input type="number" v-model.number="config.linker.move_fail_check_count" min="1" max="20" class="form-input" @change="saveLinkerSettings" />
            </div>
          </div>
        </div>

        <div class="setting-group checkboxes">
          <label class="checkbox-label">
            <input type="checkbox" v-model="config.linker.anti_repetition" @change="saveLinkerSettings" />
            {{ t('linker.antiRepetition') }}
          </label>
          <label class="checkbox-label">
            <input type="checkbox" v-model="config.linker.instant_mate_move" @change="saveLinkerSettings" />
            {{ t('linker.instantMateMove') }}
          </label>
        </div>
      </div>

      <!-- ─── Engine Settings ─── -->
      <div v-show="activeTab === 'engine'" class="tab-content">
        <div class="setting-group">
          <h4>{{ t('engine.management') }}</h4>
          <div class="inline-group">
            <select v-model="config.engine.active_engine_id" class="form-input" @change="saveFullConfig">
              <option :value="null">{{ t('engine.noEngineSelected') }}</option>
              <option v-for="engine in config.engine.engines" :key="engine.id" :value="engine.id">
                {{ engine.name }}
              </option>
            </select>
            <button class="btn-primary" @click="showAddEngineForm = !showAddEngineForm">
              {{ showAddEngineForm ? t('engine.cancel') : t('engine.addEngine') }}
            </button>
          </div>
        </div>

        <!-- Add Engine Form -->
        <div v-if="showAddEngineForm" class="setting-group add-engine-form">
          <div class="form-row">
            <label class="sub-label">{{ t('engine.engineName') }}</label>
            <input 
              type="text" 
              v-model="newEngineName" 
              class="form-input" 
              :placeholder="t('engine.engineName')"
              @keydown.enter="addEngine"
            />
          </div>
          
          <div class="form-row">
            <label class="sub-label">{{ t('engine.enginePath') }}</label>
            <div class="inline-group">
              <input 
                type="text" 
                v-model="newEnginePath" 
                class="form-input" 
                :placeholder="t('engine.pathHint')"
              />
            </div>
          </div>

          <div v-if="availableEngines.length > 0" class="form-row">
            <label class="sub-label">{{ t('engine.availableEngines') }}</label>
            <select class="form-input" @change="selectEngineFile(($event.target as HTMLSelectElement).value)">
              <option value="">{{ t('engine.selectEngineFile') }}</option>
              <option v-for="file in availableEngines" :key="file" :value="file">
                {{ file }}
              </option>
            </select>
          </div>

          <div class="form-actions">
            <button class="btn-primary" @click="addEngine" :disabled="!newEngineName || !newEnginePath">
              {{ t('engine.add') }}
            </button>
            <button class="btn-secondary" @click="showAddEngineForm = false">
              {{ t('engine.cancel') }}
            </button>
          </div>
        </div>

        <!-- Engine List -->
        <div v-if="config.engine.engines.length > 0" class="setting-group">
          <h4>{{ t('engine.engineName') }}</h4>
          <div v-for="engine in config.engine.engines" :key="engine.id" class="engine-item">
            <div class="engine-info">
              <span class="engine-name">{{ engine.name }}</span>
              <span class="engine-path">{{ engine.path }}</span>
            </div>
            <button 
              class="btn-small btn-danger" 
              @click="removeEngine(engine.id)"
              :disabled="config.engine.engines.length <= 1"
              :title="config.engine.engines.length <= 1 ? '无法删除最后一个引擎' : t('engine.remove')"
            >
              {{ t('engine.remove') }}
            </button>
          </div>
        </div>

        <div class="setting-group">
          <h4>{{ t('engine.timeControl') }}</h4>
          <div class="radio-group">
            <label><input type="radio" v-model="timeControlMode" value="movetime" @change="saveFullConfig" /> {{ t('engine.fixedTime') }}</label>
            <label><input type="radio" v-model="timeControlMode" value="depth" @change="saveFullConfig" /> {{ t('engine.fixedDepth') }}</label>
            <label><input type="radio" v-model="timeControlMode" value="infinite" @change="saveFullConfig" /> {{ t('engine.infinite') }}</label>
          </div>
          <div v-if="timeControlMode === 'movetime'" class="sub-setting">
            <label class="sub-label">{{ t('engine.moveTimeMs') }}</label>
            <input type="number" v-model.number="moveTimeValue" min="100" max="300000" class="form-input" @change="saveFullConfig" />
          </div>
          <div v-if="timeControlMode === 'depth'" class="sub-setting">
            <label class="sub-label">{{ t('engine.searchDepth') }}</label>
            <input type="number" v-model.number="depthValue" min="1" max="100" class="form-input" @change="saveFullConfig" />
          </div>
        </div>

        <div class="setting-group">
          <h4>{{ t('engine.outputDelay') }}</h4>
          <input type="number" v-model.number="config.engine.engine_move_delay_ms" min="0" max="10000" class="form-input" @change="saveFullConfig" />
        </div>

        <div class="setting-group">
          <h4>{{ t('engine.bookDelay') }}</h4>
          <input type="number" v-model.number="config.engine.book_move_delay_ms" min="0" max="10000" class="form-input" @change="saveFullConfig" />
        </div>

        <!-- <div class="setting-group">
          <h4>{{ t('engine.multiPvCount') }}</h4>
          <input type="number" v-model.number="config.engine.multi_pv" min="1" max="10" class="form-input" @change="saveFullConfig" />
        </div>

        <div class="setting-group">
          <label class="checkbox-label">
            <input type="checkbox" v-model="config.engine.ponder_enabled" @change="saveFullConfig" />
            {{ t('engine.ponderEnabled') }}
          </label>
        </div> -->
      </div>

      <!-- ─── Opening Book Settings ─── -->
      <div v-show="activeTab === 'openbook'" class="tab-content">
        <div class="setting-group">
          <label class="checkbox-label">
            <input type="checkbox" v-model="config.openbook.enabled" @change="saveFullConfig" />
            {{ t('openbook.enabled') }}
          </label>
        </div>

        <div class="setting-group">
          <h4>{{ t('openbook.selectionStrategy') }}</h4>
          <select v-model="config.openbook.strategy" class="form-input" @change="saveFullConfig">
            <option value="BestScore">{{ t('openbook.strategy.bestScore') }}</option>
            <option value="BestWinRate">{{ t('openbook.strategy.bestWinRate') }}</option>
            <option value="RandomPositive">{{ t('openbook.strategy.randomPositive') }}</option>
            <option value="FullRandom">{{ t('openbook.strategy.fullRandom') }}</option>
          </select>
        </div>

        <div class="setting-group">
          <h4>{{ t('openbook.maxMoves') }}</h4>
          <input type="number" v-model.number="config.openbook.max_book_moves" min="0" max="100" class="form-input" @change="saveFullConfig" />
        </div>

        <div class="setting-group">
          <h4>{{ t('openbook.cloudSettings') }}</h4>
          <label class="checkbox-label" style="margin-bottom: 6px;">
            <input type="checkbox" v-model="config.openbook.cloud_enabled" @change="saveFullConfig" />
            {{ t('openbook.enableCloud') }}
          </label>
          
          <div v-if="config.openbook.cloud_enabled">
            <input
              type="text"
              v-model="config.openbook.cloud_url"
              class="form-input"
              :placeholder="t('openbook.cloudUrl')"
              @change="saveFullConfig"
              style="margin-bottom: 8px;"
            />
            
            <div class="sub-setting">
              <label class="sub-label">{{ t('openbook.cloudDelayMin') }} ~ {{ t('openbook.cloudDelayMax') }}</label>
              <div class="range-inputs">
                <input 
                  type="number" 
                  v-model.number="config.openbook.cloud_delay_min_ms" 
                  min="0" 
                  max="10000" 
                  class="form-input" 
                  :placeholder="t('openbook.cloudDelayMin')"
                  @change="saveFullConfig" 
                />
                <span>~</span>
                <input 
                  type="number" 
                  v-model.number="config.openbook.cloud_delay_max_ms" 
                  min="0" 
                  max="10000" 
                  class="form-input" 
                  :placeholder="t('openbook.cloudDelayMax')"
                  @change="saveFullConfig" 
                />
              </div>
            </div>

            <p class="hint">{{ t('openbook.cloudDelayHint') }}</p>
          </div>
        </div>
      </div>

      <!-- ─── Auto-click Settings ─── -->
      <div v-show="activeTab === 'autoclick'" class="tab-content">
        <div class="setting-group">
          <label class="checkbox-label">
            <input type="checkbox" v-model="config.auto_click.enabled" @change="saveAutoClickConfig" />
            {{ t('autoclick.enable') }}
          </label>
        </div>

        <div class="setting-group">
          <h4>{{ t('autoclick.detectionInterval') }}</h4>
          <input type="number" v-model.number="config.auto_click.interval_ms" min="500" max="30000" class="form-input" @change="saveAutoClickConfig" />
        </div>

        <div class="setting-group">
          <h4>{{ t('autoclick.matchThreshold') }}</h4>
          <input type="number" v-model.number="config.auto_click.threshold" min="0.5" max="1.0" step="0.05" class="form-input" @change="saveAutoClickConfig" />
        </div>

        <div class="setting-group">
          <h4>{{ t('autoclick.imageManagement') }}</h4>
          <p class="hint">{{ t('autoclick.imageManagementHint') }}</p>
          
          <div class="paste-area" :class="{ pasting: isPastingImage }">
            <div class="paste-hint">
              {{ isPastingImage ? '正在保存...' : 'Ctrl+V 粘贴截图' }}
            </div>
          </div>

          <div v-if="xupanImages.length > 0" class="image-list">
            <div v-for="(img, index) in xupanImages" :key="img" class="image-item">
              <div class="image-preview-container">
                <img 
                  :src="getImageUrl(img)" 
                  :alt="img"
                  class="image-preview"
                />
                <div class="image-overlay">
                  <span class="image-name">{{ img }}</span>
                  <button class="btn-small btn-danger" @click="deleteImage(img)">删除</button>
                </div>
              </div>
              <div v-if="index === 0" class="template-badge">{{ t('autoclick.template') }}</div>
            </div>
          </div>
          <div v-else class="empty-hint">{{ t('autoclick.noImageCaptured') }}</div>
        </div>

        <div class="setting-group">
          <h4>{{ t('autoclick.logTitle') }}</h4>
          <div class="log-container">
            <div v-if="autoclickLogs.length === 0" class="empty-hint">{{ t('autoclick.noLogs') }}</div>
            <div v-else class="log-list">
              <div v-for="(log, index) in autoclickLogs" :key="index" class="log-item">
                {{ log }}
              </div>
            </div>
          </div>
        </div>
      </div>

      <!-- ─── Profile Management ─── -->
      <div v-show="activeTab === 'profiles'" class="tab-content">
        <div class="setting-group">
          <h4>{{ t('profiles.saveCurrentConfig') }}</h4>
          <div class="inline-group">
            <input type="text" v-model="newProfileName" class="form-input" :placeholder="t('profiles.namePlaceholder')" @keydown.enter="createProfile" />
            <button class="btn-primary" @click="createProfile">{{ t('profiles.save') }}</button>
          </div>
        </div>

        <div class="setting-group">
          <h4>{{ t('profiles.savedProfiles') }}</h4>
          <div v-if="profiles.length === 0" class="empty-hint">{{ t('profiles.noProfiles') }}</div>
          <div v-for="p in profiles" :key="p.id" class="profile-item">
            <div class="profile-info">
              <span class="profile-name">{{ p.name }}</span>
              <span v-if="p.window_title" class="profile-meta">{{ p.window_title }}</span>
            </div>
            <div class="profile-actions">
              <button class="btn-small btn-primary" @click="applyProfile(p.id)">{{ t('profiles.load') }}</button>
              <button class="btn-small btn-danger" @click="removeProfile(p.id)">{{ t('profiles.delete') }}</button>
            </div>
          </div>
        </div>
      </div>

      <!-- ─── More Settings ─── -->
      <div v-show="activeTab === 'more'" class="tab-content">
        <!-- Language Selection -->
        <div class="setting-group">
          <h4>{{ t('settings.language') }}</h4>
          <select v-model="selectedLanguage" @change="handleLanguageChange" class="form-input">
            <option value="auto">{{ t('lang.auto') }}</option>
            <option value="zh-CN">{{ t('lang.chinese') }}</option>
            <option value="en">{{ t('lang.english') }}</option>
          </select>
        </div>

        <!-- About Information -->
        <div class="about-content">
          <h2>NextXiangqi</h2>
          <p>{{ t('about.subtitle') }}</p>
          <p class="version">{{ t('about.version') }}</p>
          <p class="tech-stack">Tauri 2 + Vue 3 + Rust</p>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.settings-panel {
  display: flex;
  flex-direction: column;
  height: 100%;
  position: relative;
}

.toast {
  position: absolute;
  top: 4px;
  left: 50%;
  transform: translateX(-50%);
  z-index: 100;
  padding: 4px 12px;
  border-radius: 4px;
  font-size: 12px;
  pointer-events: none;
  animation: fadein 0.2s ease;
}
.toast-ok { background: #2a6532; color: #a8f0b0; }
.toast-err { background: #652a2a; color: #f0a8a8; }

@keyframes fadein { from { opacity: 0; } to { opacity: 1; } }

.settings-tabs {
  display: flex;
  flex-wrap: wrap;
  border-bottom: 1px solid var(--border-color);
  background: var(--bg-secondary);
}

.tab {
  flex: 1;
  min-width: 0;
  padding: 7px 2px;
  border: none;
  background: none;
  color: var(--text-secondary);
  cursor: pointer;
  font-size: 11px;
  border-bottom: 2px solid transparent;
  transition: all 0.15s;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.tab:hover { color: var(--text-primary); background: var(--bg-hover); }
.tab.active { color: var(--color-primary); border-bottom-color: var(--color-primary); }

.settings-content { flex: 1; overflow-y: auto; }
.tab-content { padding: 12px; }
.setting-group { margin-bottom: 14px; }
.setting-group h4 { margin: 0 0 6px 0; font-size: 12px; color: var(--text-secondary); }

.radio-group { display: flex; gap: 10px; flex-wrap: wrap; }
.radio-group label,
.checkbox-label {
  display: flex; align-items: center; gap: 4px;
  font-size: 13px; cursor: pointer;
}

.checkboxes { display: flex; flex-direction: column; gap: 8px; }

.form-input {
  width: 100%;
  padding: 5px 8px;
  border: 1px solid var(--border-color);
  border-radius: 4px;
  background: var(--bg-primary);
  color: var(--text-primary);
  font-size: 13px;
  box-sizing: border-box;
}
.form-input:focus { outline: none; border-color: var(--color-primary); }
select.form-input { cursor: pointer; }

.range-inputs { display: flex; align-items: center; gap: 6px; }
.range-inputs .form-input { flex: 1; }

.sub-setting { margin-top: 6px; }
.sub-label { display: block; font-size: 11px; color: var(--text-secondary); margin-bottom: 3px; }

.two-col { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }

.inline-group { display: flex; gap: 6px; }
.inline-group .form-input { flex: 1; }

.hint { font-size: 11px; color: var(--text-secondary); margin-top: 4px; }
.empty-hint { font-size: 12px; color: var(--text-secondary); text-align: center; padding: 12px; }

.profile-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 6px 8px;
  border: 1px solid var(--border-color);
  border-radius: 4px;
  margin-bottom: 6px;
  background: var(--bg-secondary);
}
.profile-info { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
.profile-name { font-size: 13px; font-weight: 500; }
.profile-meta { font-size: 11px; color: var(--text-secondary); }
.profile-actions { display: flex; gap: 4px; flex-shrink: 0; }

.btn-primary {
  padding: 4px 10px;
  background: var(--color-primary);
  color: white;
  border: none;
  border-radius: 4px;
  cursor: pointer;
  font-size: 12px;
}
.btn-primary:hover { opacity: 0.85; }

.btn-small { padding: 3px 7px; font-size: 11px; }
.btn-danger { background: #b03030; color: white; border: none; border-radius: 4px; cursor: pointer; font-size: 12px; }
.btn-danger:hover { opacity: 0.85; }

.about-content { text-align: center; padding: 24px; }
.about-content h2 { margin: 0 0 8px 0; color: var(--color-primary); }
.about-content .version { color: var(--text-secondary); font-size: 12px; }
.about-content .tech-stack { color: var(--text-secondary); font-size: 11px; margin-top: 4px; }

.model-status-info {
  margin-top: 8px;
  display: flex;
  align-items: center;
  gap: 8px;
}

.status-badge {
  font-size: 11px;
  padding: 3px 8px;
  border-radius: 3px;
  white-space: nowrap;
}

.status-loaded {
  color: #10b981;
  background: rgba(16, 185, 129, 0.1);
}

.status-not-loaded {
  color: var(--text-secondary);
  background: var(--bg-primary);
}

.model-path {
  font-size: 11px;
  color: var(--text-secondary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.provider-badge {
  font-size: 10px;
  padding: 2px 6px;
  border-radius: 3px;
  white-space: nowrap;
  font-weight: 600;
  color: var(--text-secondary);
  background: var(--bg-secondary);
  margin-left: 6px;
}

.provider-badge.gpu-provider {
  color: #8b5cf6;
  background: rgba(139, 92, 246, 0.15);
}

.add-engine-form {
  background: var(--bg-secondary);
  padding: 12px;
  border-radius: 4px;
  border: 1px solid var(--border-color);
}

.form-row {
  margin-bottom: 10px;
}

.form-row:last-child {
  margin-bottom: 0;
}

.form-actions {
  display: flex;
  gap: 8px;
  margin-top: 12px;
}

.btn-secondary {
  padding: 4px 10px;
  background: var(--bg-primary);
  color: var(--text-primary);
  border: 1px solid var(--border-color);
  border-radius: 4px;
  cursor: pointer;
  font-size: 12px;
}

.btn-secondary:hover {
  background: var(--bg-hover);
}

.engine-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 8px;
  border: 1px solid var(--border-color);
  border-radius: 4px;
  margin-bottom: 6px;
  background: var(--bg-secondary);
}

.engine-info {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  flex: 1;
}

.engine-name {
  font-size: 13px;
  font-weight: 500;
}

.engine-path {
  font-size: 11px;
  color: var(--text-secondary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.paste-area {
  border: 2px dashed var(--border-color);
  border-radius: 4px;
  padding: 24px;
  text-align: center;
  background: var(--bg-secondary);
  transition: all 0.2s;
  margin-bottom: 12px;
}

.paste-area.pasting {
  border-color: var(--color-primary);
  background: rgba(59, 130, 246, 0.05);
}

.paste-hint {
  color: var(--text-secondary);
  font-size: 13px;
}

.image-list {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
  gap: 12px;
  margin-top: 12px;
}

.image-item {
  position: relative;
}

.image-preview-container {
  position: relative;
  width: 100%;
  padding-top: 100%;
  border: 1px solid var(--border-color);
  border-radius: 4px;
  overflow: hidden;
  background: var(--bg-secondary);
}

.image-preview {
  position: absolute;
  top: 0;
  left: 0;
  width: 100%;
  height: 100%;
  object-fit: contain;
}

.image-overlay {
  position: absolute;
  bottom: 0;
  left: 0;
  right: 0;
  background: rgba(0, 0, 0, 0.7);
  padding: 6px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  opacity: 0;
  transition: opacity 0.2s;
}

.image-preview-container:hover .image-overlay {
  opacity: 1;
}

.image-name {
  font-size: 10px;
  color: white;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  flex: 1;
  margin-right: 6px;
}

.template-badge {
  position: absolute;
  top: 4px;
  right: 4px;
  background: var(--color-primary);
  color: white;
  font-size: 10px;
  padding: 2px 6px;
  border-radius: 3px;
}

.log-container {
  border: 1px solid var(--border-color);
  border-radius: 4px;
  background: var(--bg-secondary);
  max-height: 200px;
  overflow-y: auto;
}

.log-list {
  padding: 8px;
}

.log-item {
  font-size: 11px;
  font-family: monospace;
  color: var(--text-secondary);
  padding: 2px 0;
  line-height: 1.4;
}

.log-item:not(:last-child) {
  border-bottom: 1px solid rgba(255, 255, 255, 0.05);
}
</style>
