<script setup lang="ts">
import type { LinkerState, EngineState } from '../types'
import { useI18n } from '../composables/useI18n'

const { t } = useI18n()

defineProps<{
  linkerState: LinkerState
  engineState: EngineState
  fen: string
}>()

function linkerStateText(state: LinkerState): string {
  const map: Record<LinkerState, string> = {
    Idle: t('status.linker.idle'),
    WaitingForBoard: t('status.linker.scanning'),
    WaitingForOpponent: t('status.linker.waitingOpponent'),
    Analyzing: t('status.engine.analyzing'),
    Moving: t('status.linker.myTurn'),
    Verifying: t('status.linker.myTurn'),
    Paused: t('status.linker.paused'),
    Error: t('common.error'),
  }
  return map[state] ?? state
}

function engineStateText(state: EngineState): string {
  const map: Record<EngineState, string> = {
    Stopped: t('status.engine.stopped'),
    Starting: t('common.loading'),
    Ready: t('status.engine.ready'),
    Analyzing: t('status.engine.analyzing'),
    Pondering: t('status.engine.analyzing'),
    Error: t('common.error'),
  }
  return map[state] ?? state
}
</script>

<template>
  <div class="status-bar">
    <div class="status-item">
      <span class="status-label">{{ t('status.linker') }}</span>
      <span class="status-value" :class="'linker-' + linkerState.toLowerCase()">
        {{ linkerStateText(linkerState) }}
      </span>
    </div>
    <div class="status-item">
      <span class="status-label">{{ t('status.engine') }}</span>
      <span class="status-value" :class="'engine-' + engineState.toLowerCase()">
        {{ engineStateText(engineState) }}
      </span>
    </div>
    <div class="status-item status-fen">
      <span class="fen-text">{{ fen }}</span>
    </div>
  </div>
</template>

<style scoped>
.status-bar {
  display: flex;
  align-items: center;
  padding: 4px 12px;
  background: var(--bg-secondary);
  border-top: 1px solid var(--border-color);
  font-size: 11px;
  gap: 16px;
  min-height: 24px;
}

.status-item {
  display: flex;
  align-items: center;
  gap: 4px;
  white-space: nowrap;
}

.status-label {
  color: var(--text-secondary);
}

.status-value {
  font-weight: 500;
}

.status-fen {
  flex: 1;
  overflow: hidden;
}

.fen-text {
  font-family: 'Consolas', 'Courier New', monospace;
  color: var(--text-secondary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.linker-idle, .engine-stopped { color: var(--text-secondary); }
.linker-analyzing, .engine-analyzing { color: var(--color-info); }
.linker-waitingforopponent { color: var(--color-warning); }
.linker-moving, .linker-verifying { color: var(--color-primary); }
.linker-paused { color: var(--color-warning); }
.linker-error, .engine-error { color: var(--color-danger); }
.engine-ready { color: var(--color-success); }
.engine-starting { color: var(--color-warning); }
.engine-pondering { color: var(--color-info); }
</style>
