<script setup lang="ts">
import { ref, onMounted } from 'vue'
import type { EngineConfig, EngineState } from '../types'
import * as api from '../api'

const emit = defineEmits<{
  (e: 'engine-started', id: string): void
  (e: 'engine-stopped'): void
}>()

const engines = ref<EngineConfig[]>([])
const activeEngineId = ref<string | null>(null)
const engineState = ref<EngineState>('Stopped')

// Add engine dialog
const showAddDialog = ref(false)
const newEngineName = ref('')
const newEnginePath = ref('')

async function loadEngines() {
  try {
    engines.value = await api.getEngines()
    const config = await api.getConfig()
    activeEngineId.value = config.engine.active_engine_id
  } catch (err) {
    console.error('Failed to load engines:', err)
  }
}

async function handleEngineSelect(id: string | null) {
  if (!id) {
    // 停止引擎
    await handleStopEngine()
    return
  }
  
  if (id === activeEngineId.value) {
    return // 已经是当前引擎
  }
  
  // 如果有运行中的引擎，先停止
  if (activeEngineId.value) {
    await handleStopEngine()
  }
  
  // 启动新引擎
  await handleStartEngine(id)
}

async function handleAddEngine() {
  if (!newEngineName.value || !newEnginePath.value) return
  try {
    // Strip surrounding quotes/whitespace (common when copying paths from Explorer)
    const cleanPath = newEnginePath.value.trim().replace(/^"|"$/g, '').replace(/^'|'$/g, '').trim()
    const engine = await api.addEngine(newEngineName.value, cleanPath)
    engines.value.push(engine)
    newEngineName.value = ''
    newEnginePath.value = ''
    showAddDialog.value = false
  } catch (err) {
    console.error('Failed to add engine:', err)
  }
}


async function handleStartEngine(id: string) {
  try {
    engineState.value = 'Starting'
    await api.startEngine(id)
    activeEngineId.value = id
    engineState.value = 'Ready'
    emit('engine-started', id)
  } catch (err) {
    console.error('Failed to start engine:', err)
    engineState.value = 'Error'
  }
}

async function handleStopEngine() {
  try {
    await api.stopEngine()
    engineState.value = 'Stopped'
    emit('engine-stopped')
  } catch (err) {
    console.error('Failed to stop engine:', err)
  }
}

onMounted(() => {
  loadEngines()
})

defineExpose({ engineState, activeEngineId, loadEngines })
</script>

<template>
  <div class="engine-panel">
    <div class="panel-header">
      <h3>引擎管理</h3>
      <button class="btn btn-sm btn-primary" @click="showAddDialog = !showAddDialog">
        {{ showAddDialog ? '取消' : '+ 添加' }}
      </button>
    </div>

    <!-- Engine Select Dropdown -->
    <div class="engine-select-section">
      <div class="engine-select-row">
        <label>当前引擎</label>
        <select 
          v-model="activeEngineId" 
          @change="handleEngineSelect(activeEngineId)"
          class="engine-select"
          :disabled="engineState === 'Starting'"
        >
          <option :value="null">未选择（停止）</option>
          <option 
            v-for="engine in engines" 
            :key="engine.id" 
            :value="engine.id"
          >
            {{ engine.name }}
          </option>
        </select>
        <div v-if="engineState !== 'Stopped'" class="engine-status">
          {{ engineState === 'Starting' ? '启动中...' : engineState === 'Ready' ? '运行中' : '错误' }}
        </div>
      </div>
    </div>

    <!-- Add Engine Form -->
    <div v-if="showAddDialog" class="add-engine-form">
      <div class="form-group">
        <label>名称</label>
        <input v-model="newEngineName" type="text" placeholder="例如: Pikafish" class="form-input" />
      </div>
      <div class="form-group">
        <label>路径</label>
        <input v-model="newEnginePath" type="text" placeholder="引擎可执行文件路径" class="form-input" />
      </div>
      <button class="btn btn-primary" @click="handleAddEngine" :disabled="!newEngineName || !newEnginePath">
        确认添加
      </button>
    </div>
  </div>
</template>

<style scoped>
.engine-panel {
  display: flex;
  flex-direction: column;
}

.panel-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 8px 12px;
  border-bottom: 1px solid var(--border-color);
}

.panel-header h3 {
  margin: 0;
  font-size: 14px;
}

.engine-select-section {
  padding: 12px;
  border-bottom: 1px solid var(--border-color);
}

.engine-select-row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.engine-select-section label {
  font-size: 12px;
  color: var(--text-secondary);
  white-space: nowrap;
  flex-shrink: 0;
}

.engine-select {
  flex: 1;
  padding: 6px 8px;
  border: 1px solid var(--border-color);
  border-radius: 4px;
  background: var(--bg-primary);
  color: var(--text-primary);
  font-size: 13px;
  cursor: pointer;
  box-sizing: border-box;
}

.engine-select:focus {
  outline: none;
  border-color: var(--color-primary);
}

.engine-select:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.engine-status {
  font-size: 12px;
  color: var(--color-primary);
  white-space: nowrap;
  flex-shrink: 0;
}

.add-engine-form {
  padding: 12px;
  background: var(--bg-secondary);
  border-bottom: 1px solid var(--border-color);
}

.form-group {
  margin-bottom: 8px;
}

.form-group label {
  display: block;
  font-size: 12px;
  color: var(--text-secondary);
  margin-bottom: 4px;
}

.form-input {
  width: 100%;
  padding: 6px 8px;
  border: 1px solid var(--border-color);
  border-radius: 4px;
  background: var(--bg-primary);
  color: var(--text-primary);
  font-size: 13px;
  box-sizing: border-box;
}

.form-input:focus {
  outline: none;
  border-color: var(--color-primary);
}
</style>
