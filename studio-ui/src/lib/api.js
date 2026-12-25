// Live HTTP & WebSocket API client for ai-hil-harness Rust server (crates/hil-cli/src/server.rs)

async function requestJson(url, options = {}) {
  const res = await fetch(url, {
    headers: {
      'Content-Type': 'application/json',
      ...(options.headers || {}),
    },
    ...options,
  });
  const text = await res.text();
  let data = null;
  if (text) {
    try {
      data = JSON.parse(text);
    } catch {
      data = { raw: text };
    }
  }
  if (!res.ok) {
    const msg = data?.error || data?.raw || `HTTP ${res.status}`;
    const err = new Error(msg);
    err.status = res.status;
    err.data = data;
    throw err;
  }
  return data;
}

export function fetchStatus() {
  return requestJson('/api/status', { method: 'GET', headers: {} });
}

export function invokeTool(tool, args = {}) {
  return requestJson('/api/tool', {
    method: 'POST',
    body: JSON.stringify({ tool, arguments: args }),
  });
}

export function startDfuBoot({
  imageDirectory,
  resetMode = 'auto',
  verifyPrompt = true,
  promptTimeoutS = 12,
}) {
  return requestJson('/api/boot/usb-dfu', {
    method: 'POST',
    body: JSON.stringify({
      image_directory: imageDirectory,
      reset_mode: resetMode,
      verify_prompt: verifyPrompt,
      prompt_timeout_s: promptTimeoutS,
    }),
  });
}

export function startUartBoot({ port, config, script } = {}) {
  const payload = {};
  if (port) payload.port = port;
  if (config) payload.config = config;
  if (script) payload.script = script;
  return requestJson('/api/boot', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export function attachUart(port, baudRate) {
  const payload = { port };
  if (baudRate) payload.baud_rate = baudRate;
  return requestJson('/api/uart/attach', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export function yieldUart(port) {
  return requestJson('/api/uart/yield', {
    method: 'POST',
    body: JSON.stringify({ port }),
  });
}

export function yieldAllUarts() {
  return requestJson('/api/uart/yield-all', {
    method: 'POST',
    body: '{}',
  });
}

export function txUart(port, data, eol = 'crlf', raw = false) {
  return requestJson('/api/uart/tx', {
    method: 'POST',
    body: JSON.stringify({ port, data, eol, raw }),
  });
}

export function clearUart(port) {
  return requestJson('/api/uart/clear', {
    method: 'POST',
    body: JSON.stringify({ port }),
  });
}

export function forceKillUart(port, { pid = null, reattach = true, baudRate = null } = {}) {
  const payload = { port, reattach };
  if (pid !== null && pid !== undefined) payload.pid = pid;
  if (baudRate) payload.baud_rate = baudRate;
  return requestJson('/api/uart/force-kill', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export function fetchLogicStatus() {
  return requestJson('/api/logic/status', { method: 'GET', headers: {} });
}

export function logicCapture(args = {}) {
  return requestJson('/api/logic/capture', {
    method: 'POST',
    body: JSON.stringify(args),
  });
}

export function logicStop(args = {}) {
  return requestJson('/api/logic/stop', {
    method: 'POST',
    body: JSON.stringify(args),
  });
}

export function logicBurst(args = {}) {
  return requestJson('/api/logic/burst', {
    method: 'POST',
    body: JSON.stringify(args),
  });
}

export function fetchLogicI2c() {
  return requestJson('/api/logic/i2c', { method: 'GET', headers: {} });
}

export function logicReadI2c(args = {}) {
  return requestJson('/api/logic/i2c', {
    method: 'POST',
    body: JSON.stringify(args),
  });
}

export function fetchLogicWaveform() {
  return requestJson('/api/logic/waveform', { method: 'GET', headers: {} });
}

export function openUartWebSocket(port, since = 0, handlers = {}) {
  const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
  const url = `${proto}//${window.location.host}/ws/uart?port=${encodeURIComponent(port)}&since=${since}`;
  const ws = new WebSocket(url);

  ws.onopen = () => handlers.onOpen?.();
  ws.onclose = (ev) => handlers.onClose?.(ev);
  ws.onerror = (ev) => handlers.onError?.(ev);
  ws.onmessage = (ev) => {
    try {
      const msg = JSON.parse(ev.data);
      handlers.onMessage?.(msg);
    } catch {
      // ignore non-JSON frames
    }
  };

  return ws;
}

export function formatTimestampMs(tsMs) {
  const d = tsMs ? new Date(tsMs) : new Date();
  const pad = (n, l = 2) => String(n).padStart(l, '0');
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}.${pad(d.getMilliseconds(), 3)}`;
}

export function mapToolLogsToEvents(toolLogs = []) {
  // Server returns chronological or newest-first; sort newest-first for ActivityDrawer
  return [...toolLogs]
    .sort((a, b) => (b.id ?? 0) - (a.id ?? 0))
    .map((log) => {
      const durationMs = Number(log.duration_ms ?? 0);
      const status = !log.ok ? 'error' : durationMs > 1000 ? 'slow' : 'ok';
      const toolName = String(log.tool || 'tool');
      const resultObj = log.result ?? {};
      let summary = '';
      if (!log.ok) {
        summary = resultObj?.error || resultObj?.message || 'Error';
      } else if (toolName === 'reset_target') {
        const mode = log.params?.mode || resultObj?.kind || 'warm';
        summary = `${mode} reset via ${resultObj?.plugin_used || 'firmata'} (${durationMs}ms)`;
      } else if (toolName === 'uart_attach') {
        summary = `Attached ${log.params?.port || ''} @ ${log.params?.baud_rate || 115200}`;
      } else if (toolName === 'uart_yield') {
        summary = `Yielded ${log.params?.port || ''} to observer`;
      } else if (toolName === 'uart_clear') {
        summary = `Cleared ${log.params?.port || ''} buffer`;
      } else if (toolName === 'uart_tx') {
        const port = log.params?.port || '';
        const raw = String(log.params?.data ?? '').replace(/\u0003/g, '^C').replace(/\r|\n/g, ' ').trim();
        const bytes = resultObj?.bytes ?? '';
        summary = `TX ${port}: ${raw ? `"${raw.slice(0, 48)}"` : '(empty)'}${bytes !== '' ? ` (${bytes}B)` : ''}`;
      } else if (toolName === 'force_kill_uart_busy') {
        const killed = Array.isArray(resultObj?.killed) ? resultObj.killed.length : 0;
        summary = `Force-release ${log.params?.port || ''}: killed ${killed}`;
      } else if (typeof resultObj?.message === 'string') {
        summary = resultObj.message;
      } else if (resultObj?.matched_line) {
        summary = String(resultObj.matched_line);
      } else {
        summary = JSON.stringify(log.params ?? {}).slice(0, 80);
      }
      return {
        id: `evt-${log.id}`,
        ts: formatTimestampMs(log.timestamp_ms),
        source: log.source || 'mcp-http',
        tool: toolName,
        summary,
        durationMs,
        tone: status,
        status,
        params: log.params ?? {},
        result: resultObj,
      };
    });
}
