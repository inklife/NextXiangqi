<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import type { LinkerState } from '../types'
import * as api from '../api'
import { useI18n } from '../composables/useI18n'

const { t } = useI18n()

const props = defineProps<{
  linkerState?: LinkerState
}>()

const windowList = ref<{ hwnd: number; title: string; class_name: string }[]>([])
const selectedHwnd = ref<number | null>(null)
const myTurnFirst = ref(true)
const isLoadingWindows = ref(false)

const isLinkerIdle = computed(() => !props.linkerState || props.linkerState === 'Idle')
const isLinkerPaused = computed(() => props.linkerState === 'Paused')
const isLinkerRunning = computed(() => {
  const s = props.linkerState
  return s && s !== 'Idle'
})

async function refreshWindows() {
  isLoadingWindows.value = true
  try {
    windowList.value = await api.listWindows()
    if (!selectedHwnd.value && windowList.value.length > 0) {
      selectedHwnd.value = windowList.value[0].hwnd
    }
  } catch (err) {
    console.error('Failed to list windows:', err)
  } finally {
    isLoadingWindows.value = false
  }
}

async function startLinker() {
  if (!selectedHwnd.value) {
    alert(t('linker.selectWindow'))
    return
  }
  try {
    await api.startLinker(selectedHwnd.value, myTurnFirst.value)
  } catch (err) {
    console.error('Failed to start linker:', err)
  }
}

async function pauseOrResumeLinker() {
  try {
    if (isLinkerPaused.value) {
      await api.resumeLinker()
    } else {
      await api.pauseLinker()
    }
  } catch (err) {
    console.error('Failed to pause/resume linker:', err)
  }
}

async function stopLinker() {
  try {
    await api.stopLinker()
  } catch (err) {
    console.error('Failed to stop linker:', err)
  }
}

onMounted(() => {
  refreshWindows()
})
</script>

<template>
  <div class="linker-quick-actions">
    <div class="linker-row">
      <select 
        v-model="selectedHwnd" 
        class="window-select-compact" 
        :disabled="isLinkerRunning"
        :title="t('linker.targetWindow')"
      >
        <option :value="null" disabled>{{ t('linker.selectWindow') }}</option>
        <option v-for="w in windowList" :key="w.hwnd" :value="w.hwnd">
          {{ w.title || w.class_name || `${t('linker.window')} ${w.hwnd}` }}
        </option>
      </select>
      
      <button
        class="btn-icon"
        @click="refreshWindows"
        :disabled="isLoadingWindows"
        :title="t('linker.refresh')"
      >
        <span class="icon">↻</span>
      </button>
      
      <button
        :class="['btn-turn', { active: myTurnFirst }]"
        @click="myTurnFirst = true"
        :disabled="isLinkerRunning"
        :title="t('linker.myTurnFirst')"
      >
        先
      </button>
      <button
        :class="['btn-turn', { active: !myTurnFirst }]"
        @click="myTurnFirst = false"
        :disabled="isLinkerRunning"
        :title="t('linker.myTurnLast')"
      >
        后
      </button>
      
      <div class="action-buttons">
        <button
          class="btn-icon btn-start"
          @click="startLinker"
          :disabled="!isLinkerIdle || !selectedHwnd"
          :title="t('linker.start')"
        >
          <span class="icon">▶</span>
        </button>
        <button
          class="btn-icon btn-pause"
          @click="pauseOrResumeLinker"
          :disabled="!isLinkerRunning || isLinkerIdle"
          :title="isLinkerPaused ? t('linker.resume') : t('linker.pause')"
        >
          <span class="icon">{{ isLinkerPaused ? '▶' : '⏸' }}</span>
        </button>
        <button
          class="btn-icon btn-stop"
          @click="stopLinker"
          :disabled="isLinkerIdle"
          :title="t('linker.stop')"
        >
          <span class="icon">⏹</span>
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.linker-quick-actions {
  padding: 10px 12px;
  border-bottom: 1px solid var(--border-color);
  background: var(--bg-secondary);
}

.linker-row {
  display: flex;
  gap: 6px;
  align-items: center;
}

.window-select-compact {
  flex: 1;
  min-width: 0;
  padding: 5px 8px;
  border: 1px solid var(--border-color);
  border-radius: 4px;
  background: var(--bg-primary);
  color: var(--text-primary);
  font-size: 12px;
  cursor: pointer;
}

.window-select-compact:focus {
  outline: none;
  border-color: var(--color-primary);
}

.window-select-compact:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.btn-turn {
  width: 32px;
  height: 28px;
  padding: 0;
  border: 1px solid var(--border-color);
  border-radius: 4px;
  background: var(--bg-primary);
  color: var(--text-secondary);
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  transition: all 0.15s;
  flex-shrink: 0;
}

.btn-turn:hover:not(:disabled) {
  border-color: var(--color-primary);
  color: var(--text-primary);
}

.btn-turn.active {
  background: var(--color-primary);
  border-color: var(--color-primary);
  color: white;
}

.btn-turn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.action-buttons {
  display: flex;
  gap: 4px;
}

.btn-icon {
  width: 28px;
  height: 28px;
  padding: 0;
  border: 1px solid var(--border-color);
  border-radius: 4px;
  background: var(--bg-primary);
  color: var(--text-primary);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: all 0.15s;
  flex-shrink: 0;
}

.btn-icon:hover:not(:disabled) {
  background: var(--bg-hover);
  border-color: var(--color-primary);
}

.btn-icon:active:not(:disabled) {
  transform: scale(0.95);
}

.btn-icon:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}

.btn-icon .icon {
  font-size: 14px;
  line-height: 1;
}

.btn-start:hover:not(:disabled) {
  background: #10b981;
  border-color: #10b981;
  color: white;
}

.btn-pause:hover:not(:disabled) {
  background: #f59e0b;
  border-color: #f59e0b;
  color: white;
}

.btn-stop:hover:not(:disabled) {
  background: #ef4444;
  border-color: #ef4444;
  color: white;
}
</style>
